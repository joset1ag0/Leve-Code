//! MCP interno: deixa o Claude Code das abas operar o próprio leve (painéis,
//! cofre, loja) por ferramentas.
//!
//! São duas pontas. `leve mcp` é o servidor MCP que o Claude Code inicia, falando
//! JSON-RPC pela entrada e saída padrão. Ele só repassa cada chamada, por um
//! soquete local, ao leve que está aberto, que é quem tem os cofres destrancados
//! e a tela. O agente grava segredos e vê os nomes; nunca lê valores, não
//! destranca cofre e não apaga nada.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::OnceLock;
use std::time::Duration;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{json, Value};

use crate::term::{Kind, Msg};
use crate::{plugins, vault, App, Mode, Prompt, Tab};

static SOCKET: OnceLock<PathBuf> = OnceLock::new();

/// Soquete deste leve, se o MCP interno está ligado.
pub fn socket() -> Option<&'static PathBuf> {
    SOCKET.get()
}

/// Nome, no cofre, da assinatura da ligação das conversas com o leve.
const SIGN: &str = "ASSINATURA";

fn off_mark() -> Option<PathBuf> {
    Some(crate::state::config()?.join("mcp-desligado"))
}

/// A pessoa não desligou as ferramentas do leve.
pub fn enabled() -> bool {
    !off_mark().is_some_and(|m| m.exists())
}

pub(crate) fn exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // Executável trocado com o leve aberto: o caminho vem com " (deleted)" e não roda.
    if exe.exists() {
        return Some(exe);
    }
    let text = exe.to_string_lossy().into_owned();
    Some(PathBuf::from(text.strip_suffix(" (deleted)").unwrap_or(&text)))
}

fn runtime_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).or_else(crate::state::state_dir)
}

/// Deixa o leve cadastrado no Claude Code da pessoa, para qualquer conversa (aberta
/// pelo leve ou digitando `claude` num terminal) enxergar as ferramentas sem configurar nada.
pub fn register() {
    std::thread::spawn(|| {
        use std::process::{Command, Stdio};
        let Some(exe) = exe() else { return };
        let have = Command::new("claude").args(["mcp", "get", "leve"]).stdin(Stdio::null()).output();
        let Ok(have) = have else { return };
        if String::from_utf8_lossy(&have.stdout).contains(&*exe.to_string_lossy()) {
            return;
        }
        let quiet = |c: &mut Command| {
            let _ = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
        };
        quiet(Command::new("claude").args(["mcp", "remove", "--scope", "user", "leve"]));
        quiet(Command::new("claude").args(["mcp", "add", "--scope", "user", "leve", "--"]).arg(exe).arg("mcp"));
    });
}

/// Configuração que as abas do Claude recebem em `--mcp-config`.
pub fn claude_config() -> Option<String> {
    let exe = exe()?;
    let sock = socket()?;
    Some(
        json!({ "mcpServers": { "leve": {
            "type": "stdio",
            "command": exe,
            "args": ["mcp"],
            "env": { "LEVE_SOCK": sock },
        }}})
        .to_string(),
    )
}

pub(crate) fn tools() -> Value {
    let text = |desc: &str| json!({ "type": "string", "description": desc });
    let tool = |name: &str, desc: &str, props: Value, required: &[&str]| {
        json!({
            "name": name,
            "description": desc,
            "inputSchema": { "type": "object", "properties": props, "required": required },
        })
    };
    json!([
        tool(
            "leve_estado",
            "Mostra o estado do editor leve: pasta do projeto, abas abertas, cofres (abertos ou trancados) com os grupos e os NOMES dos segredos, grupo em uso, extensões instaladas e as da loja. Nunca mostra valores de segredos.",
            json!({}),
            &[],
        ),
        tool(
            "leve_abrir_painel",
            "Abre um painel na tela do leve para a pessoa ver ou continuar com o mouse.",
            json!({ "painel": { "type": "string", "enum": ["inicio", "cofres", "loja", "plugins", "skills", "agentes", "rotinas", "comandos", "workspaces"] } }),
            &["painel"],
        ),
        tool(
            "leve_abrir_terminal",
            "Abre uma aba nova dentro do leve: um terminal, ou outra conversa do Claude Code ou Codex. Use sempre que a pessoa pedir um terminal novo; não abra janela de terminal fora do leve.",
            json!({ "tipo": { "type": "string", "enum": ["terminal", "claude", "codex"], "description": "Padrão: terminal." } }),
            &[],
        ),
        tool(
            "leve_conectar",
            "Religa as ferramentas do leve depois que a pessoa as desligou (Ctrl-A d). Chame só quando a pessoa pedir, ou responder que sim quando você perguntar se quer ligar.",
            json!({}),
            &[],
        ),
        tool(
            "leve_abrir_arquivo",
            "Abre um arquivo do projeto numa aba do editor.",
            json!({ "caminho": text("Caminho do arquivo, relativo à pasta do projeto.") }),
            &["caminho"],
        ),
        tool(
            "cofre_pedir_senha",
            "Abre na tela o formulário de senha de um cofre trancado, para a pessoa digitar. A senha nunca passa pelo agente. Depois, confira com leve_estado se o cofre abriu.",
            json!({ "cofre": text("Nome do cofre.") }),
            &["cofre"],
        ),
        tool(
            "cofre_criar_grupo",
            "Cria um grupo de segredos num cofre aberto.",
            json!({ "cofre": text("Nome do cofre."), "grupo": text("Nome do grupo: minúsculas, números e hífen.") }),
            &["cofre", "grupo"],
        ),
        tool(
            "cofre_definir_segredo",
            "Grava um segredo num grupo de um cofre aberto. O nome vira variável de ambiente. Só troca o valor de um segredo que já existe se substituir for verdadeiro.",
            json!({
                "cofre": text("Nome do cofre."),
                "grupo": text("Nome do grupo; é criado se não existir."),
                "nome": text("Nome da variável, como API_KEY."),
                "valor": text("Valor do segredo."),
                "substituir": { "type": "boolean", "description": "Trocar o valor se o segredo já existir." },
            }),
            &["cofre", "grupo", "nome", "valor"],
        ),
        tool(
            "cofre_pedir_valor",
            "Cadastra um segredo sem que o valor passe por você: abre na tela do leve um formulário para a pessoa digitar o valor de uma chave. Prefira esta ferramenta a cofre_definir_segredo sempre que o valor for uma senha, um token ou uma chave que a pessoa ainda não escreveu na conversa; nunca peça para ela colar o valor aqui.",
            json!({ "cofre": text("Nome do cofre."), "grupo": text("Nome do grupo; é criado se não existir."), "nome": text("Nome da variável, como API_KEY.") }),
            &["cofre", "grupo", "nome"],
        ),
        tool(
            "cofre_rodar",
            "Roda um comando de shell na pasta do projeto com os segredos de um grupo como variáveis de ambiente, e devolve a saída com os valores trocados por ***NOME***. É o jeito de usar uma chave sem recebê-la: escreva o comando com $NOME_DA_VARIAVEL. Roda sem teclado, por até 120 segundos. Não tente descobrir o valor.",
            json!({ "cofre": text("Nome do cofre."), "grupo": text("Nome do grupo."), "comando": text("Comando de shell, usando os segredos como $NOME.") }),
            &["cofre", "grupo", "comando"],
        ),
        tool(
            "cofre_usar_grupo",
            "Escolhe o grupo cujos segredos entram como variáveis de ambiente nas abas de terminal e do Claude abertas depois. Com grupo vazio, nenhuma aba nova recebe segredos.",
            json!({ "cofre": text("Nome do cofre."), "grupo": text("Nome do grupo, ou vazio para nenhum.") }),
            &["cofre", "grupo"],
        ),
        tool(
            "loja_instalar",
            "Instala uma extensão no leve: uma da loja, pelo nome, ou um repositório do GitHub, pelo endereço (ou dono/repositório). O repositório é clonado numa aba, à vista. Só instale o que a pessoa pediu.",
            json!({
                "extensao": text("Nome de uma extensão da loja (veja em leve_estado)."),
                "repositorio": text("Endereço do repositório no GitHub, ou dono/repositório."),
            }),
            &[],
        ),
        tool(
            "memoria_lembrar",
            "Grava uma anotação na memória do leve, que passa de uma conversa para a outra. Uma frase completa por anotação. Nunca grave senha, chave ou token.",
            json!({ "texto": text("O que lembrar."), "geral": { "type": "boolean", "description": "Verdadeiro se vale para todos os projetos da pessoa; falso (padrão) se é deste projeto." } }),
            &["texto"],
        ),
        tool(
            "memoria_buscar",
            "Procura nas anotações da memória (do projeto e geral) por palavras, sem ligar para acento e valendo começo de palavra. Sem texto, devolve todas. Cada linha vem com [memória número], que é o que memoria_esquecer usa.",
            json!({ "texto": text("Palavras a procurar; vazio para ver tudo.") }),
            &[],
        ),
        tool(
            "memoria_esquecer",
            "Apaga uma anotação da memória, pelo número que memoria_buscar mostrou. Use quando a anotação deixou de valer ou a pessoa pediu.",
            json!({ "numero": { "type": "integer", "description": "Número da anotação." }, "geral": { "type": "boolean", "description": "Verdadeiro se a anotação é da memória geral." } }),
            &["numero"],
        ),
        tool(
            "skills_listar",
            "Lista a biblioteca de skills do leve: nome, categoria, descrição e estado de cada uma neste projeto (ligada, desligada ou todo projeto). Uma skill é uma pasta com SKILL.md, no formato comum a vários agentes.",
            json!({ "categoria": text("Opcional: só as skills desta categoria.") }),
            &[],
        ),
        tool(
            "skill_ler",
            "Devolve o SKILL.md de uma skill da biblioteca: o cabeçalho e as instruções.",
            json!({ "nome": text("Nome da skill, como aparece em skills_listar.") }),
            &["nome"],
        ),
        tool(
            "skill_gravar",
            "Cria uma skill na biblioteca do leve, dentro de uma categoria se for dada. Só troca o texto de uma skill que já existe se substituir for verdadeiro. A skill nasce desligada: ligue no projeto com skill_ligar.",
            json!({
                "nome": text("Nome da skill: minúsculas, números e hífen."),
                "categoria": text("Opcional: categoria (minúsculas, números e hífen), como video ou navegacao; é criada se não existir."),
                "descricao": text("Uma frase que diz quando o agente deve usar a skill; é por ela que o agente escolhe."),
                "instrucoes": text("O corpo do SKILL.md, em Markdown: o que o agente faz quando usa a skill."),
                "substituir": { "type": "boolean", "description": "Trocar o texto se a skill já existir." },
            }),
            &["nome", "descricao", "instrucoes"],
        ),
        tool(
            "skill_ligar",
            "Liga ou desliga no projeto aberto uma skill, pelo nome, ou todas as de uma categoria. Skill ligada é a que os agentes do projeto enxergam (link em .claude/skills).",
            json!({
                "nome": text("Nome da skill."),
                "categoria": text("Em vez do nome: todas as skills desta categoria."),
                "ligar": { "type": "boolean", "description": "Verdadeiro (padrão) liga; falso desliga." },
            }),
            &[],
        ),
        tool(
            "projeto_buscar",
            "Procura nos arquivos do projeto aberto no leve e devolve os arquivos mais relevantes, cada um com os números e o texto das linhas que batem. Use ANTES de varrer pastas ou abrir arquivos às cegas, para saber onde algo está: uma função, uma mensagem, uma configuração, um assunto. Acha por palavras (não por expressão regular), sem ligar para acento ou maiúscula, valendo começo de palavra e os pedaços de nomes compostos (store_install, storeInstall). Respeita o .gitignore.",
            json!({
                "texto": text("Palavras a procurar, como: instalar extensao loja."),
                "pasta": text("Opcional: só dentro desta pasta do projeto, como src."),
                "limite": { "type": "integer", "description": "Quantos arquivos devolver; padrão 8, máximo 20." },
            }),
            &["texto"],
        ),
        tool(
            "extensao_rodar",
            "Roda um comando de uma extensão instalada no leve e devolve o que ele escreveu. É por aqui que se usam as extensões: salvar e listar links, anotar e buscar na memória do projeto, e o que mais estiver instalado. Os comandos de cada extensão aparecem em leve_estado, no campo comandos. Roda sem teclado: passe em argumentos tudo o que o comando perguntaria (para salvar um link, o endereço e depois o título).",
            json!({
                "extensao": text("Nome da extensão, como links."),
                "comando": text("Título do comando, como aparece em leve_estado."),
                "argumentos": { "type": "array", "items": { "type": "string" }, "description": "Argumentos do comando, um por item." },
            }),
            &["extensao", "comando"],
        ),
    ])
}

/// Repassa a chamada ao leve aberto e devolve (deu certo, texto).
/// Liga no leve que abriu a aba. Se ele foi fechado e reaberto, o soquete mudou de
/// nome: vale o único leve aberto, se houver só um.
fn connect(path: &std::path::Path) -> Option<UnixStream> {
    if let Ok(stream) = UnixStream::connect(path) {
        return Some(stream);
    }
    let mut live = std::fs::read_dir(path.parent()?)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with("leve-") && name.ends_with(".sock")
        })
        .filter_map(|e| UnixStream::connect(e.path()).ok());
    let first = live.next()?;
    live.next().is_none().then_some(first)
}

fn forward(tool: &str, args: &Value) -> (bool, String) {
    let closed = (false, "o leve não está aberto (ou há mais de um aberto e esta conversa não foi aberta por nenhum deles)".to_owned());
    // Conversa que o leve não abriu não sabe o soquete: vale o único leve aberto.
    let stream = match std::env::var_os("LEVE_SOCK") {
        Some(path) => connect(std::path::Path::new(&path)),
        // O assistente que acordou sozinho (LEVE_ROOT) trabalha sem editor.
        None if std::env::var_os("LEVE_ROOT").is_some() => None,
        None => runtime_dir().and_then(|d| connect(&d.join("leve-0.sock"))),
    };
    let known = std::env::var_os("LEVE_SOCK").is_some();
    let Some(mut stream) = stream else {
        if known {
            return closed;
        }
        // Sem editor (o assistente acordou sozinho), a memória funciona direto nos arquivos.
        let root = std::env::var_os("LEVE_ROOT").map(PathBuf::from).or_else(|| std::env::current_dir().ok());
        let s = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("").trim().to_owned();
        let general = args.get("geral").and_then(Value::as_bool).unwrap_or(false);
        let done = match (root, tool) {
            (Some(root), "memoria_lembrar") => crate::memory::add(&root, general, &s("texto")),
            (Some(root), "memoria_buscar") => {
                let found = crate::memory::find(&root, &s("texto"));
                Ok(if found.is_empty() { "nenhuma anotação".into() } else { crate::memory::show(&found) })
            }
            (Some(root), "projeto_buscar") => {
                let limit = args.get("limite").and_then(Value::as_u64).unwrap_or(8) as usize;
                crate::search::find(&root, &s("texto"), &s("pasta"), limit)
            }
            (Some(root), "memoria_esquecer") => {
                let n = args.get("numero").and_then(Value::as_u64).unwrap_or(0) as usize;
                crate::memory::remove(&root, general, n)
            }
            // As skills são arquivos: também funcionam sem editor.
            (Some(root), _) => match crate::skills::tool(&root, tool, args) {
                Some(done) => done,
                None => return closed,
            },
            _ => return closed,
        };
        return match done {
            Ok(text) => (true, text),
            Err(text) => (false, text),
        };
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(135)));
    if writeln!(stream, "{}", json!({ "tool": tool, "args": args })).is_err() {
        return closed;
    }
    let mut line = String::new();
    if BufReader::new(stream).read_line(&mut line).is_err() {
        return (false, "o leve não respondeu a tempo".into());
    }
    match serde_json::from_str::<Value>(&line) {
        Ok(v) => (v["ok"].as_bool().unwrap_or(false), v["text"].as_str().unwrap_or("").to_owned()),
        Err(_) => closed,
    }
}

/// `leve mcp`: servidor MCP na entrada e saída padrão, uma mensagem JSON por linha.
pub fn serve() {
    let mut out = std::io::stdout();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(req) = serde_json::from_str::<Value>(&line) else { continue };
        let result = match req["method"].as_str().unwrap_or("") {
            "initialize" => Ok(json!({
                "protocolVersion": req["params"]["protocolVersion"].as_str().unwrap_or("2024-11-05"),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "leve", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Ferramentas do editor leve, onde esta conversa está aberta. Comece por leve_estado. O que a pessoa pedir que tenha a ver com a tela (terminal novo, abrir arquivo, painel, extensão, cofre) faça primeiro por estas ferramentas, dentro do leve: terminal novo é leve_abrir_terminal. Se o leve não tiver ferramenta para o pedido, diga isso e como fazer pelo próprio leve (tecla ou botão); só faça fora do leve se dentro não for possível, e avise. Se uma ferramenta responder que as ferramentas do leve estão desligadas, avise e pergunte se a pessoa quer ligar; com o sim, chame leve_conectar. Para achar onde algo está no projeto, use projeto_buscar antes de varrer pastas. As extensões instaladas (links, memória...) se usam com extensao_rodar. As skills ficam na biblioteca do leve, por categoria: skills_listar mostra, skill_gravar cria e skill_ligar liga no projeto. Depois de ligar a máquina, a primeira chamada pode responder que o leve pediu a senha do cofre na tela: avise a pessoa, espere e tente de novo; nunca peça a senha na conversa. Valores de segredos nunca são mostrados. Quando o projeto precisar de uma chave ou senha (uma variável de .env, um token), não peça o valor na conversa: cadastre com cofre_pedir_valor, que a pessoa digita na tela, e use com cofre_rodar, que roda o comando com os segredos no ambiente e devolve a saída sem os valores.",
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools() })),
            "tools/call" => {
                let p = &req["params"];
                let (ok, text) = forward(p["name"].as_str().unwrap_or(""), &p["arguments"]);
                Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": !ok }))
            }
            _ => Err(json!({ "code": -32601, "message": "método desconhecido" })),
        };
        // Mensagem sem `id` é aviso: não tem resposta.
        let Some(id) = req.get("id").filter(|i| !i.is_null()) else { continue };
        let reply = match result {
            Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
            Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": e }),
        };
        if writeln!(out, "{reply}").and_then(|()| out.flush()).is_err() {
            break;
        }
    }
}

/// Liga o soquete que recebe as chamadas e as entrega ao laço principal.
pub fn listen(tx: Sender<Msg>) {
    let Some(dir) = runtime_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    // Soquetes de execuções que já terminaram ficam para trás: limpa.
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let pid = name.strip_prefix("leve-").and_then(|n| n.strip_suffix(".sock"));
        if pid.is_some_and(|p| !PathBuf::from("/proc").join(p).exists()) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let path = dir.join(format!("leve-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(&path) else { return };
    let only_owner = std::os::unix::fs::PermissionsExt::from_mode(0o600);
    let _ = std::fs::set_permissions(&path, only_owner);
    let _ = SOCKET.set(path);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || answer(stream, &tx));
        }
    });
}

fn answer(stream: UnixStream, tx: &Sender<Msg>) {
    let mut line = String::new();
    let Ok(mut out) = stream.try_clone() else { return };
    if BufReader::new(stream).read_line(&mut line).is_err() {
        return;
    }
    let Ok(req) = serde_json::from_str::<Value>(&line) else { return };
    let (reply, wait) = mpsc::channel();
    let tool = req["tool"].as_str().unwrap_or("").to_owned();
    if tx.send(Msg::Ctl(tool, req["args"].clone(), reply)).is_err() {
        return;
    }
    let (ok, text) = match wait.recv_timeout(Duration::from_secs(130)) {
        Ok(Ok(text)) => (true, text),
        Ok(Err(text)) => (false, text),
        Err(_) => (false, "o leve não respondeu a tempo".into()),
    };
    let _ = writeln!(out, "{}", json!({ "ok": ok, "text": text }));
}

/// Roda um comando sem teclado e devolve o que ele escreveu.
fn run_sh(
    script: &str,
    args: &[String],
    env: &[(String, String)],
    root: &std::path::Path,
    limit: u64,
) -> Result<String, String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(format!("{{ {script}\n}} 2>&1"))
        .arg("sh")
        .args(args)
        .current_dir(root)
        .env("LEVE_ROOT", root)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut pipe = child.stdout.take().ok_or("sem saída")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = pipe.read_to_end(&mut out);
        let _ = tx.send(out);
    });
    let Ok(out) = rx.recv_timeout(Duration::from_secs(limit)) else {
        let _ = child.kill();
        return Err(format!("o comando passou de {limit} segundos e foi interrompido"));
    };
    let ok = child.wait().is_ok_and(|s| s.success());
    let text: String = String::from_utf8_lossy(&out).trim().chars().take(8000).collect();
    match (ok, text.is_empty()) {
        (true, true) => Ok("feito (o comando não escreveu nada)".into()),
        (true, false) => Ok(text),
        (false, true) => Err("o comando falhou sem dizer por quê".into()),
        (false, false) => Err(text),
    }
}

impl App {
    /// Responde a uma chamada do MCP. Comando de extensão pode demorar: roda fora do laço da tela.
    /// Liga ou desliga as ferramentas do leve para os agentes; fica gravado.
    pub(crate) fn set_mcp(&mut self, on: bool) {
        self.mcp_on = on;
        if on {
            register();
        }
        if let Some(mark) = off_mark() {
            let _ = if on { std::fs::remove_file(mark) } else { std::fs::write(mark, "") };
        }
        self.msg = if on { "ferramentas do leve ligadas para o Claude" } else { "ferramentas do leve desligadas; Ctrl-A d liga de novo" }.into();
    }

    /// Porta de entrada do MCP interno. As ferramentas só valem com um cofre aberto:
    /// depois de ligar a máquina, a primeira chamada faz o leve pedir a senha do cofre
    /// na tela (ou criar o primeiro cofre), sem a pessoa configurar nada.
    pub(crate) fn ctl_gate(&mut self, tool: &str, a: &Value, reply: Sender<Result<String, String>>) {
        if tool == "leve_conectar" {
            let was = self.mcp_on;
            self.set_mcp(true);
            let _ = reply.send(Ok(if was { "já estava conectado ao leve" } else { "conectado ao leve" }.into()));
            return;
        }
        if !self.mcp_on {
            let _ = reply.send(Err("as ferramentas do leve estão desligadas (a pessoa desligou com Ctrl-A d). Diga isso em uma linha e pergunte se ela quer ligar; se disser que sim, chame leve_conectar e refaça o pedido".into()));
            return;
        }
        if !self.mcp_signed {
            let mut open: Vec<&String> = self.vaults.keys().collect();
            open.sort();
            let Some(name) = open.first().map(|n| (*n).clone()) else {
                let text = if matches!(self.mode, Mode::Form(_)) {
                    "o leve está esperando a pessoa digitar a senha do cofre na tela; peça para ela digitar e tente de novo"
                } else if let Some(first) = vault::list().into_iter().next() {
                    self.ask(Prompt::Unlock(first, false), String::new());
                    "para liberar as ferramentas, o leve pediu a senha do cofre na tela; peça para a pessoa digitar e tente de novo"
                } else {
                    self.ask(Prompt::NewVault, String::new());
                    "ainda não há cofre: o leve abriu na tela o formulário para criar um, com senha; peça para a pessoa preencher e tente de novo"
                };
                let _ = reply.send(Err(text.into()));
                return;
            };
            // A assinatura desta ligação fica guardada no cofre aberto.
            if let Some(v) = self.vaults.get_mut(&name) {
                let group = v.groups.entry(crate::web::GROUP.into()).or_default();
                if !group.contains_key(SIGN) {
                    group.insert(SIGN.into(), crate::web::new_token());
                    if let Err(e) = v.save() {
                        let _ = reply.send(Err(format!("não consegui gravar a assinatura no cofre: {e}")));
                        return;
                    }
                }
            }
            self.mcp_signed = true;
        }
        self.ctl_reply(tool, a, reply);
    }

    pub(crate) fn ctl_reply(&mut self, tool: &str, a: &Value, reply: Sender<Result<String, String>>) {
        let s = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").trim().to_owned();
        if tool == "cofre_rodar" {
            let (name, group, script) = (s("cofre"), s("grupo"), s("comando"));
            let env = match self.vaults.get(&name) {
                None => Err(format!("o cofre {name} não está aberto; use cofre_pedir_senha")),
                Some(v) if !v.groups.contains_key(&group) => Err(format!("o cofre {name} não tem o grupo {group}")),
                Some(_) if script.is_empty() => Err("diga o comando".to_owned()),
                Some(v) => Ok(v.env(&group)),
            };
            let env = match env {
                Ok(env) => env,
                Err(e) => {
                    let _ = reply.send(Err(e));
                    return;
                }
            };
            let root = self.root.clone();
            std::thread::spawn(move || {
                // O que o comando escrever volta sem os valores: no lugar vai o nome do segredo.
                let mut hidden: Vec<&(String, String)> = env.iter().filter(|(_, v)| !v.is_empty()).collect();
                hidden.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
                let clean = |mut text: String| {
                    for (k, v) in &hidden {
                        text = text.replace(v.as_str(), &format!("***{k}***"));
                    }
                    text
                };
                let _ = reply.send(run_sh(&script, &[], &env, &root, 120).map(clean).map_err(clean));
            });
            return;
        }
        if tool == "projeto_buscar" {
            // A primeira busca lê o projeto inteiro: roda fora do laço da tela.
            let (root, text, within) = (self.root.clone(), s("texto"), s("pasta"));
            let limit = a.get("limite").and_then(Value::as_u64).unwrap_or(8) as usize;
            std::thread::spawn(move || {
                let _ = reply.send(crate::search::find(&root, &text, &within, limit));
            });
            return;
        }
        if tool != "extensao_rodar" {
            let _ = reply.send(self.ctl(tool, a));
            return;
        }
        let (ext, title) = (s("extensao"), s("comando"));
        let Some(cmd) = plugins::commands().into_iter().find(|c| c.ext == ext && c.title == title) else {
            let _ = reply.send(Err(format!("a extensão {ext} não tem o comando \"{title}\"; veja os comandos em leve_estado")));
            return;
        };
        let args: Vec<String> = a
            .get("argumentos")
            .and_then(Value::as_array)
            .map(|v| v.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        let root = self.root.clone();
        std::thread::spawn(move || {
            let env = [("LEVE_FILE".to_owned(), String::new()), ("LEVE_EXT_DIR".to_owned(), cmd.dir.to_string_lossy().into_owned())];
            let _ = reply.send(run_sh(&format!("{} \"$@\"", cmd.run), &args, &env, &root, 20));
        });
    }

    /// Atende uma ferramenta do MCP interno.
    pub(crate) fn ctl(&mut self, tool: &str, a: &Value) -> Result<String, String> {
        let s = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").trim().to_owned();
        let flag = |k: &str| a.get(k).and_then(Value::as_bool).unwrap_or(false);
        let typing = matches!(self.mode, Mode::Form(_));
        let busy = || Err("a pessoa está preenchendo um formulário na tela; tente de novo depois".to_owned());
        match tool {
            "leve_estado" => Ok(self.report()),
            "leve_abrir_painel" => {
                if typing {
                    return busy();
                }
                let key = match s("painel").as_str() {
                    "inicio" => {
                        self.mode = Mode::Normal;
                        self.go_home();
                        return Ok("tela inicial aberta".into());
                    }
                    "cofres" => 'l',
                    "loja" => 'j',
                    "plugins" => 'g',
                    "skills" => 's',
                    "agentes" => 'a',
                    "rotinas" => 'o',
                    "comandos" => 'k',
                    "workspaces" => 'w',
                    other => return Err(format!("não conheço o painel {other}")),
                };
                self.leader(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE));
                Ok(format!("painel {} aberto na tela", s("painel")))
            }
            "leve_abrir_terminal" => {
                if typing {
                    return busy();
                }
                let kind = match s("tipo").as_str() {
                    "claude" => Kind::Claude,
                    "codex" => Kind::Codex,
                    _ => Kind::Shell,
                };
                self.mode = Mode::Normal;
                self.new_term(kind, None);
                Ok(if matches!(self.mode, Mode::Accounts(..)) {
                    "escolha a conta na tela do leve"
                } else {
                    "aba nova aberta no leve"
                }.into())
            }
            "leve_abrir_arquivo" => {
                let path = std::fs::canonicalize(self.root.join(s("caminho"))).map_err(|e| e.to_string())?;
                if !path.starts_with(&self.root) || !path.is_file() {
                    return Err("só abro arquivo que está dentro da pasta do projeto".into());
                }
                self.open_file(path, false);
                Ok("arquivo aberto numa aba".into())
            }
            "cofre_pedir_senha" => {
                let name = s("cofre");
                if self.vaults.contains_key(&name) {
                    return Ok(format!("o cofre {name} já está aberto"));
                }
                if !vault::exists(&name) {
                    return Err(format!("não existe o cofre {name}"));
                }
                if typing {
                    return busy();
                }
                self.ask(Prompt::Unlock(name.clone(), false), String::new());
                Ok(format!("pedi a senha do cofre {name} na tela; espere a pessoa digitar e confira com leve_estado"))
            }
            "memoria_lembrar" => crate::memory::add(&self.root, flag("geral"), &s("texto")),
            "memoria_buscar" => {
                let found = crate::memory::find(&self.root, &s("texto"));
                if found.is_empty() {
                    return Ok("nenhuma anotação".into());
                }
                Ok(crate::memory::show(&found))
            }
            "memoria_esquecer" => {
                let n = a.get("numero").and_then(Value::as_u64).unwrap_or(0) as usize;
                crate::memory::remove(&self.root, flag("geral"), n)
            }
            "cofre_pedir_valor" => {
                let (name, group, key) = (s("cofre"), s("grupo"), s("nome"));
                vault::valid_name(&group)?;
                vault::valid_key(&key)?;
                if !self.vaults.contains_key(&name) {
                    return Err(format!("o cofre {name} não está aberto; use cofre_pedir_senha"));
                }
                if typing {
                    return busy();
                }
                self.ask(Prompt::SecretValue(name.clone(), group.clone(), key.clone()), String::new());
                Ok(format!("pedi na tela o valor de {key} ({name}/{group}); a pessoa digita e você não o recebe. Confira com leve_estado se o segredo já existe antes de usá-lo"))
            }
            "cofre_criar_grupo" | "cofre_definir_segredo" => {
                let (name, group) = (s("cofre"), s("grupo"));
                vault::valid_name(&group)?;
                let Some(v) = self.vaults.get_mut(&name) else {
                    return Err(format!("o cofre {name} não está aberto; use cofre_pedir_senha"));
                };
                let done = if tool == "cofre_criar_grupo" {
                    v.groups.entry(group.clone()).or_default();
                    format!("grupo {group} criado no cofre {name}")
                } else {
                    let key = s("nome");
                    vault::valid_key(&key)?;
                    // O valor vai como veio: espaço no começo ou no fim pode fazer parte dele.
                    let value = a.get("valor").and_then(Value::as_str).unwrap_or("");
                    if value.is_empty() {
                        return Err("o valor não pode ficar vazio".into());
                    }
                    let replace = a.get("substituir").and_then(Value::as_bool).unwrap_or(false);
                    let g = v.groups.entry(group.clone()).or_default();
                    if g.contains_key(&key) && !replace {
                        return Err(format!("o segredo {key} já existe; para trocar o valor, mande substituir"));
                    }
                    g.insert(key.clone(), value.to_owned());
                    format!("segredo {key} gravado em {name}/{group}")
                };
                v.save().map_err(|e| format!("não gravei o cofre: {e}"))?;
                // Painel do cofre aberto na tela: mostra o que mudou.
                match std::mem::replace(&mut self.mode, Mode::Normal) {
                    Mode::Groups(n, _, sel) => self.open_groups(n, sel),
                    Mode::Secrets(n, g, _, sel, _) => self.open_secrets(n, g, sel),
                    other => self.mode = other,
                }
                Ok(done)
            }
            "cofre_usar_grupo" => {
                let (name, group) = (s("cofre"), s("grupo"));
                if group.is_empty() {
                    self.pick = None;
                    return Ok("as abas novas não recebem segredos".into());
                }
                let known = self.vaults.get(&name).map(|v| v.groups.contains_key(&group));
                match known {
                    None => Err(format!("o cofre {name} não está aberto; use cofre_pedir_senha")),
                    Some(false) => Err(format!("o cofre {name} não tem o grupo {group}")),
                    Some(true) => {
                        self.pick = Some((name.clone(), group.clone()));
                        Ok(format!("as abas abertas a partir de agora recebem os segredos de {name}/{group}"))
                    }
                }
            }
            "loja_instalar" => {
                let (ext, repo) = (s("extensao"), s("repositorio"));
                if !repo.is_empty() {
                    let (name, argv, cwd) = plugins::clone_cmd(&plugins::github_url(&repo)?)?;
                    self.run_in_term(format!("instala {name}"), argv, cwd);
                    return Ok(format!("clonando {name} numa aba do leve; confira o resultado com leve_estado"));
                }
                if !plugins::store_fetched() {
                    self.fetch_store();
                    return Err("estou baixando o catálogo da loja numa aba; tente de novo em instantes".into());
                }
                let items = plugins::store();
                let item = items.iter().find(|i| i.name == ext).ok_or(format!("a loja não tem a extensão {ext}"))?;
                let done = plugins::store_install(item)?;
                self.langs = crate::syntax::load();
                Ok(done)
            }
            _ => {
                let done = crate::skills::tool(&self.root, tool, a).ok_or(format!("não conheço a ferramenta {tool}"))?;
                // Painel de skills aberto na tela, e a árvore: mostram o que mudou.
                if let Mode::Skills(_, sel) = self.mode {
                    self.mode = Mode::Skills(crate::skills::list(&self.root), sel);
                }
                self.tree.rebuild();
                done
            }
        }
    }

    /// Retrato do editor para o agente. Dos segredos, só os nomes.
    fn report(&self) -> String {
        let tabs: Vec<Value> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let (kind, name) = match t {
                    Tab::Term(t) if t.kind == Kind::Claude => ("claude", t.name.clone()),
                    Tab::Term(t) if t.kind == Kind::Codex => ("codex", t.name.clone()),
                    Tab::Term(t) => ("terminal", t.name.clone()),
                    Tab::File(d) => ("arquivo", d.path.display().to_string()),
                    Tab::Image(m) => ("imagem", m.path.display().to_string()),
                };
                json!({ "tipo": kind, "nome": name, "ativa": i == self.active })
            })
            .collect();
        let vaults: Vec<Value> = vault::list()
            .into_iter()
            .map(|name| match self.vaults.get(&name) {
                Some(v) => {
                    let groups: Vec<Value> = v
                        .groups
                        .iter()
                        .map(|(g, secrets)| json!({ "grupo": g, "segredos": secrets.keys().collect::<Vec<_>>() }))
                        .collect();
                    json!({ "cofre": name, "aberto": true, "grupos": groups })
                }
                None => json!({ "cofre": name, "aberto": false }),
            })
            .collect();
        let store: Vec<Value> = plugins::store()
            .iter()
            .map(|i| json!({ "extensao": i.name, "descricao": i.desc, "instalada": i.installed }))
            .collect();
        let installed: Vec<String> = plugins::list().into_iter().map(|p| p.name).collect();
        let commands: Vec<Value> = plugins::commands()
            .iter()
            .map(|c| json!({ "extensao": c.ext, "comando": c.title }))
            .collect();
        json!({
            "versao": env!("CARGO_PKG_VERSION"),
            "projeto": self.root,
            "abas": tabs,
            "cofres": vaults,
            "grupo_em_uso": self.pick.as_ref().map(|(v, g)| format!("{v}/{g}")),
            "extensoes_instaladas": installed,
            "comandos": commands,
            "loja": store,
        })
        .to_string()
    }
}
