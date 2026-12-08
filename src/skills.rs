//! Biblioteca de skills: pastas com SKILL.md que o Claude Code carrega quando
//! ligadas em `<projeto>/.claude/skills/`.

use std::path::{Path, PathBuf};

use crate::state::home;

#[derive(PartialEq, Clone, Copy)]
pub enum Status {
    On,
    Off,
    Global,
}

pub struct Skill {
    pub name: String,
    pub dir: PathBuf,
    pub desc: String,
    pub status: Status,
}

/// Onde as skills novas são criadas.
pub fn library_dir() -> Option<PathBuf> {
    Some(crate::state::config()?.join("skills"))
}

/// Pastas candidatas a skill: filhas da biblioteca e de ~/.agents/skills, mais as dos plugins.
fn candidates() -> Vec<PathBuf> {
    let mut sources: Vec<PathBuf> = library_dir().into_iter().collect();
    if let Some(h) = home() {
        sources.push(h.join(".agents").join("skills"));
    }
    let mut v: Vec<PathBuf> = sources
        .iter()
        .filter_map(|s| std::fs::read_dir(s).ok())
        .flat_map(|rd| rd.flatten().map(|e| e.path()))
        .collect();
    v.extend(crate::plugins::skill_dirs());
    v
}

fn description(skill_md: &Path) -> String {
    let text = std::fs::read_to_string(skill_md).unwrap_or_default();
    text.lines()
        .skip_while(|l| l.trim() != "---")
        .skip(1)
        .take_while(|l| l.trim() != "---")
        .find_map(|l| l.strip_prefix("description:"))
        .map(|d| d.trim().trim_matches('"').to_owned())
        .unwrap_or_default()
}

pub fn list(root: &Path) -> Vec<Skill> {
    let global = home().map(|h| h.join(".claude").join("skills"));
    let project = root.join(".claude").join("skills");
    let mut out: Vec<Skill> = Vec::new();
    for dir in candidates() {
        let name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !dir.join("SKILL.md").is_file() || out.iter().any(|s| s.name == name) {
            continue;
        }
        let status = if project.join(&name).symlink_metadata().is_ok() {
            Status::On
        } else if global.as_ref().is_some_and(|g| g.join(&name).exists()) {
            Status::Global
        } else {
            Status::Off
        };
        out.push(Skill { desc: description(&dir.join("SKILL.md")), name, dir, status });
    }
    out.sort_by(|a, b| {
        (a.status == Status::Global).cmp(&(b.status == Status::Global)).then(a.name.cmp(&b.name))
    });
    out
}

/// Liga ou desliga a skill no projeto por link simbólico.
pub fn toggle(root: &Path, skill: &Skill) -> Result<String, String> {
    let link = root.join(".claude").join("skills").join(&skill.name);
    match skill.status {
        Status::Global => Err("já vale em todo projeto (~/.claude/skills)".into()),
        Status::On => {
            let meta = link.symlink_metadata().map_err(|e| e.to_string())?;
            if !meta.file_type().is_symlink() {
                return Err("é uma pasta do próprio projeto; não removo".into());
            }
            std::fs::remove_file(&link).map_err(|e| e.to_string())?;
            Ok(format!("{} desligada neste projeto", skill.name))
        }
        Status::Off => {
            std::fs::create_dir_all(link.parent().unwrap()).map_err(|e| e.to_string())?;
            symlink(&skill.dir, &link)?;
            Ok(format!("{} ligada neste projeto", skill.name))
        }
    }
}

#[cfg(unix)]
fn symlink(src: &Path, dst: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(src, dst).map_err(|e| e.to_string())
}

#[cfg(not(unix))]
fn symlink(_: &Path, _: &Path) -> Result<(), String> {
    Err("ligar skill por link só funciona em Linux/macOS".into())
}

pub fn create(name: &str) -> Result<PathBuf, String> {
    let ok = !name.is_empty()
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !ok {
        return Err("nome só com minúsculas, números e hífen".into());
    }
    let dir = library_dir().ok_or("sem pasta de usuário")?.join(name);
    let file = dir.join("SKILL.md");
    if file.exists() {
        return Err("já existe uma skill com esse nome".into());
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let body = format!(
        "---\nname: {name}\ndescription: Descreva quando o agente deve usar esta skill.\n---\n\n# {name}\n\nInstruções para o agente.\n"
    );
    std::fs::write(&file, body).map_err(|e| e.to_string())?;
    Ok(file)
}
