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
    /// A saída do comando descreve uma tela, em vez de ir para um terminal.
    #[serde(default)]
    pub screen: bool,
    /// O comando ganha um botão na barra de abas, quando a aba ativa é um terminal.
    #[serde(default)]
    pub chat: bool,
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
#[derive(Clone)]
pub struct ExtCommand {
    pub ext: String,
    pub dir: PathBuf,
    pub title: String,
    pub run: String,
    pub screen: bool,
    pub chat: bool,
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

/// Arquivos `tema.css` das extensões: os componentes próprios de cada uma.
pub fn theme_files() -> Vec<PathBuf> {
    all().into_iter().filter(|(_, k)| matches!(k, Kind::Ext(_))).map(|(d, _)| d.join("tema.css")).collect()
}

pub fn commands() -> Vec<ExtCommand> {
    let mut out = Vec::new();
    for (dir, kind) in all() {
        if let Kind::Ext(m) = kind {
            for c in m.commands {
                out.push(ExtCommand { ext: m.name.clone(), dir: dir.clone(), title: c.title, run: c.run, screen: c.screen, chat: c.chat });
            }
        }
    }
    out
}

/// Comandos que têm botão na barra de abas.
pub fn chat_commands() -> Vec<ExtCommand> {
    commands().into_iter().filter(|c| c.chat).collect()
}

/// Pasta que vai na frente do PATH dos terminais, com um `claude` que chama `leve claude`:
/// é assim que o `claude` digitado sobe com os mesmos plugins da aba do Claude.
#[cfg(unix)]
pub fn shim_dir() -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let dir = crate::state::state_dir()?.join("bin");
    let exe = crate::mcp::exe()?;
    let body = format!("#!/bin/sh\nexec '{}' claude \"$@\"\n", exe.to_string_lossy().replace('\'', "'\\''"));
    let file = dir.join("claude");
    if std::fs::read_to_string(&file).ok().as_deref() != Some(&body) {
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(&file, body).ok()?;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).ok()?;
    }
    Some(dir)
}

/// `leve claude ...`: troca-se pelo Claude Code de verdade, com os plugins do leve.
/// Chamada sem conversa (`-p`) e a que já escolheu os plugins passam como vieram.
#[cfg(unix)]
pub fn claude(args: Vec<std::ffi::OsString>) -> ! {
    use std::os::unix::process::CommandExt;
    let shim = crate::state::state_dir().map(|d| d.join("bin"));
    let path: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .filter(|p| Some(p) != shim.as_ref())
        .collect();
    let Some(real) = path.iter().map(|p| p.join("claude")).find(|p| p.is_file()) else {
        eprintln!("leve: não achei o claude no PATH");
        std::process::exit(127);
    };
    let mut cmd = std::process::Command::new(real);
    let own = ["-p", "--print", "--plugin-dir", "--bare"];
    if !args.iter().any(|a| own.iter().any(|o| a == o)) {
        for d in claude_dirs() {
            cmd.arg("--plugin-dir").arg(d);
        }
    }
    let err = cmd.args(args).exec();
    eprintln!("leve: não consegui abrir o claude: {err}");
    std::process::exit(126);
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

/// Endereço git de um repositório do GitHub, a partir do que a pessoa colou:
/// o endereço da página, `github.com/dono/repo` ou só `dono/repo`.
pub fn github_url(text: &str) -> Result<String, String> {
    let t = text.trim().trim_end_matches('/');
    if t.starts_with("git@") || t.ends_with(".git") {
        return Ok(t.to_owned());
    }
    let path = t
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("www.")
        .trim_start_matches("github.com/");
    let mut parts = path.split('/');
    let ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    match (parts.next(), parts.next()) {
        // O resto do caminho (/tree/main, /issues...) é da página, não do repositório.
        (Some(owner), Some(repo)) if ok(owner) && ok(repo) => {
            Ok(format!("https://github.com/{owner}/{repo}.git"))
        }
        _ => Err("cole o endereço do repositório no GitHub, ou dono/repositório".into()),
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

/// Repositório da loja: as extensões ficam cada uma numa pasta dentro de `loja/`.
const STORE_URL: &str = "https://github.com/joset1ag0/Leve-Code.git";
/// Marca deixada na extensão instalada pela loja, para a loja poder atualizá-la.
const STORE_MARK: &str = ".loja";

/// Extensão oferecida na loja.
pub struct StoreItem {
    pub name: String,
    pub desc: String,
    pub dir: PathBuf,
    pub installed: bool,
    /// Motivo de a extensão não poder ser instalada.
    pub refused: Option<String>,
}

/// Cópia local do catálogo da loja.
fn store_dir() -> Option<PathBuf> {
    Some(crate::state::config()?.join("loja"))
}

pub fn store_fetched() -> bool {
    store_dir().is_some_and(|d| d.join(".git").exists())
}

/// Comando que baixa ou atualiza o catálogo, com as variáveis que ele usa.
pub fn store_fetch() -> Result<(Vec<String>, Vec<(String, String)>, PathBuf), String> {
    let dir = store_dir().ok_or("sem pasta de usuário")?;
    let base = dir.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    let url = std::env::var("LEVE_LOJA").unwrap_or_else(|_| STORE_URL.into());
    let script = r#"if [ -d "$LEVE_LOJA_DIR/.git" ]; then
    git -C "$LEVE_LOJA_DIR" pull --ff-only
else
    git clone --depth 1 --filter=blob:none --sparse -- "$LEVE_LOJA_URL" "$LEVE_LOJA_DIR" &&
        git -C "$LEVE_LOJA_DIR" sparse-checkout set loja
fi && echo && echo "catálogo da loja em dia: Ctrl-A j abre a loja""#;
    let env = vec![
        ("LEVE_LOJA_URL".to_owned(), url),
        ("LEVE_LOJA_DIR".to_owned(), dir.to_string_lossy().into_owned()),
    ];
    Ok((["sh", "-c", script].map(String::from).to_vec(), env, base))
}

pub fn store() -> Vec<StoreItem> {
    let Some(Ok(rd)) = store_dir().map(|d| std::fs::read_dir(d.join("loja"))) else { return Vec::new() };
    let installed = dir();
    let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    dirs.into_iter()
        .map(|dir| {
            let name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let (desc, refused) = match inspect(&dir) {
                Kind::Ext(m) => (m.description, None),
                Kind::Refused(why) => (String::new(), Some(why)),
                Kind::Plugin => (String::new(), Some("sem leve.json".into())),
            };
            let installed = installed.as_ref().is_some_and(|d| d.join(&name).exists());
            StoreItem { name, desc, dir, installed, refused }
        })
        .collect()
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if e.file_type()?.is_dir() {
            if e.file_name() != ".git" && e.file_name() != "target" {
                copy_dir(&src, &dst)?;
            }
        } else {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

/// Instala a extensão da loja, ou troca pela versão do catálogo se já veio da loja.
pub fn store_install(item: &StoreItem) -> Result<String, String> {
    if let Some(why) = &item.refused {
        return Err(format!("{} não pode ser instalada: {why}", item.name));
    }
    let dst = dir().ok_or("sem pasta de usuário")?.join(&item.name);
    let update = dst.exists();
    if update {
        if !dst.join(STORE_MARK).is_file() {
            return Err(format!("já existe um plugin {} que não veio da loja", item.name));
        }
        std::fs::remove_dir_all(&dst).map_err(|e| e.to_string())?;
    }
    copy_dir(&item.dir, &dst)
        .and_then(|()| std::fs::write(dst.join(STORE_MARK), ""))
        .map_err(|e| e.to_string())?;
    Ok(format!("{} {}", item.name, if update { "atualizada" } else { "instalada" }))
}
