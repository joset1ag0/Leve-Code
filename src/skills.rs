//! Biblioteca de skills: pastas com SKILL.md que o Claude Code carrega quando
//! ligadas em `<projeto>/.claude/skills/`. Na biblioteca do leve uma skill pode
//! ficar dentro de uma pasta de categoria: `skills/<categoria>/<skill>/SKILL.md`.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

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
    /// Pasta de categoria na biblioteca do leve; vazia se a skill não tem.
    pub category: String,
}

/// Onde as skills novas são criadas.
pub fn library_dir() -> Option<PathBuf> {
    Some(crate::state::config()?.join("skills"))
}

fn children(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    v
}

/// Pastas candidatas a skill, cada uma com a categoria: as da biblioteca (soltas ou
/// dentro de uma pasta de categoria), as de ~/.agents/skills e as dos plugins.
fn candidates() -> Vec<(PathBuf, String)> {
    let mut v = Vec::new();
    for dir in library_dir().iter().flat_map(|lib| children(lib)) {
        if dir.join("SKILL.md").is_file() {
            v.push((dir, String::new()));
            continue;
        }
        // Pasta da biblioteca sem SKILL.md é categoria: as skills são as filhas.
        let category = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
        v.extend(children(&dir).into_iter().map(|d| (d, category.clone())));
    }
    if let Some(h) = home() {
        v.extend(children(&h.join(".agents").join("skills")).into_iter().map(|d| (d, String::new())));
    }
    v.extend(crate::plugins::skill_dirs().into_iter().map(|d| (d, String::new())));
    v
}

fn description(skill_md: &Path) -> String {
    let (meta, _) = crate::auto::frontmatter(&std::fs::read_to_string(skill_md).unwrap_or_default());
    // A descrição entre aspas traz as aspas de dentro com barra.
    meta.into_iter().find(|(k, _)| k == "description").map(|(_, v)| v.replace("\\\"", "\"")).unwrap_or_default()
}

pub fn list(root: &Path) -> Vec<Skill> {
    let global = home().map(|h| h.join(".claude").join("skills"));
    let project = root.join(".claude").join("skills");
    let mut out: Vec<Skill> = Vec::new();
    for (dir, category) in candidates() {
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
        out.push(Skill { desc: description(&dir.join("SKILL.md")), name, dir, status, category });
    }
    out.sort_by(|a, b| {
        (a.status == Status::Global)
            .cmp(&(b.status == Status::Global))
            .then(a.category.cmp(&b.category))
            .then(a.name.cmp(&b.name))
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

/// Liga ou desliga no projeto, sem reclamar se já está como pedido.
pub fn set(root: &Path, skill: &Skill, on: bool) -> Result<String, String> {
    match (skill.status, on) {
        (Status::Global, true) => Ok(format!("{} já vale em todo projeto", skill.name)),
        (Status::On, true) => Ok(format!("{} já estava ligada neste projeto", skill.name)),
        (Status::Off, false) => Ok(format!("{} já estava desligada neste projeto", skill.name)),
        _ => toggle(root, skill),
    }
}

fn valid(what: &str, name: &str) -> Result<(), String> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if ok {
        Ok(())
    } else {
        Err(format!("{what} só com minúsculas, números e hífen"))
    }
}

/// Skill nova na biblioteca, com o texto de modelo, para a pessoa editar.
pub fn create(name: &str, category: &str) -> Result<PathBuf, String> {
    let body = format!("# {name}\n\nInstruções para o agente.");
    write(name, category, "Descreva quando o agente deve usar esta skill.", &body, false)
}

/// Grava o SKILL.md de uma skill da biblioteca do leve, no formato comum (nome e
/// descrição no cabeçalho). Só troca uma skill que já existe se `replace`.
pub fn write(name: &str, category: &str, desc: &str, body: &str, replace: bool) -> Result<PathBuf, String> {
    valid("nome", name)?;
    if !category.is_empty() {
        valid("categoria", category)?;
    }
    let desc = desc.split_whitespace().collect::<Vec<_>>().join(" ");
    if desc.is_empty() || desc.len() > 1024 {
        return Err("a descrição é obrigatória e tem até 1024 letras".into());
    }
    if body.trim().is_empty() {
        return Err("as instruções não podem ficar vazias".into());
    }
    let lib = library_dir().ok_or("sem pasta de usuário")?;
    // O nome é único na biblioteca, em qualquer categoria: é ele que vira o link no projeto.
    let existing = candidates().into_iter().find(|(d, _)| {
        d.starts_with(&lib) && d.file_name().is_some_and(|n| n == name) && d.join("SKILL.md").is_file()
    });
    let dir = match existing {
        Some(_) if !replace => return Err("já existe uma skill com esse nome".into()),
        Some((_, old)) if !category.is_empty() && old != category => {
            let place = if old.is_empty() { "fora de categoria".to_owned() } else { format!("na categoria {old}") };
            return Err(format!("a skill {name} já existe {place}; mudar de categoria é mover a pasta dela"));
        }
        Some((dir, _)) => dir,
        None if category.is_empty() && lib.join(name).is_dir() => {
            return Err("já existe uma categoria com esse nome".into());
        }
        None if lib.join(category).join("SKILL.md").is_file() => {
            return Err("já existe uma skill com o nome dessa categoria".into());
        }
        None => lib.join(category).join(name),
    };
    let file = dir.join("SKILL.md");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let text = format!("---\nname: {name}\ndescription: {}\n---\n\n{}\n", Value::String(desc), body.trim());
    std::fs::write(&file, text).map_err(|e| e.to_string())?;
    Ok(file)
}

/// As ferramentas de skill do MCP: o que o painel de skills faz, sem a tela.
/// Devolve None se a ferramenta não é de skill.
pub fn tool(root: &Path, tool: &str, a: &Value) -> Option<Result<String, String>> {
    let s = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").trim().to_owned();
    let state = |st: Status| match st {
        Status::On => "ligada",
        Status::Off => "desligada",
        Status::Global => "todo projeto",
    };
    Some(match tool {
        "skills_listar" => {
            let category = s("categoria");
            let items: Vec<Value> = list(root)
                .iter()
                .filter(|k| category.is_empty() || k.category == category)
                .map(|k| json!({ "nome": k.name, "categoria": k.category, "estado": state(k.status), "descricao": k.desc }))
                .collect();
            Ok(Value::Array(items).to_string())
        }
        "skill_ler" => {
            let name = s("nome");
            match list(root).into_iter().find(|k| k.name == name) {
                None => Err(format!("não há a skill {name}; veja os nomes em skills_listar")),
                Some(k) => std::fs::read_to_string(k.dir.join("SKILL.md")).map_err(|e| e.to_string()),
            }
        }
        "skill_gravar" => {
            let replace = a.get("substituir").and_then(Value::as_bool).unwrap_or(false);
            write(&s("nome"), &s("categoria"), &s("descricao"), &s("instrucoes"), replace)
                .map(|file| format!("skill gravada em {}; para o agente usar neste projeto, ligue com skill_ligar", file.display()))
        }
        "skill_ligar" => {
            let (name, category) = (s("nome"), s("categoria"));
            let on = a.get("ligar").and_then(Value::as_bool).unwrap_or(true);
            let chosen: Vec<Skill> = list(root)
                .into_iter()
                .filter(|k| if name.is_empty() { !category.is_empty() && k.category == category } else { k.name == name })
                .collect();
            if chosen.is_empty() {
                return Some(Err("diga o nome de uma skill ou uma categoria que exista; veja em skills_listar".into()));
            }
            let lines: Vec<String> = chosen.iter().map(|k| set(root, k, on).unwrap_or_else(|e| format!("{}: {e}", k.name))).collect();
            Ok(lines.join("\n"))
        }
        _ => return None,
    })
}
