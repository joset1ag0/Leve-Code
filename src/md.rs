//! Markdown formatado para leitura: títulos, listas, citações, blocos de código e ênfase.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

pub fn render(lines: &[String]) -> Vec<Line<'static>> {
    let code = Style::default().fg(Color::Cyan);
    let mut out = Vec::new();
    let mut fenced = false;
    for raw in lines {
        let t = raw.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fenced = !fenced;
            out.push(Line::styled("─".repeat(24), Style::default().add_modifier(Modifier::DIM)));
            continue;
        }
        if fenced {
            out.push(Line::styled(format!("  {raw}"), code));
            continue;
        }
        let level = t.chars().take_while(|&c| c == '#').count();
        if (1..=6).contains(&level) && t[level..].starts_with(' ') {
            let mut st = Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD);
            if level == 1 {
                st = st.add_modifier(Modifier::UNDERLINED);
            }
            out.push(Line::styled(t[level..].trim().to_owned(), st));
        } else if t.len() >= 3 && t.chars().all(|c| matches!(c, '-' | '*' | '_' | ' ')) {
            out.push(Line::styled("─".repeat(48), Style::default().add_modifier(Modifier::DIM)));
        } else if let Some(rest) = t.strip_prefix("> ") {
            let st = Style::default().add_modifier(Modifier::ITALIC | Modifier::DIM);
            let mut spans = vec![Span::styled("│ ", st)];
            spans.extend(inline(rest, st));
            out.push(Line::from(spans));
        } else if let Some(rest) = ["- ", "* ", "+ "].iter().find_map(|p| t.strip_prefix(p)) {
            let indent = " ".repeat(raw.len() - t.len());
            let (mark, rest) = match rest {
                r if r.starts_with("[ ] ") => ("☐ ", &r[4..]),
                r if r.starts_with("[x] ") || r.starts_with("[X] ") => ("☑ ", &r[4..]),
                r => ("• ", r),
            };
            let mut spans = vec![Span::raw(format!("{indent}{mark}"))];
            spans.extend(inline(rest, Style::default()));
            out.push(Line::from(spans));
        } else {
            out.push(Line::from(inline(raw, Style::default())));
        }
    }
    out
}

/// Ênfase dentro da linha: `código`, **negrito**, *itálico* e [texto](link).
fn inline(text: &str, base: Style) -> Vec<Span<'static>> {
    let s: Vec<char> = text.chars().collect();
    let mut out: Vec<Span<'static>> = Vec::new();
    let mut plain = String::new();
    let (mut bold, mut italic) = (false, false);
    let style = |bold: bool, italic: bool| {
        let mut st = base;
        if bold {
            st = st.add_modifier(Modifier::BOLD);
        }
        if italic {
            st = st.add_modifier(Modifier::ITALIC);
        }
        st
    };
    let find = |from: usize, c: char| (from..s.len()).find(|&j| s[j] == c);
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        let special: Option<(Span<'static>, usize)> = if c == '`' {
            find(i + 1, '`').map(|j| {
                let code: String = s[i + 1..j].iter().collect();
                (Span::styled(code, base.fg(Color::Cyan)), j + 1)
            })
        } else if c == '[' {
            find(i + 1, ']').filter(|&j| s.get(j + 1) == Some(&'(')).and_then(|j| {
                find(j + 2, ')').map(|k| {
                    let label: String = s[i + 1..j].iter().collect();
                    let st = style(bold, italic).fg(Color::Blue).add_modifier(Modifier::UNDERLINED);
                    (Span::styled(label, st), k + 1)
                })
            })
        } else {
            None
        };
        if let Some((span, next)) = special {
            if !plain.is_empty() {
                out.push(Span::styled(std::mem::take(&mut plain), style(bold, italic)));
            }
            out.push(span);
            i = next;
            continue;
        }
        let double = (c == '*' || c == '_') && s.get(i + 1) == Some(&c);
        let single = c == '*' && (italic || s.get(i + 1).is_some_and(|n| !n.is_whitespace()));
        if double || single {
            if !plain.is_empty() {
                out.push(Span::styled(std::mem::take(&mut plain), style(bold, italic)));
            }
            if double {
                bold = !bold;
                i += 2;
            } else {
                italic = !italic;
                i += 1;
            }
            continue;
        }
        plain.push(c);
        i += 1;
    }
    if !plain.is_empty() {
        out.push(Span::styled(plain, style(bold, italic)));
    }
    out
}
