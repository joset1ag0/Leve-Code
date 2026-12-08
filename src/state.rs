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
        history: Vec<String>,
        #[serde(default)]
        agent: Option<String>,
        #[serde(default)]
        cmds: Vec<String>,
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

fn file_for(root: &Path) -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".local").join("state")))?;
    let name: String = root
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '.' || c == '_' { c } else { '-' })
        .collect();
    Some(base.join("leve").join(format!("{name}.json")))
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
