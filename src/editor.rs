use std::path::PathBuf;

use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Paragraph, Widget, Wrap};
use unicode_width::UnicodeWidthChar;

use crate::syntax::{self, Lang};

const MAX_BYTES: u64 = 5 * 1024 * 1024;
const TAB: usize = 4;

pub struct Doc {
    pub path: PathBuf,
    pub lines: Vec<String>,
    pub cx: usize,
    pub cy: usize,
    pub top: usize,
    pub left: usize,
    pub dirty: bool,
    pub readonly: bool,
    /// Markdown formatado para leitura, em vez do texto cru.
    pub preview: bool,
    ptop: usize,
    trailing_nl: bool,
    lang: Option<Lang>,
    /// Estado "dentro de comentário de bloco" no começo de cada linha já calculada.
    block: Vec<bool>,
}

fn cw(c: char) -> usize {
    if c == '\t' {
        TAB
    } else {
        c.width().unwrap_or(0)
    }
}

impl Doc {
    pub fn open(path: PathBuf, langs: &[Lang]) -> Result<Doc, String> {
        let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
        if meta.len() > MAX_BYTES {
            return Err("arquivo maior que 5 MB".into());
        }
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        if bytes.contains(&0) {
            return Err("arquivo binário".into());
        }
        let (text, readonly) = match String::from_utf8(bytes) {
            Ok(s) => (s, false),
            Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), true),
        };
        let trailing_nl = text.ends_with('\n');
        let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
        if trailing_nl {
            lines.pop();
        }
        if lines.is_empty() {
            lines.push(String::new());
        }
        let lang = syntax::for_path(langs, &path);
        Ok(Doc {
            path,
            lines,
            cx: 0,
            cy: 0,
            top: 0,
            left: 0,
            dirty: false,
            readonly,
            preview: false,
            ptop: 0,
            trailing_nl,
            lang,
            block: vec![false],
        })
    }

    pub fn is_markdown(&self) -> bool {
        self.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md"))
    }

    pub fn save(&mut self) -> Result<(), String> {
        if self.readonly {
            return Err("somente leitura (não é UTF-8)".into());
        }
        let mut text = self.lines.join("\n");
        if self.trailing_nl {
            text.push('\n');
        }
        std::fs::write(&self.path, text).map_err(|e| e.to_string())?;
        self.dirty = false;
        Ok(())
    }

    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    fn len(&self) -> usize {
        self.lines[self.cy].chars().count()
    }

    fn byte(&self, cx: usize) -> usize {
        let l = &self.lines[self.cy];
        l.char_indices().nth(cx).map_or(l.len(), |(i, _)| i)
    }

    /// As cores calculadas depois desta linha deixam de valer.
    fn touch(&mut self) {
        self.block.truncate(self.cy.saturating_sub(1).max(1));
    }

    pub fn insert_str(&mut self, s: &str) {
        if self.readonly || self.preview {
            return;
        }
        self.touch();
        for c in s.chars() {
            match c {
                '\r' => {}
                '\n' => {
                    let at = self.byte(self.cx);
                    let rest = self.lines[self.cy].split_off(at);
                    self.cy += 1;
                    self.lines.insert(self.cy, rest);
                    self.cx = 0;
                }
                _ => {
                    let at = self.byte(self.cx);
                    self.lines[self.cy].insert(at, c);
                    self.cx += 1;
                }
            }
        }
        self.dirty = true;
    }

    fn backspace(&mut self) {
        if self.cx > 0 {
            let at = self.byte(self.cx - 1);
            self.lines[self.cy].remove(at);
            self.cx -= 1;
        } else if self.cy > 0 {
            let cur = self.lines.remove(self.cy);
            self.cy -= 1;
            self.cx = self.len();
            self.lines[self.cy].push_str(&cur);
        } else {
            return;
        }
        self.dirty = true;
    }

    fn delete(&mut self) {
        if self.cx < self.len() {
            let at = self.byte(self.cx);
            self.lines[self.cy].remove(at);
        } else if self.cy + 1 < self.lines.len() {
            let next = self.lines.remove(self.cy + 1);
            self.lines[self.cy].push_str(&next);
        } else {
            return;
        }
        self.dirty = true;
    }

    pub fn key(&mut self, k: &KeyEvent, page: usize) {
        if self.preview {
            let max = self.lines.len().saturating_sub(1);
            self.ptop = match k.code {
                KeyCode::Up | KeyCode::Char('k') => self.ptop.saturating_sub(1),
                KeyCode::Down | KeyCode::Char('j') => (self.ptop + 1).min(max),
                KeyCode::PageUp => self.ptop.saturating_sub(page),
                KeyCode::PageDown | KeyCode::Char(' ') => (self.ptop + page).min(max),
                KeyCode::Home => 0,
                KeyCode::End => max,
                _ => self.ptop,
            };
            return;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let last = self.lines.len() - 1;
        match k.code {
            KeyCode::Up => self.cy = self.cy.saturating_sub(1),
            KeyCode::Down => self.cy = (self.cy + 1).min(last),
            KeyCode::PageUp => self.cy = self.cy.saturating_sub(page),
            KeyCode::PageDown => self.cy = (self.cy + page).min(last),
            KeyCode::Left => {
                if self.cx > 0 {
                    self.cx -= 1;
                } else if self.cy > 0 {
                    self.cy -= 1;
                    self.cx = usize::MAX;
                }
            }
            KeyCode::Right => {
                if self.cx < self.len() {
                    self.cx += 1;
                } else if self.cy < last {
                    self.cy += 1;
                    self.cx = 0;
                }
            }
            KeyCode::Home if ctrl => (self.cx, self.cy) = (0, 0),
            KeyCode::End if ctrl => (self.cx, self.cy) = (usize::MAX, last),
            KeyCode::Home => self.cx = 0,
            KeyCode::End => self.cx = usize::MAX,
            _ if self.readonly => {}
            KeyCode::Enter => self.insert_str("\n"),
            KeyCode::Tab => self.insert_str("\t"),
            KeyCode::Backspace => {
                self.touch();
                self.backspace();
            }
            KeyCode::Delete => {
                self.touch();
                self.delete();
            }
            KeyCode::Char(c) if !ctrl && !k.modifiers.contains(KeyModifiers::ALT) => {
                self.insert_str(c.encode_utf8(&mut [0; 4]));
            }
            _ => {}
        }
        self.cx = self.cx.min(self.len());
    }

    /// Roda do mouse: positivo sobe. O cursor acompanha para ficar à vista.
    pub fn wheel(&mut self, delta: isize, page: usize) {
        let last = self.lines.len() as isize - 1;
        if self.preview {
            self.ptop = (self.ptop as isize - delta).clamp(0, last) as usize;
            return;
        }
        self.top = (self.top as isize - delta).clamp(0, last) as usize;
        self.cy = self.cy.clamp(self.top, (self.top + page.max(1) - 1).min(last as usize));
        self.cx = self.cx.min(self.len());
    }

    /// Largura da margem com os números das linhas.
    pub fn gutter(&self) -> usize {
        self.lines.len().to_string().len() + 1
    }

    /// Clique na posição (coluna, linha) da área do arquivo: leva o cursor para lá.
    pub fn click(&mut self, x: u16, y: u16) {
        if self.preview {
            return;
        }
        let gutter = self.gutter();
        self.cy = (self.top + y as usize).min(self.lines.len() - 1);
        let want = (x as usize).saturating_sub(gutter);
        let chars: Vec<char> = self.lines[self.cy].chars().collect();
        let mut cx = self.left.min(chars.len());
        let mut col = 0;
        while cx < chars.len() && col + cw(chars[cx]) <= want {
            col += cw(chars[cx]);
            cx += 1;
        }
        self.cx = cx;
    }

    /// Procura a partir do cursor, dando a volta no fim do arquivo.
    pub fn find(&mut self, needle: &str) -> bool {
        if needle.is_empty() {
            return false;
        }
        let n = self.lines.len();
        for i in 0..=n {
            let y = (self.cy + i) % n;
            let line = &self.lines[y];
            let from = if i == 0 { self.byte(self.cx + 1).min(line.len()) } else { 0 };
            if let Some(pos) = line[from..].find(needle) {
                if i == n && from + pos >= self.byte(self.cx + 1) {
                    break;
                }
                self.cy = y;
                self.cx = line[..from + pos].chars().count();
                self.preview = false;
                return true;
            }
        }
        false
    }

    /// Desenha e devolve a posição do cursor na tela.
    pub fn draw(&mut self, area: Rect, buf: &mut Buffer) -> Option<(u16, u16)> {
        if self.preview {
            Paragraph::new(crate::md::render(&self.lines))
                .wrap(Wrap { trim: false })
                .scroll((self.ptop.min(u16::MAX as usize) as u16, 0))
                .render(area, buf);
            return None;
        }
        let gutter = self.gutter();
        if area.height == 0 || (area.width as usize) <= gutter + 1 {
            return None;
        }
        let h = area.height as usize;
        let w = area.width as usize - gutter;
        if self.cy < self.top {
            self.top = self.cy;
        } else if self.cy >= self.top + h {
            self.top = self.cy + 1 - h;
        }
        self.left = self.left.min(self.cx);
        let line: Vec<char> = self.lines[self.cy].chars().collect();
        while line[self.left..self.cx].iter().map(|&c| cw(c)).sum::<usize>() >= w {
            self.left += 1;
        }
        let dim = Style::default().add_modifier(Modifier::DIM);
        let mut kinds: Vec<u8> = Vec::new();
        // Estado de comentário de bloco das linhas acima da tela, calculado uma vez.
        if let Some(lang) = &self.lang {
            while self.block.len() <= self.top {
                let y = self.block.len() - 1;
                let chars: Vec<char> = self.lines[y].chars().collect();
                let next = syntax::line(lang, &chars, self.block[y], &mut kinds);
                self.block.push(next);
            }
        }
        let mut in_block = self.block.get(self.top).copied().unwrap_or(false);
        for row in 0..h {
            let y = self.top + row;
            let Some(text) = self.lines.get(y) else { break };
            let sy = area.y + row as u16;
            buf.set_string(area.x, sy, format!("{:>1$} ", y + 1, gutter - 1), dim);
            let chars: Vec<char> = text.chars().collect();
            match &self.lang {
                Some(lang) => in_block = syntax::line(lang, &chars, in_block, &mut kinds),
                None => kinds.clear(),
            }
            let mut x = 0;
            for (i, &c) in chars.iter().enumerate().skip(self.left) {
                let cwid = cw(c);
                if x + cwid > w {
                    break;
                }
                if c != '\t' && !c.is_control() {
                    let st = match kinds.get(i).copied().unwrap_or(syntax::NORMAL) {
                        syntax::COMMENT => Style::default().fg(Color::DarkGray),
                        syntax::STR => Style::default().fg(Color::Green),
                        syntax::NUM => Style::default().fg(Color::Magenta),
                        syntax::KW => Style::default().fg(Color::Cyan),
                        _ => Style::default(),
                    };
                    buf[(area.x + (gutter + x) as u16, sy)].set_char(c).set_style(st);
                }
                x += cwid;
            }
        }
        let col: usize = line[self.left..self.cx].iter().map(|&c| cw(c)).sum();
        Some((area.x + (gutter + col) as u16, area.y + (self.cy - self.top) as u16))
    }
}
