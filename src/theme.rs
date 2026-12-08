//! Tema da janela: um arquivo no jeito do CSS que diz a cor e o canto de cada
//! componente (botão, cartão, campo, painel, abas, rodapé).
//!
//! Valem, um por cima do outro: o tema padrão (`assets/tema.css`, embutido), o da
//! pessoa (`~/.config/leve/tema.css`) e o do projeto (`.leve/tema.css`). Mudou o
//! arquivo, a janela se redesenha sozinha. O formato está em TEMAS.md.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ratatui::style::Color;

pub const DEFAULT: &str = include_str!("../assets/tema.css");

/// Como um componente aparece.
#[derive(Clone, Copy, Default)]
pub struct Look {
    pub bg: Option<Color>,
    pub fg: Option<Color>,
    /// Raio do canto, em pixels.
    pub radius: u16,
}

#[derive(Default)]
pub struct Theme {
    /// Componente → propriedade → valor, já com as variáveis trocadas.
    rules: HashMap<String, HashMap<String, String>>,
    stamp: [Option<SystemTime>; 2],
}

pub fn user_file() -> Option<PathBuf> {
    Some(crate::state::config()?.join("tema.css"))
}

pub fn project_file(root: &Path) -> PathBuf {
    root.join(".leve").join("tema.css")
}

fn stamp(root: &Path) -> [Option<SystemTime>; 2] {
    let at = |p: Option<PathBuf>| p.and_then(|p| std::fs::metadata(p).ok()?.modified().ok());
    [at(user_file()), at(Some(project_file(root)))]
}

/// Lê as regras `nome { propriedade: valor; }` de um texto. O que não entender, pula.
pub fn parse(css: &str, into: &mut HashMap<String, HashMap<String, String>>) -> usize {
    // Tira os comentários /* ... */.
    let mut text = String::new();
    let mut rest = css;
    while let Some(i) = rest.find("/*") {
        text.push_str(&rest[..i]);
        rest = rest[i..].find("*/").map_or("", |j| &rest[i + j + 2..]);
    }
    text.push_str(rest);
    let mut count = 0;
    for block in text.split('}') {
        let Some((names, body)) = block.split_once('{') else { continue };
        for name in names.split(',').map(|n| n.trim().to_lowercase()).filter(|n| !n.is_empty()) {
            let rule = into.entry(name).or_default();
            for decl in body.split(';') {
                if let Some((prop, value)) = decl.split_once(':') {
                    rule.insert(prop.trim().to_lowercase(), value.trim().to_owned());
                    count += 1;
                }
            }
        }
    }
    count
}

fn color(text: &str) -> Option<Color> {
    let hex = text.trim().strip_prefix('#')?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        6 => Some(Color::Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)),
        3 => Some(Color::Rgb((n >> 8 & 15) as u8 * 17, (n >> 4 & 15) as u8 * 17, (n & 15) as u8 * 17)),
        _ => None,
    }
}

impl Theme {
    pub fn load(root: &Path) -> Theme {
        let mut rules = HashMap::new();
        parse(DEFAULT, &mut rules);
        // Extensão só acrescenta componentes: não muda os que já existem.
        let mut extra = HashMap::new();
        for css in crate::plugins::theme_files().into_iter().filter_map(|f| std::fs::read_to_string(f).ok()) {
            parse(&css, &mut extra);
        }
        for (name, rule) in extra {
            rules.entry(name).or_insert(rule);
        }
        for file in [user_file(), Some(project_file(root))].into_iter().flatten() {
            if let Ok(css) = std::fs::read_to_string(file) {
                parse(&css, &mut rules);
            }
        }
        // Troca var(--nome) pelo valor que ficou em :root.
        let vars = rules.get(":root").cloned().unwrap_or_default();
        for rule in rules.values_mut() {
            for value in rule.values_mut() {
                let name = value.trim().strip_prefix("var(").and_then(|v| v.strip_suffix(')')).map(str::trim);
                if let Some(v) = name.and_then(|n| vars.get(n)) {
                    *value = v.clone();
                }
            }
        }
        Theme { rules, stamp: stamp(root) }
    }

    /// Algum arquivo de tema mudou desde que este foi lido.
    pub fn changed(&self, root: &Path) -> bool {
        self.stamp != stamp(root)
    }

    fn get(&self, name: &str, prop: &str) -> Option<&str> {
        self.rules.get(name)?.get(prop).map(String::as_str)
    }

    pub fn look(&self, name: &str) -> Look {
        Look {
            bg: self.get(name, "fundo").and_then(color),
            fg: self.get(name, "texto").and_then(color),
            radius: self.get(name, "raio").and_then(|r| r.trim_end_matches("px").parse().ok()).unwrap_or(0),
        }
    }

    /// Altura da linha, como múltiplo da altura natural da letra.
    #[cfg_attr(not(feature = "janela"), allow(dead_code))]
    pub fn line(&self) -> f32 {
        self.get("janela", "linha").and_then(|l| l.parse::<f32>().ok()).map_or(1.0, |l| l.clamp(1.0, 2.0))
    }
}
