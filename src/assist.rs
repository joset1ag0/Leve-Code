//! Quando o assistente acorda: de quanto em quanto tempo, em que horário dorme,
//! e se acorda também com o leve fechado.
//!
//! Com o leve aberto, quem acorda o assistente é o próprio editor, contando o que
//! aconteceu nele. Com o leve fechado, é o comando `leve acordar`, que um
//! temporizador do sistema (systemd do usuário) chama a cada minuto: ele olha as
//! pastas configuradas e, na hora de cada uma, mostra ao assistente o que mudou
//! no git. O assistente anota na memória e deixa um recado em `.leve/diario.md`.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::json;

const UNIT: &str = "leve-assistente";

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Cfg {
    /// Intervalo entre dois despertares, em segundos; 0 é nunca.
    pub every: u64,
    /// Horário em que dorme: minuto do dia em que começa e em que acaba.
    pub sleep: Option<(u16, u16)>,
    /// Acorda também com o leve fechado.
    pub closed: bool,
}

impl Default for Cfg {
    fn default() -> Self {
        Cfg { every: 120, sleep: None, closed: false }
    }
}

fn file() -> Option<PathBuf> {
    Some(crate::state::config()?.join("assistente.json"))
}

fn all() -> BTreeMap<String, Cfg> {
    file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn load(root: &Path) -> Cfg {
    all().remove(&*root.to_string_lossy()).unwrap_or_default()
}

/// Grava a configuração da pasta e liga ou desliga o temporizador do sistema.
pub fn save(root: &Path, cfg: &Cfg) -> Result<(), String> {
    let mut map = all();
    map.insert(root.to_string_lossy().into_owned(), cfg.clone());
    let f = file().ok_or("sem pasta de usuário")?;
    std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(f, serde_json::to_vec_pretty(&map).unwrap_or_default()).map_err(|e| e.to_string())?;
    timer(map.values().any(|c| c.closed && c.every > 0))
}

/// "22:00-07:00" vira (minuto em que dorme, minuto em que acorda).
pub fn parse_sleep(text: &str) -> Result<Option<(u16, u16)>, String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let minute = |s: &str| -> Option<u16> {
        let (h, m) = s.trim().split_once(':')?;
        let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
        (h < 24 && m < 60).then_some(h * 60 + m)
    };
    let parsed = t.split_once('-').and_then(|(a, b)| Some((minute(a)?, minute(b)?)));
    parsed.map(Some).ok_or("escreva o horário assim: 22:00-07:00".into())
}

pub fn show_sleep(sleep: Option<(u16, u16)>) -> String {
    sleep.map_or(String::new(), |(a, b)| format!("{:02}:{:02}-{:02}:{:02}", a / 60, a % 60, b / 60, b % 60))
}

pub fn show_every(secs: u64) -> String {
    match secs {
        0 => String::new(),
        s if s % 3600 == 0 => format!("{}h", s / 3600),
        s if s % 60 == 0 => format!("{}m", s / 60),
        s => format!("{s}s"),
    }
}

/// Hora local de agora, como "AAAA-MM-DD HH:MM".
fn now() -> String {
    let out = Command::new("date").arg("+%Y-%m-%d %H:%M").output().ok();
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default()
}

impl Cfg {
    /// Está no horário de dormir.
    pub fn asleep(&self) -> bool {
        let Some((from, to)) = self.sleep else { return false };
        let clock = now();
        let hm = clock.rsplit(' ').next().and_then(|t| t.split_once(':'));
        let Some(minute) = hm.and_then(|(h, m)| Some(h.parse::<u16>().ok()? * 60 + m.parse::<u16>().ok()?)) else {
            return false;
        };
        // O horário pode atravessar a meia-noite.
        if from <= to { minute >= from && minute < to } else { minute >= from || minute < to }
    }
}

fn state(root: &Path, what: &str) -> Option<PathBuf> {
    let name = root.to_string_lossy().replace('/', "-");
    Some(crate::state::state_dir()?.join("assistente").join(format!("{name}.{what}")))
}

/// Marca que este leve está aberto na pasta: `leve acordar` não mexe nela enquanto isso.
pub fn mark_open(root: &Path) {
    let Some(dir) = crate::state::state_dir().map(|d| d.join("abertos")) else { return };
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(std::process::id().to_string()), root.to_string_lossy().as_bytes());
}

fn open_in_editor(root: &Path) -> bool {
    let Some(dir) = crate::state::state_dir().map(|d| d.join("abertos")) else { return false };
    let mut open = false;
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        // Marca de um leve que já fechou fica para trás: limpa.
        if !Path::new("/proc").join(e.file_name()).exists() {
            let _ = std::fs::remove_file(e.path());
        } else if std::fs::read_to_string(e.path()).is_ok_and(|r| Path::new(&r) == root) {
            open = true;
        }
    }
    open
}

/// Liga ou desliga o temporizador do sistema que chama `leve acordar` a cada minuto.
fn timer(on: bool) -> Result<(), String> {
    let systemctl = |args: &[&str]| {
        Command::new("systemctl").arg("--user").args(args).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    };
    if !on {
        systemctl(&["disable", "--now", &format!("{UNIT}.timer")]);
        return Ok(());
    }
    let dir = crate::state::home().ok_or("sem pasta de usuário")?.join(".config/systemd/user");
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // O temporizador roda fora do terminal: leva o PATH de agora, para achar o claude e o git.
    let path = std::env::var("PATH").unwrap_or_default();
    let service = format!(
        "[Unit]\nDescription=leve: acorda o assistente\n\n[Service]\nType=oneshot\nEnvironment=PATH={path}\nExecStart={} acordar\n",
        exe.display()
    );
    let timer = "[Unit]\nDescription=leve: acorda o assistente\n\n[Timer]\nOnCalendar=minutely\nAccuracySec=10s\n\n[Install]\nWantedBy=timers.target\n";
    let fail = |e: std::io::Error| e.to_string();
    std::fs::create_dir_all(&dir).map_err(fail)?;
    std::fs::write(dir.join(format!("{UNIT}.service")), service).map_err(fail)?;
    std::fs::write(dir.join(format!("{UNIT}.timer")), timer).map_err(fail)?;
    systemctl(&["daemon-reload"]);
    if systemctl(&["enable", "--now", &format!("{UNIT}.timer")]) {
        Ok(())
    } else {
        Err("gravei a configuração, mas não liguei o temporizador (systemd do usuário); com o leve fechado ele não acorda".into())
    }
}

/// Pergunta ao Claude Code sem conversa, com o papel dado e só as ferramentas de memória.
pub fn claude(root: &Path, role: &str, input: &str, mcp_config: &str) -> Result<String, String> {
    let mut child = Command::new("claude")
        .args(["-p", "--no-session-persistence", "--strict-mcp-config", "--append-system-prompt", role])
        // Sem os ganchos da pessoa: esta conversa não é dela, e eles mexeriam na pasta.
        .args(["--settings", r#"{"disableAllHooks":true}"#])
        .args(["--allowedTools", "mcp__leve__memoria_buscar,mcp__leve__memoria_lembrar,mcp__leve__memoria_esquecer,mcp__leve__leve_estado"])
        .args(["--disallowedTools", "Bash,Edit,Write,NotebookEdit", "--mcp-config", mcp_config])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("não consegui chamar o Claude Code: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    let mut pipe = child.stdout.take().ok_or("sem saída")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = pipe.read_to_end(&mut out);
        let _ = tx.send(out);
    });
    let Ok(out) = rx.recv_timeout(Duration::from_secs(140)) else {
        let _ = child.kill();
        return Err("o assistente demorou demais para responder".into());
    };
    let _ = child.wait();
    let text = String::from_utf8_lossy(&out).trim().to_owned();
    if text.is_empty() {
        return Err("o assistente não respondeu".into());
    }
    Ok(text)
}

fn git(root: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(root).args(args).stderr(Stdio::null()).output().ok();
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default()
}

/// Uma pasta na hora de acordar, com o leve fechado.
fn wake(root: &Path, cfg: &Cfg) -> Option<String> {
    if cfg.every == 0 || !cfg.closed || cfg.asleep() || !root.is_dir() || open_in_editor(root) {
        return None;
    }
    let (last, seen) = (state(root, "ultimo")?, state(root, "visto")?);
    let age = std::fs::metadata(&last).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
    if age.is_some_and(|a| a.as_secs() < cfg.every) {
        return None;
    }
    let _ = std::fs::create_dir_all(last.parent()?);
    let _ = std::fs::write(&last, "");
    let commits = git(root, &["log", "-15", "--format=%h %ad %s", "--date=short"]);
    let status: String = git(root, &["status", "--short", "--", ".", ":!.leve"]).lines().take(40).collect::<Vec<_>>().join("\n");
    let changes = format!("Últimos commits:\n{commits}\n\nArquivos mexidos e ainda sem commit:\n{status}");
    // Nada mudou desde o último despertar: não gasta uma pergunta à toa.
    if (commits.is_empty() && status.is_empty()) || std::fs::read_to_string(&seen).is_ok_and(|s| s == changes) {
        return Some("nada mudou".into());
    }
    let exe = std::env::current_exe().ok()?;
    let config = json!({ "mcpServers": { "leve": { "command": exe, "args": ["mcp"], "env": { "LEVE_ROOT": root } } } });
    let input = format!(
        "[aviso automático do leve] Você acordou sozinho, com o editor fechado. É o que mudou no projeto desde a última vez:\n<mudancas>\n{changes}\n</mudancas>\nAnote na memória o que merecer (decisão, pendência, algo que a pessoa vai querer lembrar). Depois escreva um recado de até 3 linhas para ela ler quando voltar."
    );
    let reply = match claude(root, &crate::memory::role(root), &input, &config.to_string()) {
        Ok(text) => text,
        Err(e) => return Some(e),
    };
    let _ = std::fs::write(&seen, &changes);
    let diary = root.join(".leve").join("diario.md");
    let _ = std::fs::create_dir_all(diary.parent()?);
    let mut text = std::fs::read_to_string(&diary).unwrap_or_else(|_| "# Diário do assistente\n".into());
    text.push_str(&format!("\n## {}\n\n{reply}\n", now()));
    let _ = std::fs::write(&diary, text);
    Some("acordou e deixou um recado em .leve/diario.md".into())
}

/// `leve acordar`: o que o temporizador do sistema chama a cada minuto.
pub fn run() {
    for (root, cfg) in all() {
        if let Some(done) = wake(Path::new(&root), &cfg) {
            println!("{root}: {done}");
        }
    }
}
