//! leve-memoria: anotações curtas que ficam com o projeto.
//!
//! A memória do projeto é um arquivo de texto, `.leve/memoria.md`, na pasta do
//! projeto; a memória geral fica em `~/.local/share/leve/memoria.md`. Cada
//! anotação é uma linha `- AAAA-MM-DD texto`, que qualquer editor abre.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const USAGE: &str = "\
leve-memoria: anotações curtas que ficam com o projeto

  leve-memoria add [texto]     anota (sem texto, pergunta)
  leve-memoria [list]          mostra as anotações, numeradas
  leve-memoria busca <texto>   mostra só as que têm o texto
  leve-memoria rm <número>     apaga uma anotação
  leve-memoria caminho         diz onde está o arquivo

  -g, --global   usa a memória geral, que vale para todos os projetos
";

/// Pasta do projeto: a que o leve informa, ou a mais próxima com `.leve` ou `.git`.
fn project() -> PathBuf {
    if let Some(root) = std::env::var_os("LEVE_ROOT").filter(|r| !r.is_empty()) {
        return PathBuf::from(root);
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    cwd.ancestors()
        .find(|d| d.join(".leve").is_dir() || d.join(".git").exists())
        .unwrap_or(&cwd)
        .to_path_buf()
}

fn file(global: bool) -> Result<PathBuf, String> {
    if !global {
        return Ok(project().join(".leve").join("memoria.md"));
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
        .ok_or("não achei a pasta do usuário")?;
    Ok(data.join("leve").join("memoria.md"))
}

/// Data de hoje (UTC) como AAAA-MM-DD, sem depender de biblioteca.
fn today() -> String {
    let days = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn read(path: &Path) -> Result<Vec<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text.lines().map(str::to_owned).collect()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("não li {}: {e}", path.display())),
    }
}

fn write(path: &Path, lines: &[String]) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("não gravei {}: {e}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    std::fs::write(path, lines.join("\n") + "\n").map_err(fail)
}

/// Posição, no arquivo, de cada linha que é anotação.
fn notes(lines: &[String]) -> Vec<usize> {
    (0..lines.len()).filter(|&i| lines[i].starts_with("- ")).collect()
}

fn add(path: &Path, global: bool, words: &[String]) -> Result<(), String> {
    let mut text = words.join(" ");
    if text.trim().is_empty() {
        print!("Anotar: ");
        let _ = std::io::stdout().flush();
        text.clear();
        std::io::stdin().lock().read_line(&mut text).map_err(|e| e.to_string())?;
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err("nada para anotar".into());
    }
    let mut lines = read(path)?;
    if lines.is_empty() {
        let title = if global { "# Memória geral" } else { "# Memória do projeto" };
        lines.extend([title.to_owned(), String::new()]);
    }
    lines.push(format!("- {} {text}", today()));
    write(path, &lines)?;
    println!("anotado em {}", path.display());
    Ok(())
}

fn list(path: &Path, filter: Option<&str>) -> Result<(), String> {
    let lines = read(path)?;
    let found = notes(&lines);
    if found.is_empty() {
        println!("Nenhuma anotação ainda em {}.\nAnote com: leve-memoria add <texto>", path.display());
        return Ok(());
    }
    let wanted = filter.map(str::to_lowercase);
    let mut shown = 0;
    for (n, &i) in found.iter().enumerate() {
        if wanted.as_ref().is_none_or(|w| lines[i].to_lowercase().contains(w)) {
            println!("{:3}  {}", n + 1, &lines[i][2..]);
            shown += 1;
        }
    }
    if shown == 0 {
        println!("Nenhuma anotação com esse texto.");
    }
    Ok(())
}

fn remove(path: &Path, number: Option<&String>) -> Result<(), String> {
    let mut lines = read(path)?;
    let found = notes(&lines);
    let n: usize = number.and_then(|n| n.parse().ok()).ok_or("diga o número da anotação (veja com: leve-memoria list)")?;
    let &i = n.checked_sub(1).and_then(|n| found.get(n)).ok_or(format!("não há anotação com o número {n}"))?;
    let gone = lines.remove(i);
    write(path, &lines)?;
    println!("apagada: {}", &gone[2..]);
    Ok(())
}

fn run() -> Result<(), String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let before = args.len();
    args.retain(|a| a != "-g" && a != "--global");
    let global = args.len() != before;
    let path = file(global)?;
    let rest = args.get(1..).unwrap_or_default();
    match args.first().map(String::as_str) {
        None | Some("list") => list(&path, None),
        Some("add") => add(&path, global, rest),
        Some("busca") => list(&path, Some(&rest.join(" "))),
        Some("rm") => remove(&path, rest.first()),
        Some("caminho") => {
            println!("{}", path.display());
            Ok(())
        }
        _ => {
            print!("{USAGE}");
            Ok(())
        }
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("leve-memoria: {e}");
        std::process::exit(1);
    }
}
