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

/// Configuração que as abas do Claude recebem em `--mcp-config`.
pub fn claude_config() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let sock = socket()?;
    Some(
        json!({ "mcpServers": { "leve": {
            "command": exe,
            "args": ["mcp"],
            "env": { "LEVE_SOCK": sock },
        }}})
        .to_string(),
    )
}

fn tools() -> Value {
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
    ])
}

/// Repassa a chamada ao leve aberto e devolve (deu certo, texto).
fn forward(tool: &str, args: &Value) -> (bool, String) {
    let closed = (false, "o leve não está aberto, ou esta aba não foi aberta por ele".to_owned());
    let Some(path) = std::env::var_os("LEVE_SOCK") else { return closed };
    let Ok(mut stream) = UnixStream::connect(path) else { return closed };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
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
                "instructions": "Ferramentas do editor leve, onde esta conversa está aberta. Comece por leve_estado. Valores de segredos nunca são mostrados; para usá-los num comando, escolha o grupo com cofre_usar_grupo e abra uma aba nova.",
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
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).or_else(crate::state::state_dir);
    let Some(dir) = dir else { return };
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
    let (ok, text) = match wait.recv_timeout(Duration::from_secs(25)) {
        Ok(Ok(text)) => (true, text),
        Ok(Err(text)) => (false, text),
        Err(_) => (false, "o leve não respondeu a tempo".into()),
    };
    let _ = writeln!(out, "{}", json!({ "ok": ok, "text": text }));
}

impl App {
    /// Atende uma ferramenta do MCP interno.
    pub(crate) fn ctl(&mut self, tool: &str, a: &Value) -> Result<String, String> {
        let s = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").trim().to_owned();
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
            _ => Err(format!("não conheço a ferramenta {tool}")),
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
        json!({
            "versao": env!("CARGO_PKG_VERSION"),
            "projeto": self.root,
            "abas": tabs,
            "cofres": vaults,
            "grupo_em_uso": self.pick.as_ref().map(|(v, g)| format!("{v}/{g}")),
            "extensoes_instaladas": installed,
            "loja": store,
        })
        .to_string()
    }
}
