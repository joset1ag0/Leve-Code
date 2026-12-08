//! Cores de linguagens por regras simples: comentário, texto, número e palavra-chave.
//! As linguagens embutidas e as do usuário (`~/.config/leve/langs/*.json`) têm o mesmo formato.

use std::collections::HashSet;
use std::path::Path;

use serde::Deserialize;

pub const NORMAL: u8 = 0;
pub const COMMENT: u8 = 1;
pub const STR: u8 = 2;
pub const NUM: u8 = 3;
pub const KW: u8 = 4;

#[derive(Deserialize)]
pub struct Raw {
    /// Extensões (sem ponto) ou nomes de arquivo inteiros.
    ext: Vec<String>,
    #[serde(default)]
    line: Vec<String>,
    /// [abre, fecha] do comentário de bloco.
    #[serde(default)]
    block: Vec<String>,
    /// Caracteres que abrem e fecham texto.
    #[serde(default)]
    strings: String,
    /// Palavras-chave separadas por espaço.
    #[serde(default)]
    keywords: String,
    #[serde(default)]
    nocase: bool,
}

#[derive(Clone)]
pub struct Lang {
    ext: Vec<String>,
    line: Vec<String>,
    block: Option<(String, String)>,
    strings: String,
    keywords: HashSet<String>,
    nocase: bool,
}

impl From<Raw> for Lang {
    fn from(r: Raw) -> Self {
        Lang {
            ext: r.ext.iter().map(|e| e.to_lowercase()).collect(),
            line: r.line,
            block: match r.block.as_slice() {
                [a, b] if !a.is_empty() && !b.is_empty() => Some((a.clone(), b.clone())),
                _ => None,
            },
            strings: r.strings,
            keywords: r.keywords.split_whitespace().map(str::to_owned).collect(),
            nocase: r.nocase,
        }
    }
}

const BUILTIN: &str = r##"[
{"ext":["rs"],"line":["//"],"block":["/*","*/"],"strings":"\"","keywords":"as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while"},
{"ext":["py","pyi"],"line":["#"],"strings":"\"'","keywords":"and as assert async await break class continue def del elif else except False finally for from global if import in is lambda None nonlocal not or pass raise return True try while with yield"},
{"ext":["js","jsx","ts","tsx","mjs","cjs"],"line":["//"],"block":["/*","*/"],"strings":"\"'`","keywords":"abstract any as async await boolean break case catch class const continue debugger default delete do else enum export extends false finally for from function get if implements import in instanceof interface let new null number of private protected public readonly return set static string super switch this throw true try type typeof undefined var void while yield"},
{"ext":["go"],"line":["//"],"block":["/*","*/"],"strings":"\"`'","keywords":"break case chan const continue default defer else fallthrough false for func go goto if import interface map nil package range return select struct switch true type var"},
{"ext":["c","h","cpp","hpp","cc","cxx"],"line":["//"],"block":["/*","*/"],"strings":"\"'","keywords":"auto bool break case catch char class const constexpr continue default delete do double else enum explicit extern false float for friend goto if inline int long namespace new nullptr operator private protected public return short signed sizeof static struct switch template this throw true try typedef union unsigned using virtual void volatile while"},
{"ext":["java","kt","kts","cs","swift","dart"],"line":["//"],"block":["/*","*/"],"strings":"\"'","keywords":"abstract as boolean break case catch class const continue default do double else enum extends false final finally float for fun func if implements import in int interface internal is let long new null object override package private protected public return static super switch this throw throws true try val var void when while"},
{"ext":["sh","bash","zsh","fish","dockerfile","makefile","mk","env","conf","ini"],"line":["#"],"strings":"\"'","keywords":"case do done echo elif else esac exit export fi for function if in local read return set shift source then unset until while FROM RUN COPY ADD CMD ENTRYPOINT ENV ARG WORKDIR EXPOSE USER VOLUME"},
{"ext":["rb","pl","r","ex","exs"],"line":["#"],"strings":"\"'","keywords":"alias and begin break case class def defmodule defp do else elsif end ensure false fn for if in module next nil not or redo require rescue return self super then true unless until when while yield"},
{"ext":["php"],"line":["//","#"],"block":["/*","*/"],"strings":"\"'","keywords":"abstract array as break case catch class const continue default do echo else elseif extends false final finally fn for foreach function if implements interface namespace new null private protected public return static switch throw trait true try use var while"},
{"ext":["lua"],"line":["--"],"strings":"\"'","keywords":"and break do else elseif end false for function goto if in local nil not or repeat return then true until while"},
{"ext":["json","jsonc","json5"],"line":["//"],"strings":"\"","keywords":"true false null"},
{"ext":["yaml","yml"],"line":["#"],"strings":"\"'","keywords":"true false null yes no on off"},
{"ext":["toml","lock"],"line":["#"],"strings":"\"'","keywords":"true false"},
{"ext":["html","htm","xml","svg","vue"],"block":["<!--","-->"],"strings":"\"'"},
{"ext":["css","scss","less"],"line":[],"block":["/*","*/"],"strings":"\"'","keywords":"important inherit initial none auto"},
{"ext":["sql"],"line":["--"],"block":["/*","*/"],"strings":"'","nocase":true,"keywords":"add all alter and as asc begin between by case check column commit constraint create cross default delete desc distinct drop else end exists false foreign from full group having if in index inner insert into is join key left like limit not null offset on or order outer primary references returning right rollback select set table then true union unique update values view when where with"}
]"##;

/// Linguagens do usuário primeiro, para que possam trocar uma embutida.
pub fn load() -> Vec<Lang> {
    let mut out: Vec<Lang> = Vec::new();
    if let Some(Ok(rd)) = crate::state::config().map(|c| std::fs::read_dir(c.join("langs"))) {
        for e in rd.flatten() {
            let raw = std::fs::read(e.path()).ok().and_then(|b| serde_json::from_slice::<Raw>(&b).ok());
            out.extend(raw.map(Lang::from));
        }
    }
    out.extend(crate::plugins::langs().into_iter().map(Lang::from));
    let builtin: Vec<Raw> = serde_json::from_str(BUILTIN).expect("linguagens embutidas");
    out.extend(builtin.into_iter().map(Lang::from));
    out
}

pub fn for_path(langs: &[Lang], path: &Path) -> Option<Lang> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    langs.iter().find(|l| l.ext.iter().any(|e| *e == ext || *e == name)).cloned()
}

fn ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Pinta uma linha; recebe e devolve se está dentro de comentário de bloco.
pub fn line(l: &Lang, s: &[char], mut in_block: bool, out: &mut Vec<u8>) -> bool {
    out.clear();
    out.resize(s.len(), NORMAL);
    let n = s.len();
    let starts = |i: usize, pat: &str| pat.chars().enumerate().all(|(k, c)| s.get(i + k) == Some(&c));
    let mut i = 0;
    while i < n {
        if let Some((open, close)) = &l.block {
            if in_block {
                let mut j = i;
                while j < n && !starts(j, close) {
                    j += 1;
                }
                let end = if j < n {
                    in_block = false;
                    j + close.chars().count()
                } else {
                    n
                };
                out[i..end].fill(COMMENT);
                i = end;
                continue;
            }
            if starts(i, open) {
                in_block = true;
                let end = i + open.chars().count();
                out[i..end].fill(COMMENT);
                i = end;
                continue;
            }
        }
        if l.line.iter().any(|p| starts(i, p)) {
            out[i..].fill(COMMENT);
            break;
        }
        let c = s[i];
        if l.strings.contains(c) {
            let mut j = i + 1;
            while j < n && s[j] != c {
                j += if s[j] == '\\' { 2 } else { 1 };
            }
            let end = (j + 1).min(n);
            out[i..end].fill(STR);
            i = end;
        } else if c.is_ascii_digit() && (i == 0 || !ident(s[i - 1])) {
            let mut j = i;
            while j < n && (ident(s[j]) || s[j] == '.') {
                j += 1;
            }
            out[i..j].fill(NUM);
            i = j;
        } else if ident(c) {
            let mut j = i;
            while j < n && ident(s[j]) {
                j += 1;
            }
            let mut word: String = s[i..j].iter().collect();
            if l.nocase {
                word = word.to_lowercase();
            }
            if l.keywords.contains(&word) {
                out[i..j].fill(KW);
            }
            i = j;
        } else {
            i += 1;
        }
    }
    in_block
}
