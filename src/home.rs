//! Tela inicial: as conversas recentes do Claude Code, com o resumo de cada uma,
//! e os atalhos para começar algo novo. Aparece sem aba aberta e com Ctrl-A h.

use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

use crate::sessions::{ago, Session};
use crate::term::{Kind, Term};
use crate::{nav, App, Focus, Tab};

const CARD_H: u16 = 4;
const MAX_W: u16 = 104;

/// Texto que a janela própria desenha com a fonte fina, por cima da grade de letras.
#[cfg_attr(not(feature = "janela"), allow(dead_code))]
pub struct Big {
    pub x: u16,
    pub y: u16,
    /// Altura, em linhas da grade.
    pub rows: u16,
    /// Largura máxima, em colunas da grade.
    pub max: u16,
    pub text: String,
    pub fg: Color,
}

/// Quebra o texto em até `lines` linhas de `width` letras.
pub(crate) fn wrap(text: &str, width: usize, lines: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    for word in text.split_whitespace() {
        let len = out.last().unwrap().chars().count();
        if len > 0 && len + 1 + word.chars().count() > width {
            if out.len() == lines {
                out.last_mut().unwrap().push('…');
                break;
            }
            out.push(word.to_owned());
        } else {
            let cur = out.last_mut().unwrap();
            if len > 0 {
                cur.push(' ');
            }
            cur.push_str(word);
        }
    }
    out
}

fn tilde(path: &std::path::Path) -> String {
    match crate::state::home().and_then(|h| path.strip_prefix(h).ok().map(|p| p.to_path_buf())) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

impl App {
    pub(crate) fn show_home(&self) -> bool {
        self.home || self.tabs.is_empty()
    }

    pub(crate) fn go_home(&mut self) {
        self.home = true;
        self.focus = Focus::Main;
        let _ = self.scan.send(());
    }

    /// Cores de (cartão, cartão escolhido, destaque, texto apagado). Na janela são
    /// as da paleta dela; no terminal, as de 256 cores.
    pub(crate) fn tones(&self) -> (Color, Color, Color, Color) {
        if self.pixels {
            (Color::Rgb(0x23, 0x26, 0x2e), Color::Rgb(0x2e, 0x32, 0x3d), Color::Rgb(0x5f, 0xa8, 0xee), Color::Rgb(0x9a, 0xa0, 0xad))
        } else {
            (Color::Indexed(235), Color::Indexed(238), Color::Indexed(75), Color::Indexed(246))
        }
    }

    /// Título: na janela vai com a fonte fina; no terminal, em negrito na grade.
    fn heading(&mut self, buf: &mut Buffer, at: (u16, u16), rows: u16, max: u16, text: &str, fg: Color) {
        if self.pixels {
            self.big.push(Big { x: at.0, y: at.1, rows, max, text: text.to_owned(), fg });
        } else {
            let st = Style::default().fg(fg).add_modifier(Modifier::BOLD);
            buf.set_stringn(at.0, at.1 + rows / 2, text, max as usize, st);
        }
    }

    pub(crate) fn draw_home(&mut self, area: Rect, buf: &mut Buffer) {
        self.home_cards.clear();
        self.home_chips.clear();
        if area.width < 24 || area.height < 8 {
            return;
        }
        let (card, card_sel, accent, soft) = self.tones();
        let pad = if area.width >= 70 { 4 } else { 1 };
        let w = (area.width - 2 * pad).min(MAX_W);
        let x = area.x + pad;
        let bottom = area.y + area.height;
        let mut y = area.y + 1;

        let logo = if self.pixels && area.height >= 28 { 3 } else { 1 };
        self.heading(buf, (x, y), logo, w, "leve", Color::Reset);
        y += logo;
        if logo > 1 {
            self.heading(buf, (x, y), 1, w, "continue de onde parou", soft);
            y += 1;
        }
        y += 1;

        let secrets = match &self.pick {
            Some((v, g)) => format!("segredos: {v}/{g}"),
            None => "segredos: nenhum".into(),
        };
        let chips = [('c', "+ Claude".to_owned()), ('t', "+ terminal".into()), ('w', "workspaces".into()), ('j', "loja".into()), ('l', secrets)];
        let mut cx = x;
        for (key, label) in chips {
            let text = format!(" {label} ");
            let cw = text.chars().count() as u16;
            if cx + cw > x + w {
                break;
            }
            buf.set_string(cx, y, &text, Style::default().bg(card_sel));
            self.home_chips.push((Rect::new(cx, y, cw, 1), key));
            cx += cw + 1;
        }
        y += 2;

        let label = match (self.loaded, self.sessions.is_empty()) {
            (false, _) => "procurando conversas…",
            (true, true) => "Nenhuma conversa do Claude Code ainda. Ctrl-A c abre a primeira.",
            (true, false) => "conversas recentes",
        };
        buf.set_stringn(x, y, label, w as usize, Style::default().fg(soft));
        y += 2;

        let fit = ((bottom.saturating_sub(y) + 1) / (CARD_H + 1)).max(1) as usize;
        if self.home_sel < self.home_top {
            self.home_top = self.home_sel;
        } else if self.home_sel >= self.home_top + fit {
            self.home_top = self.home_sel + 1 - fit;
        }
        let shown: Vec<Session> = self.sessions.iter().skip(self.home_top).take(fit).cloned().collect();
        let inner = w.saturating_sub(4) as usize;
        for (n, s) in shown.iter().enumerate() {
            if y + CARD_H > bottom {
                break;
            }
            let i = self.home_top + n;
            let selected = i == self.home_sel;
            let r = Rect::new(x, y, w, CARD_H);
            buf.set_style(r, Style::default().bg(if selected { card_sel } else { card }));
            if selected {
                buf.set_style(Rect::new(x, y, 1, CARD_H), Style::default().bg(accent));
            }
            let when = ago(s.when);
            let wl = when.chars().count();
            buf.set_string(x + w - 2 - wl as u16, y, &when, Style::default().fg(soft));
            let room = inner.saturating_sub(wl + 2) as u16;
            self.heading(buf, (x + 2, y), 1, room, &s.title, Color::Reset);
            let mut meta = tilde(&s.cwd);
            if s.busy {
                meta.push_str("  ·  resumindo…");
            }
            buf.set_stringn(x + 2, y + 1, meta, inner, Style::default().fg(accent));
            let body = if s.summary.is_empty() { format!("último pedido: {}", s.last) } else { s.summary.clone() };
            for (row, line) in wrap(&body, inner, 2).iter().enumerate() {
                buf.set_stringn(x + 2, y + 2 + row as u16, line, inner, Style::default().fg(soft));
            }
            self.home_cards.push((r, i));
            y += CARD_H + 1;
        }
    }

    pub(crate) fn home_key(&mut self, k: KeyEvent) {
        match k.code {
            _ if nav(&k, self.sessions.len(), &mut self.home_sel) => {}
            KeyCode::Enter => self.open_session(self.home_sel),
            KeyCode::Char('r') => {
                let _ = self.scan.send(());
                self.msg = "atualizando as conversas".into();
            }
            KeyCode::Tab if self.sidebar => self.focus = Focus::Tree,
            KeyCode::Esc if !self.tabs.is_empty() => self.home = false,
            _ => {}
        }
    }

    pub(crate) fn home_mouse(&mut self, x: u16, y: u16, left: bool, wheel: isize) {
        let inside = |r: &Rect| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height;
        if wheel != 0 {
            let last = self.sessions.len().saturating_sub(1) as isize;
            self.home_sel = (self.home_sel as isize - wheel).clamp(0, last) as usize;
        } else if let Some(&(_, key)) = self.home_chips.iter().find(|(r, _)| inside(r)) {
            if left {
                self.leader(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE));
            }
        } else if let Some(&(_, i)) = self.home_cards.iter().find(|(r, _)| inside(r)) {
            self.home_sel = i;
            if left {
                self.open_session(i);
            }
        }
    }

    /// Continua a conversa: na pasta dela, trocando de workspace se for outra.
    fn open_session(&mut self, i: usize) {
        let Some(s) = self.sessions.get(i).cloned() else { return };
        match std::fs::canonicalize(&s.cwd) {
            Ok(p) if p == self.root => self.resume_here(s.id, &s.title),
            Ok(p) if p.is_dir() => {
                if self.unsaved() {
                    self.msg = "salve os arquivos abertos antes de trocar de workspace".into();
                } else {
                    self.switch = Some(p);
                    self.resume = Some((s.id, s.title));
                }
            }
            _ => self.msg = "a pasta dessa conversa não existe mais".into(),
        }
    }

    /// Aba do Claude que retoma a conversa (`claude --resume <id>`).
    pub(crate) fn resume_here(&mut self, id: String, title: &str) {
        let found = self
            .tabs
            .iter()
            .position(|t| matches!(t, Tab::Term(x) if x.claude_id.as_deref() == Some(id.as_str())));
        if let Some(i) = found {
            self.active = i;
            self.focus = Focus::Main;
            self.home = false;
            return;
        }
        let mut name: String = title.chars().take(20).collect();
        if title.chars().count() > 20 {
            name.push('…');
        }
        let tid = self.id();
        let mut t = Term::new(tid, name, Kind::Claude, self.root.clone(), Some(id), Vec::new());
        t.secrets = self.pick.clone();
        self.push_tab(Tab::Term(t));
    }
}
