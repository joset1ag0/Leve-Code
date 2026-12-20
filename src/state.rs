//! Estado do espaço de trabalho, gravado em disco para sobreviver a desligar o computador.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::term::Kind;

#[derive(Serialize, Deserialize)]
pub enum TabState {
    Term {
        name: String,
        kind: Kind,
        cwd: PathBuf,
        claude_id: Option<String>,
        #[serde(default)]
        accounts: Vec<crate::accounts::Account>,
        history: Vec<String>,
        #[serde(default)]
        agent: Option<String>,
        /// Comando que abre o Claude na aba; vazio é `claude`.
        #[serde(default)]
        program: String,
        #[serde(default)]
        cmds: Vec<String>,
        /// Cor da guia: 0 é sem cor.
        #[serde(default)]
        color: u8,
        /// Cofre e grupo de segredos da aba (só os nomes; os valores ficam no cofre).
        #[serde(default)]
        secrets: Option<(String, String)>,
    },
    File {
        path: PathBuf,
        cy: usize,
    },
}

#[derive(Serialize, Deserialize, Default)]
pub struct State {
    pub tabs: Vec<TabState>,
    pub active: usize,
    pub expanded: Vec<PathBuf>,
    pub sidebar_hidden: bool,
    /// Pasta deste estado, para o seletor de workspaces listar.
    #[serde(default)]
    pub root: PathBuf,
    /// Cofre e grupo de segredos que as abas novas deste workspace usam.
    #[serde(default)]
    pub pick: Option<(String, String)>,
}

pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
}

pub fn config() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".config")))?;
    Some(base.join("leve"))
}

pub fn state_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".local").join("state")))?;
    Some(base.join("leve"))
}

/// Pastas já usadas que ainda existem, da mais recente para a mais antiga.
pub fn workspaces() -> Vec<PathBuf> {
    let Some(Ok(rd)) = state_dir().map(std::fs::read_dir) else { return Vec::new() };
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let when = e.metadata().ok()?.modified().ok()?;
            let st: State = serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok()?;
            st.root.is_dir().then_some((when, st.root))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, p)| p).collect()
}

fn file_for(root: &Path) -> Option<PathBuf> {
    let name: String = root
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '.' || c == '_' { c } else { '-' })
        .collect();
    Some(state_dir()?.join(format!("{name}.json")))
}

pub fn load(root: &Path) -> State {
    file_for(root)
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save(root: &Path, state: &State) -> Result<(), String> {
    let file = file_for(root).ok_or("sem pasta de usuário")?;
    std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
    let tmp = file.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(state).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &file).map_err(|e| e.to_string())
}
