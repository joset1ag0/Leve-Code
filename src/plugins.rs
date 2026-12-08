//! Plugins e extensões: pastas em `~/.config/leve/plugins/`, em geral clonadas do git.
//!
//! Plugin comum: entra no ambiente pelo que traz (skills com SKILL.md, plugin do
//! Claude Code em `.claude-plugin/plugin.json`, executáveis em `bin/`).
//!
//! Extensão: tem um `leve.json` na raiz, que é o contrato (ver EXTENSOES.md). Além do
//! que um plugin traz, declara comandos e linguagens. Regra: não passa de 1 MB.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::syntax::Raw;

pub const CONTRACT: u32 = 1;
pub const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Deserialize, Clone)]
pub struct Command {
    pub title: String,
    pub run: String,
}

#[derive(Deserialize)]
pub struct Manifest {
    pub contract: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub commands: Vec<Command>,
    #[serde(default)]
    pub langs: Vec<Raw>,
}

pub enum Kind {
    Plugin,
    Ext(Manifest),
    /// Extensão que quebra o contrato: nada dela é carregado.
    Refused(String),
}

pub struct Plugin {
    pub name: String,
    pub dir: PathBuf,
    pub kind: Kind,
    pub skills: usize,
    pub claude: usize,
    pub bin: bool,
}

/// Comando de extensão pronto para rodar.
pub struct ExtCommand {
    pub ext: String,
    pub dir: PathBuf,
    pub title: String,
    pub run: String,
}

pub fn dir() -> Option<PathBuf> {
    Some(crate::state::config()?.join("plugins"))
}

/// Tamanho da pasta sem o `.git`; para de somar ao passar do limite.
fn size(dir: &Path, total: &mut u64) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        if *total > MAX_BYTES || e.file_name() == ".git" {
            continue;
        }
        match e.path().symlink_metadata() {
            Ok(m) if m.is_dir() => size(&e.path(), total),
            Ok(m) => *total += m.len(),
            Err(_) => {}
        }
    }
}

fn inspect(dir: &Path) -> Kind {
    let Ok(bytes) = std::fs::read(dir.join("leve.json")) else { return Kind::Plugin };
    let mut total = 0;
    size(dir, &mut total);
    if total > MAX_BYTES {
        return Kind::Refused("passa de 1 MB".into());
    }
    match serde_json::from_slice::<Manifest>(&bytes) {
        Err(e) => Kind::Refused(format!("leve.json inválido: {e}")),
        Ok(m) if m.contract != CONTRACT => {
            Kind::Refused(format!("contrato {} não suportado (este leve entende o {CONTRACT})", m.contract))
        }
        Ok(m) => Kind::Ext(m),
    }
}

fn all() -> Vec<(PathBuf, Kind)> {
    let Some(Ok(rd)) = dir().map(std::fs::read_dir) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    v.sort();
    v.into_iter().map(|p| (inspect(&p), p)).map(|(k, p)| (p, k)).collect()
}

/// Pastas cujo conteúdo entra no ambiente: tudo, menos extensão recusada.
fn roots() -> Vec<PathBuf> {
    all().into_iter().filter(|(_, k)| !matches!(k, Kind::Refused(_))).map(|(p, _)| p).collect()
}

/// Pastas que contêm `marker`, sem entrar em dependências nem em pastas ocultas.
fn find(dir: &Path, marker: &str, depth: usize, out: &mut Vec<PathBuf>) {
    if dir.join(marker).is_file() {
        out.push(dir.to_path_buf());
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    if depth == 0 {
        return;
    }
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let skip = matches!(name.as_str(), "node_modules" | "target" | "vendor" | "dist")
            || (name.starts_with('.') && name != ".claude");
        if !skip && e.file_type().is_ok_and(|t| t.is_dir()) {
            find(&e.path(), marker, depth - 1, out);
        }
    }
}

fn found(root: &Path, marker: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    find(root, marker, 5, &mut out);
    out
}

pub fn skill_dirs() -> Vec<PathBuf> {
    roots().iter().flat_map(|r| found(r, "SKILL.md")).collect()
}

pub fn claude_dirs() -> Vec<PathBuf> {
    roots().iter().flat_map(|r| found(r, ".claude-plugin/plugin.json")).collect()
}

pub fn bin_dirs() -> Vec<PathBuf> {
    roots().into_iter().map(|r| r.join("bin")).filter(|b| b.is_dir()).collect()
}

pub fn langs() -> Vec<Raw> {
    all().into_iter().filter_map(|(_, k)| if let Kind::Ext(m) = k { Some(m.langs) } else { None }).flatten().collect()
}

pub fn commands() -> Vec<ExtCommand> {
    let mut out = Vec::new();
    for (dir, kind) in all() {
        if let Kind::Ext(m) = kind {
            for c in m.commands {
                out.push(ExtCommand { ext: m.name.clone(), dir: dir.clone(), title: c.title, run: c.run });
            }
        }
    }
    out
}

pub fn list() -> Vec<Plugin> {
    all()
        .into_iter()
        .map(|(dir, kind)| Plugin {
            name: dir.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            skills: found(&dir, "SKILL.md").len(),
            claude: found(&dir, ".claude-plugin/plugin.json").len(),
            bin: dir.join("bin").is_dir(),
            kind,
            dir,
        })
        .collect()
}

impl Plugin {
    pub fn label(&self) -> String {
        let mut parts = Vec::new();
        match &self.kind {
            Kind::Refused(why) => return format!("{}  EXTENSÃO RECUSADA: {why}", self.name),
            Kind::Ext(m) => {
                parts.push(format!("extensão: {}", m.description));
                if !m.commands.is_empty() {
                    parts.push(format!("{} comando(s)", m.commands.len()));
                }
                if !m.langs.is_empty() {
                    parts.push(format!("{} linguagem(ns)", m.langs.len()));
                }
            }
            Kind::Plugin => {}
        }
        if self.skills > 0 {
            parts.push(format!("{} skill(s)", self.skills));
        }
        if self.claude > 0 {
            parts.push("plugin do Claude Code".into());
        }
        if self.bin {
            parts.push("bin no PATH".into());
        }
        if parts.is_empty() {
            parts.push("só a pasta (sem skill, plugin do Claude nem bin)".into());
        }
        format!("{}  {}", self.name, parts.join(" · "))
    }
}

/// Comando que clona o repositório; roda num terminal para a senha/SSH aparecer.
pub fn clone_cmd(url: &str) -> Result<(String, Vec<String>, PathBuf), String> {
    let url = url.trim();
    if url.is_empty() || url.starts_with('-') || url.contains(char::is_whitespace) {
        return Err("endereço inválido".into());
    }
    let name = url
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .rsplit(['/', ':'])
        .next()
        .unwrap_or_default()
        .to_owned();
    let ok = !name.is_empty()
        && !name.starts_with('.')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if !ok {
        return Err("não consegui tirar o nome do repositório desse endereço".into());
    }
    let base = dir().ok_or("sem pasta de usuário")?;
    if base.join(&name).exists() {
        return Err(format!("o plugin {name} já existe: use u para atualizar"));
    }
    std::fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    let argv = ["git", "clone", "--depth", "1", "--", url, &name].map(String::from).to_vec();
    Ok((name, argv, base))
}

pub fn remove(p: &Plugin) -> Result<(), String> {
    if dir().as_deref() != p.dir.parent() {
        return Err("fora da pasta de plugins".into());
    }
    if p.dir.is_symlink() {
        std::fs::remove_file(&p.dir).map_err(|e| e.to_string())
    } else {
        std::fs::remove_dir_all(&p.dir).map_err(|e| e.to_string())
    }
}
