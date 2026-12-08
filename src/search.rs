//! Busca nos arquivos do projeto, para o Claude das abas achar onde algo está sem
//! varrer a pasta inteira. É a mesma ordenação da busca das conversas (BM25): acha
//! por palavras, sem ligar para acento ou maiúscula, valendo começo de palavra e
//! os pedaços de um nome composto (`store_install`, `storeInstall`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::SystemTime;

use crate::sessions::{rank, tokens};

/// Arquivo maior que isso não entra no índice.
const FILE_MAX: u64 = 512 * 1024;
const FILES_MAX: usize = 5000;
const SKIP: [&str; 9] = [".git", "target", "node_modules", "dist", "build", ".venv", "__pycache__", "vendor", ".leve"];

struct Doc {
    at: SystemTime,
    terms: HashMap<String, u32>,
    words: u32,
}

/// Índice dos arquivos já lidos; um arquivo só é lido de novo se mudou.
static INDEX: Mutex<Option<HashMap<PathBuf, Doc>>> = Mutex::new(None);

/// Separa `storeInstall` em "store Install" antes de tirar as palavras.
fn words(text: &str) -> Vec<String> {
    let mut spaced = String::with_capacity(text.len() + 16);
    let mut lower = false;
    for c in text.chars() {
        if c.is_uppercase() && lower {
            spaced.push(' ');
        }
        lower = c.is_lowercase();
        spaced.push(c);
    }
    tokens(&spaced).collect()
}

/// Arquivos do projeto: os que o git conhece ou não ignora; sem git, a pasta toda
/// menos o que costuma ser gerado.
fn files(root: &Path) -> Vec<PathBuf> {
    let git = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-co", "--exclude-standard"])
        .stderr(Stdio::null())
        .output();
    if let Some(out) = git.ok().filter(|o| o.status.success()) {
        return String::from_utf8_lossy(&out.stdout).lines().take(FILES_MAX).map(|l| root.join(l)).collect();
    }
    let mut out = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            if path.is_dir() {
                if !SKIP.contains(&name.as_str()) {
                    dirs.push(path);
                }
            } else if out.len() < FILES_MAX {
                out.push(path);
            }
        }
    }
    out
}

/// Procura `query` nos arquivos de `root` (ou só dentro de `within`) e devolve os
/// melhores arquivos, cada um com as linhas que mais batem.
pub fn find(root: &Path, query: &str, within: &str, limit: usize) -> Result<String, String> {
    let asked = words(query);
    if asked.is_empty() {
        return Err("diga o que procurar".into());
    }
    let base = root.join(within.trim_start_matches('/'));
    if !base.starts_with(root) || within.split('/').any(|p| p == "..") {
        return Err("a pasta tem de ficar dentro do projeto".into());
    }
    let paths: Vec<PathBuf> = files(root).into_iter().filter(|p| p.starts_with(&base)).collect();
    let mut guard = INDEX.lock().map_err(|_| "índice indisponível")?;
    let index = guard.get_or_insert_with(HashMap::new);
    // O que saiu da pasta (apagado, ou passou a ser ignorado) sai do índice.
    let known: std::collections::HashSet<&PathBuf> = paths.iter().collect();
    index.retain(|p, _| !p.starts_with(&base) || known.contains(p));
    for path in &paths {
        let Ok(meta) = std::fs::metadata(path) else { continue };
        let at = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        if meta.len() > FILE_MAX || index.get(path).is_some_and(|d| d.at == at) {
            continue;
        }
        // Arquivo que não é texto (imagem, executável) fica de fora.
        let Ok(text) = std::fs::read_to_string(path) else {
            index.remove(path);
            continue;
        };
        let mut terms: HashMap<String, u32> = HashMap::new();
        let mut count = 0;
        for w in words(&text) {
            *terms.entry(w).or_default() += 1;
            count += 1;
        }
        // Palavra no nome do arquivo vale mais que no meio do texto.
        let name = path.strip_prefix(root).unwrap_or(path).to_string_lossy().into_owned();
        for w in words(&name) {
            *terms.entry(w).or_default() += 5;
        }
        index.insert(path.clone(), Doc { at, terms, words: count.max(1) });
    }
    let found: Vec<(&PathBuf, &Doc)> = paths.iter().filter_map(|p| Some((p, index.get(p)?))).collect();
    let docs: Vec<(&HashMap<String, u32>, u32)> = found.iter().map(|(_, d)| (&d.terms, d.words)).collect();
    let text = asked.join(" ");
    let mut order = rank(&docs, &text, true);
    if order.is_empty() {
        order = rank(&docs, &text, false);
    }
    if order.is_empty() {
        return Ok("nada encontrado; tente outras palavras, ou menos palavras".into());
    }
    let mut out = String::new();
    for i in order.into_iter().take(limit.clamp(1, 20)) {
        let path = found[i].0;
        out.push_str(&format!("{}\n", path.strip_prefix(root).unwrap_or(path).display()));
        // As linhas com mais palavras da busca, na ordem do arquivo.
        let content = std::fs::read_to_string(path).unwrap_or_default();
        let mut lines: Vec<(usize, usize, &str)> = content
            .lines()
            .enumerate()
            .filter_map(|(n, line)| {
                let have = words(line);
                let hits = asked.iter().filter(|a| have.iter().any(|w| w.starts_with(a.as_str()))).count();
                (hits > 0).then_some((hits, n + 1, line))
            })
            .collect();
        lines.sort_by_key(|(hits, n, _)| (std::cmp::Reverse(*hits), *n));
        lines.truncate(5);
        lines.sort_by_key(|(_, n, _)| *n);
        for (_, n, line) in lines {
            let shown: String = line.trim().chars().take(160).collect();
            out.push_str(&format!("  {n}: {shown}\n"));
        }
    }
    Ok(out.trim_end().to_owned())
}
