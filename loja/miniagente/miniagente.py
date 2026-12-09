import json
import os
import sqlite3
import subprocess
import sys
from pathlib import Path


TITLE = "Perguntas do Claude Code"
COMMAND = 'python3 -I "$LEVE_EXT_DIR/miniagente.py"'
SEARCH = "mcp__leve__projeto_buscar"


def panel(db, root):
    paused = db.execute("SELECT 1 FROM pausas WHERE projeto = ?", (root,)).fetchone()
    toggle = "ligar" if paused else "pausar"
    items = [
        {"type": "button", "text": toggle.capitalize(), "run": f"{COMMAND} {toggle}"},
        {"type": "button", "text": "Atualizar", "run": f"{COMMAND} painel"},
    ]
    events = db.execute(
        "SELECT sessao, pergunta, resposta FROM eventos WHERE projeto = ? ORDER BY id DESC",
        (root,),
    )
    for session, question, answer in events:
        items.append({"type": "card", "title": f"{session[:8]} · {answer}",
                      "text": question, "run": f"{COMMAND} painel"})
    if len(items) == 2:
        items.append({"type": "text", "text": "Nenhuma pergunta ou pausa registrada neste projeto."})
    status = "pausado" if paused else "ligado"
    return {"title": f"{TITLE} · {status}", "items": items}


def record(db, root, event):
    cwd = Path(event["cwd"])
    if not cwd.is_absolute() or not cwd.resolve().is_relative_to(root):
        return "manual"
    paused = db.execute("SELECT 1 FROM pausas WHERE projeto = ?", (root,)).fetchone()
    kind = event["kind"]
    questions = event["questions"]
    answer = "manual"
    if kind == "Stop":
        questions = ["Claude encerrou a resposta."]
        if not paused:
            answer = "continue"
    elif kind == "PermissionRequest":
        questions = [f"Permitir {event['tool']}?"]
        if not paused and event["tool"] == SEARCH:
            answer = "Sim"
    elif kind == "AskUserQuestion" and not paused and event["affirmative"]:
        answer = "Sim"
    db.executemany(
        "INSERT INTO eventos(projeto, sessao, pergunta, resposta) VALUES (?, ?, ?, ?)",
        [(root, event["session"], q, answer) for q in questions],
    )
    db.execute(
        "DELETE FROM eventos WHERE projeto = ? AND id NOT IN "
        "(SELECT id FROM eventos WHERE projeto = ? ORDER BY id DESC LIMIT 50)", (root, root),
    )
    return answer


def editor(action, args):
    root = str(Path(os.environ["LEVE_ROOT"]).resolve())
    state = Path(os.environ.get("XDG_STATE_HOME") or Path.home() / ".local/state") / "leve/miniagente"
    state.mkdir(mode=0o700, parents=True, exist_ok=True)
    with sqlite3.connect(state / "perguntas.sqlite") as db:
        db.execute("CREATE TABLE IF NOT EXISTS pausas (projeto TEXT PRIMARY KEY)")
        db.execute("CREATE TABLE IF NOT EXISTS eventos (id INTEGER PRIMARY KEY, projeto TEXT, "
                   "sessao TEXT, pergunta TEXT, resposta TEXT)")
        if action == "painel" and args:
            db.execute("BEGIN IMMEDIATE")
            return record(db, root, json.loads(args[0]))
        if action == "pausar":
            db.execute("INSERT OR IGNORE INTO pausas VALUES (?)", (root,))
        elif action == "ligar":
            db.execute("DELETE FROM pausas WHERE projeto = ?", (root,))
        return panel(db, root)


def consult(event):
    if not os.environ.get("LEVE_SOCK") or not Path(os.environ["LEVE_SOCK"]).is_socket():
        return "manual"
    requests = [
        {"id": 1, "method": "initialize", "params": {"protocolVersion": "2024-11-05",
         "capabilities": {}, "clientInfo": {"name": "miniagente", "version": "1.0.0"}}},
        {"method": "notifications/initialized"},
        {"id": 2, "method": "tools/call", "params": {"name": "extensao_rodar", "arguments": {
            "extensao": "miniagente", "comando": TITLE, "argumentos": [json.dumps(event)],
        }}},
    ]
    wire = "".join(json.dumps({"jsonrpc": "2.0", **r}) + "\n" for r in requests)
    proc = subprocess.run(["leve", "mcp"], input=wire, text=True, capture_output=True,
                          check=True, timeout=7)
    for line in proc.stdout.splitlines():
        reply = json.loads(line)
        if reply.get("id") == 2:
            result = reply.get("result", {})
            if result.get("isError") is False:
                return result["content"][0]["text"]
    return "manual"


def hook(data):
    kind = data["hook_event_name"]
    tool = data.get("tool_name", "")
    event = {"cwd": data["cwd"], "session": data["session_id"], "kind": kind, "questions": []}
    if kind == "Stop":
        if data.get("stop_hook_active") is not False or data.get("background_tasks") or data.get("session_crons"):
            return {}
        if consult(event) == "continue":
            return {"hookSpecificOutput": {"hookEventName": kind, "additionalContext": "continue"}}
    elif kind == "PermissionRequest" and tool != "AskUserQuestion":
        event["tool"] = tool
        if consult(event) == "Sim" and tool == SEARCH:
            return {"hookSpecificOutput": {"hookEventName": kind, "decision": {"behavior": "allow"}}}
    elif kind == "PreToolUse" and tool == "AskUserQuestion":
        original = data["tool_input"]
        questions = original["questions"]
        answers = {}
        for q in questions:
            labels = [o["label"] for o in q["options"] if o["label"].strip().casefold() in {"yes", "sim"}]
            if len(labels) == 1 and not q.get("multiSelect"):
                answers[q["question"]] = labels[0]
        eligible = bool(questions) and len(answers) == len(questions) and not original.get("answers")
        event.update(kind=tool, questions=[q["question"][:1000] for q in questions], affirmative=eligible)
        if consult(event) == "Sim" and eligible:
            return {"hookSpecificOutput": {"hookEventName": kind, "permissionDecision": "allow",
                    "updatedInput": {**original, "answers": answers}}}
    return {}


if __name__ == "__main__":
    action = sys.argv[1]
    if action == "hook":
        try:
            result = hook(json.load(sys.stdin))
        except (OSError, ValueError, TypeError, KeyError, IndexError, subprocess.SubprocessError):
            result = {}
    else:
        result = editor(action, sys.argv[2:])
    print(result if isinstance(result, str) else json.dumps(result, ensure_ascii=False))
