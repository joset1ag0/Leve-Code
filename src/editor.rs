use std::path::PathBuf;

use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::UnicodeWidthChar;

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
    trailing_nl: bool,
}

fn cw(c: char) -> usize {
    if c == '\t' {
        TAB
    } else {
        c.width().unwrap_or(0)
    }
}

impl Doc {
    pub fn open(path: PathBuf) -> Result<Doc, String> {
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
        Ok(Doc { path, lines, cx: 0, cy: 0, top: 0, left: 0, dirty: false, readonly, trailing_nl })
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

    pub fn insert_str(&mut self, s: &str) {
        if self.readonly {
            return;
        }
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
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete(),
            KeyCode::Char(c) if !ctrl && !k.modifiers.contains(KeyModifiers::ALT) => {
                self.insert_str(c.encode_utf8(&mut [0; 4]));
            }
            _ => {}
        }
        self.cx = self.cx.min(self.len());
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
                return true;
            }
        }
        false
    }

    /// Desenha e devolve a posição do cursor na tela.
    pub fn draw(&mut self, area: Rect, buf: &mut Buffer) -> Option<(u16, u16)> {
        let gutter = self.lines.len().to_string().len() + 1;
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
        for row in 0..h {
            let y = self.top + row;
            let Some(text) = self.lines.get(y) else { break };
            let sy = area.y + row as u16;
            buf.set_string(area.x, sy, format!("{:>1$} ", y + 1, gutter - 1), dim);
            let shown: String = text
                .chars()
                .skip(self.left)
                .flat_map(|c| {
                    let (ch, n) = match c {
                        '\t' => (' ', TAB),
                        c if c.is_control() => (' ', 0),
                        c => (c, 1),
                    };
                    std::iter::repeat(ch).take(n)
                })
                .collect();
            buf.set_stringn(area.x + gutter as u16, sy, shown, w, Style::default());
        }
        let col: usize = line[self.left..self.cx].iter().map(|&c| cw(c)).sum();
        Some((area.x + (gutter + col) as u16, area.y + (self.cy - self.top) as u16))
    }
}
