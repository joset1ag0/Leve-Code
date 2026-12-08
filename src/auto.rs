//! Agentes (formato do Claude Code, em `.claude/agents/`) e rotinas do projeto
//! (`.leve/rotinas/`): um arquivo de texto por item, com cabeçalho `---`.

use std::path::{Path, PathBuf};

use crate::state::home;

/// Separa o cabeçalho `chave: valor` do corpo.
pub fn frontmatter(text: &str) -> (Vec<(String, String)>, String) {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return (Vec::new(), text.to_owned());
    }
    let mut meta = Vec::new();
    for l in lines.by_ref() {
        if l.trim() == "---" {
            break;
        }
        if let Some((k, v)) = l.split_once(':') {
            meta.push((k.trim().to_owned(), v.trim().trim_matches('"').to_owned()));
        }
    }
    (meta, lines.collect::<Vec<_>>().join("\n").trim().to_owned())
}

fn get(meta: &[(String, String)], key: &str) -> Option<String> {
    meta.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()).filter(|v| !v.is_empty())
}

fn valid(name: &str) -> Result<(), String> {
    let ok = !name.is_empty()
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if ok {
        Ok(())
    } else {
        Err("nome só com minúsculas, números e hífen".into())
    }
}

fn md_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<PathBuf> =
        rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "md")).collect();
    v.sort();
    v
}

fn create(dir: PathBuf, name: &str, body: String) -> Result<PathBuf, String> {
    valid(name)?;
    let file = dir.join(format!("{name}.md"));
    if file.exists() {
        return Err("já existe um com esse nome".into());
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(&file, body).map_err(|e| e.to_string())?;
    Ok(file)
}

pub struct Agent {
    pub name: String,
    pub path: PathBuf,
    pub desc: String,
    pub global: bool,
}

pub fn agents(root: &Path) -> Vec<Agent> {
    let mut dirs = vec![(root.join(".claude").join("agents"), false)];
    if let Some(h) = home() {
        dirs.push((h.join(".claude").join("agents"), true));
    }
    let mut out = Vec::new();
    for (dir, global) in dirs {
        for path in md_files(&dir) {
            let (meta, _) = frontmatter(&std::fs::read_to_string(&path).unwrap_or_default());
            let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let name = get(&meta, "name").unwrap_or(stem);
            let desc = get(&meta, "description").unwrap_or_default();
            out.push(Agent { name, path, desc, global });
        }
    }
    out
}

pub fn create_agent(root: &Path, name: &str) -> Result<PathBuf, String> {
    let body = format!(
        "---\nname: {name}\ndescription: Descreva quando este agente deve ser usado.\n---\n\nVocê é o agente {name}. Escreva aqui como ele deve trabalhar.\n"
    );
    create(root.join(".claude").join("agents"), name, body)
}

pub struct Routine {
    pub name: String,
    pub path: PathBuf,
    /// Intervalo em segundos; sem ele a rotina só roda quando mandada.
    pub every: Option<u64>,
    pub agent: Option<String>,
    pub command: Option<String>,
    pub prompt: String,
}

pub fn seconds(text: &str) -> Option<u64> {
    let t = text.trim();
    let (num, unit) = t.split_at(t.len().checked_sub(1)?);
    let mult = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86400,
        _ => return None,
    };
    num.trim().parse::<u64>().ok().filter(|n| *n > 0).map(|n| n * mult)
}

pub fn routines(root: &Path) -> Vec<Routine> {
    md_files(&root.join(".leve").join("rotinas"))
        .into_iter()
        .map(|path| {
            let (meta, prompt) = frontmatter(&std::fs::read_to_string(&path).unwrap_or_default());
            Routine {
                name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                every: get(&meta, "every").and_then(|e| seconds(&e)),
                agent: get(&meta, "agent"),
                command: get(&meta, "command"),
                prompt,
                path,
            }
        })
        .collect()
}

pub fn create_routine(root: &Path, name: &str) -> Result<PathBuf, String> {
    let body = "---\n# every: 30m      (repete enquanto o leve estiver aberto: 30s, 5m, 2h, 1d)\n# agent: nome      (roda com um agente)\n# command: cargo test   (roda um comando em vez de pedir ao Claude)\n---\n\nEscreva aqui o pedido que o Claude deve cumprir.\n".to_owned();
    create(root.join(".leve").join("rotinas"), name, body)
}

impl Routine {
    /// Agendada roda e termina (`claude -p`); mandada à mão abre a conversa.
    pub fn argv(&self, scheduled: bool) -> Vec<String> {
        if let Some(cmd) = &self.command {
            return ["sh", "-c", cmd].map(String::from).to_vec();
        }
        let mut v = vec!["claude".to_owned()];
        if scheduled {
            v.push("-p".into());
        }
        if let Some(a) = &self.agent {
            v.extend(["--agent".to_owned(), a.clone()]);
        }
        v.push(self.prompt.clone());
        v
    }

    pub fn label(&self) -> String {
        let when = match self.every {
            Some(s) if s % 86400 == 0 => format!("a cada {} d", s / 86400),
            Some(s) if s % 3600 == 0 => format!("a cada {} h", s / 3600),
            Some(s) if s % 60 == 0 => format!("a cada {} min", s / 60),
            Some(s) => format!("a cada {s} s"),
            None => "só quando mandada".into(),
        };
        let what = match (&self.command, &self.agent) {
            (Some(c), _) => format!("comando: {c}"),
            (None, Some(a)) => format!("Claude com o agente {a}"),
            (None, None) => "Claude".into(),
        };
        format!("{when} · {what}")
    }
}
