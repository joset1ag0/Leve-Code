//! Telas de extensão: um comando marcado com `"screen": true` não abre terminal.
//! O leve roda o comando, lê da saída um JSON que descreve a tela (textos, cartões,
//! campos, botões) e a desenha com os componentes do tema. Cada item pode trazer
//! uma `class`, que é um componente da própria extensão, definido no `tema.css` dela.
//!
//! Acionar um botão ou cartão roda o `run` dele, com os campos da tela em variáveis
//! `LEVE_CAMPO_<NOME>`. Se a saída for outra tela, ela troca a atual; senão a tela
//! fecha e a primeira linha da saída aparece no rodapé.

use std::path::{Path, PathBuf};
use std::time::Duration;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, Clear};
use ratatui::Frame;
use serde::Deserialize;

use crate::home::wrap;
use crate::plugins::ExtCommand;
use crate::term::Msg;
use crate::{centered, App, Mode};

/// Tempo que um comando de tela tem para responder, em segundos.
const LIMIT: u64 = 20;
const OUT_MAX: u64 = 256 * 1024;

#[derive(Deserialize, Clone, Default)]
pub struct Item {
    /// `title`, `text`, `card`, `field` ou `button`.
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub class: String,
    #[serde(default)]
    pub run: String,
}

impl Item {
    fn field(&self) -> bool {
        self.kind == "field"
    }

    /// Dá para parar nele com Tab e acionar.
    fn active(&self) -> bool {
        self.field() || (matches!(self.kind.as_str(), "button" | "card") && !self.run.is_empty())
    }
}

#[derive(Deserialize)]
struct Doc {
    #[serde(default)]
    title: String,
    #[serde(default)]
    items: Vec<Item>,
}

pub struct Screen {
    pub dir: PathBuf,
    pub title: String,
    pub items: Vec<Item>,
    pub focus: usize,
    pub error: String,
    pub busy: bool,
}

fn run(script: &str, root: &Path, env: &[(String, String)]) -> Result<String, String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(script)
        .current_dir(root)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let pipe = child.stdout.take().ok_or("sem saída")?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = pipe.take(OUT_MAX).read_to_end(&mut out);
        let _ = tx.send(out);
    });
    let Ok(out) = rx.recv_timeout(Duration::from_secs(LIMIT)) else {
        let _ = child.kill();
        return Err(format!("o comando passou de {LIMIT} segundos e foi interrompido"));
    };
    let ok = child.wait().is_ok_and(|s| s.success());
    let text = String::from_utf8_lossy(&out).trim().to_owned();
    match (ok, text.is_empty()) {
        (true, _) => Ok(text),
        (false, true) => Err("o comando falhou sem dizer por quê".into()),
        (false, false) => Err(text.lines().next().unwrap_or_default().to_owned()),
    }
}

impl App {
    pub(crate) fn open_screen(&mut self, c: &ExtCommand) {
        let s = Screen { dir: c.dir.clone(), title: c.title.clone(), items: Vec::new(), focus: 0, error: String::new(), busy: true };
        self.screen_run(&s, c.run.clone());
        self.mode = Mode::Screen(s);
    }

    /// Roda um comando da tela fora do laço da janela; a resposta volta em `Msg::Screen`.
    fn screen_run(&mut self, s: &Screen, script: String) {
        self.screen_seq += 1;
        let seq = self.screen_seq;
        let mut env = vec![
            ("LEVE_ROOT".to_owned(), self.root.to_string_lossy().into_owned()),
            ("LEVE_FILE".to_owned(), self.context_file()),
            ("LEVE_EXT_DIR".to_owned(), s.dir.to_string_lossy().into_owned()),
        ];
        for i in s.items.iter().filter(|i| i.field() && crate::vault::valid_key(&i.name).is_ok()) {
            env.push((format!("LEVE_CAMPO_{}", i.name.to_uppercase()), i.value.clone()));
        }
        let (root, tx) = (self.root.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Screen(seq, run(&script, &root, &env)));
        });
    }

    pub(crate) fn screen_done(&mut self, seq: u64, result: Result<String, String>) {
        if seq != self.screen_seq {
            return;
        }
        let Mode::Screen(s) = &mut self.mode else { return };
        s.busy = false;
        let text = match result {
            Ok(text) => text,
            Err(e) => return s.error = e,
        };
        if !text.starts_with('{') {
            self.msg = text.lines().next().unwrap_or("feito").chars().take(200).collect();
            self.mode = Mode::Normal;
            return;
        }
        match serde_json::from_str::<Doc>(&text) {
            Ok(doc) => {
                if !doc.title.is_empty() {
                    s.title = doc.title;
                }
                s.items = doc.items;
                s.focus = s.items.iter().position(Item::active).unwrap_or(0);
                s.error.clear();
            }
            Err(e) => s.error = format!("a extensão devolveu uma tela inválida: {e}"),
        }
    }

    /// Aciona o item em foco. Num campo sem `run`, vale o primeiro botão da tela.
    fn screen_act(&mut self, s: &mut Screen) {
        let Some(item) = s.items.get(s.focus) else { return };
        let script = if item.field() && item.run.is_empty() {
            s.items.iter().find(|i| i.kind == "button" && !i.run.is_empty()).map(|i| i.run.clone())
        } else {
            Some(item.run.clone())
        };
        if let Some(script) = script.filter(|r| !r.is_empty()) {
            (s.busy, s.error) = (true, String::new());
            self.screen_run(s, script);
        }
    }

    pub(crate) fn screen_key(&mut self, k: KeyEvent, mut s: Screen) {
        let step = |s: &mut Screen, back: bool| {
            let n = s.items.len();
            let order: Vec<usize> = if back { (1..=n).map(|d| (s.focus + n - d) % n).collect() } else { (1..=n).map(|d| (s.focus + d) % n).collect() };
            if let Some(i) = order.into_iter().find(|&i| s.items[i].active()) {
                s.focus = i;
            }
        };
        match k.code {
            KeyCode::Esc => {
                // A resposta de um comando ainda rodando não tem mais para onde voltar.
                self.screen_seq += 1;
                return;
            }
            _ if s.busy || s.items.is_empty() => {}
            KeyCode::Tab | KeyCode::Down => step(&mut s, false),
            KeyCode::BackTab | KeyCode::Up => step(&mut s, true),
            KeyCode::Enter => self.screen_act(&mut s),
            KeyCode::Backspace => {
                if let Some(i) = s.items.get_mut(s.focus).filter(|i| i.field()) {
                    i.value.pop();
                }
            }
            KeyCode::Char(c) if !k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {
                if let Some(i) = s.items.get_mut(s.focus).filter(|i| i.field()) {
                    i.value.push(c);
                }
            }
            _ => {}
        }
        self.mode = Mode::Screen(s);
    }

    pub(crate) fn screen_click(&mut self, x: u16, y: u16) {
        let Some(&(_, i)) = self.screen_hits.iter().find(|(r, _)| r.contains((x, y).into())) else { return };
        let Mode::Screen(mut s) = std::mem::replace(&mut self.mode, Mode::Normal) else { return };
        if !s.busy {
            s.focus = i;
            if !s.items[i].field() {
                self.screen_act(&mut s);
            }
        }
        self.mode = Mode::Screen(s);
    }

    pub(crate) fn screen_paste(&mut self, text: &str) {
        let Mode::Screen(s) = &mut self.mode else { return };
        if let Some(i) = s.items.get_mut(s.focus).filter(|i| i.field()) {
            i.value.push_str(text.lines().next().unwrap_or(""));
        }
    }

    /// Estilo de um item: o da `class` dele se o tema a define; senão o do componente padrão.
    fn class_style(&self, class: &str, default: &str, fallback: Color) -> (Style, u16) {
        let (own, base) = (self.theme.look(class), self.theme.look(default));
        if !self.pixels {
            return (Style::default().bg(fallback), 0);
        }
        let mut st = Style::default().bg(own.bg.or(base.bg).unwrap_or(fallback));
        if let Some(fg) = own.fg.or(base.fg) {
            st = st.fg(fg);
        }
        (st, if class.is_empty() || own.radius == 0 { base.radius } else { own.radius })
    }

    pub(crate) fn draw_screen(&mut self, f: &mut Frame, s: &Screen) -> Option<(u16, u16)> {
        let (bg, high, accent, soft) = self.tones();
        let full = f.area();
        let w = full.width.saturating_sub(4).clamp(20, 76).min(full.width);
        let inner_w = w.saturating_sub(4);
        // Primeiro mede: (item, linha onde começa, altura, coluna, largura).
        let mut place: Vec<(usize, u16, u16, u16, u16)> = Vec::new();
        let (mut vy, mut row) = (0u16, None::<(u16, u16)>);
        for (i, item) in s.items.iter().enumerate() {
            let button = item.kind == "button";
            if !button {
                row = None;
            }
            match item.kind.as_str() {
                "title" => {
                    place.push((i, vy, 1, 0, inner_w));
                    vy += 2;
                }
                "text" => {
                    let h = wrap(&item.text, inner_w as usize, 8).len() as u16;
                    place.push((i, vy, h, 0, inner_w));
                    vy += h + 1;
                }
                "card" => {
                    let lines = if item.text.is_empty() { 0 } else { wrap(&item.text, inner_w.saturating_sub(4) as usize, 3).len() as u16 };
                    let h = (u16::from(!item.title.is_empty()) + lines).max(1);
                    place.push((i, vy, h, 0, inner_w));
                    vy += h + 1;
                }
                "field" => {
                    place.push((i, vy, 2, 0, inner_w));
                    vy += 3;
                }
                "button" => {
                    let bw = (item.text.chars().count() as u16 + 2).min(inner_w);
                    match row {
                        Some((ry, rx)) if rx + bw <= inner_w => {
                            place.push((i, ry, 1, rx, bw));
                            row = Some((ry, rx + bw + 1));
                        }
                        _ => {
                            place.push((i, vy, 1, 0, bw));
                            row = Some((vy, bw + 1));
                            vy += 2;
                        }
                    }
                }
                _ => {}
            }
        }
        let total = vy.saturating_sub(1).max(1);
        let h = (total + 4).min(full.height);
        let area = centered(full, w, h);
        f.render_widget(Clear, area);
        let edge = if self.pixels { bg } else { soft };
        self.rounds.retain(|(r, _)| !r.intersects(area));
        self.round(area, "painel");
        let block = Block::bordered()
            .style(Style::default().bg(bg))
            .border_style(Style::default().fg(edge))
            .title(format!(" {} ", s.title))
            .title_style(Style::default().fg(Color::Reset).add_modifier(Modifier::BOLD));
        let inner = block.inner(area);
        f.render_widget(block, area);
        let view = inner.height.saturating_sub(2);
        // Rola o bastante para o item em foco ficar à vista.
        let top = place
            .iter()
            .find(|p| p.0 == s.focus)
            .map_or(0, |&(_, y, ih, _, _)| (y + ih).saturating_sub(view));
        let x0 = inner.x + 1;
        let mut cursor = None;
        self.screen_hits.clear();
        for &(i, y, ih, dx, iw) in &place {
            if y < top || y + ih - top > view {
                continue;
            }
            let (item, focused) = (&s.items[i], i == s.focus && !s.busy);
            let rect = Rect::new(x0 + dx, inner.y + y - top, iw, ih);
            let buf = f.buffer_mut();
            match item.kind.as_str() {
                "title" => {
                    buf.set_stringn(rect.x, rect.y, &item.text, iw as usize, Style::default().add_modifier(Modifier::BOLD));
                }
                "text" => {
                    let (st, _) = self.class_style(&item.class, "apagado", bg);
                    for (n, line) in wrap(&item.text, iw as usize, 8).iter().enumerate() {
                        buf.set_stringn(rect.x, rect.y + n as u16, line, iw as usize, st.bg(bg).fg(st.fg.unwrap_or(soft)));
                    }
                }
                "card" => {
                    let chosen = format!("{}:escolhido", if item.class.is_empty() { "cartao" } else { &item.class });
                    let (mut st, radius) = self.class_style(&item.class, "cartao", if focused { high } else { bg });
                    // Cartão sem classe própria precisa se destacar do fundo do painel.
                    if item.class.is_empty() && self.pixels {
                        st = st.bg(high);
                    }
                    if focused {
                        st = st.bg(self.theme.look(&chosen).bg.filter(|_| self.pixels).unwrap_or(high));
                    }
                    buf.set_style(rect, st);
                    if focused {
                        buf.set_style(Rect::new(rect.x, rect.y, 1, ih), Style::default().bg(accent));
                    }
                    let mut ly = rect.y;
                    if !item.title.is_empty() {
                        buf.set_stringn(rect.x + 2, ly, &item.title, iw.saturating_sub(4) as usize, st.add_modifier(Modifier::BOLD));
                        ly += 1;
                    }
                    if !item.text.is_empty() {
                        for line in wrap(&item.text, iw.saturating_sub(4) as usize, 3) {
                            buf.set_stringn(rect.x + 2, ly, &line, iw.saturating_sub(4) as usize, st);
                            ly += 1;
                        }
                    }
                    if self.pixels && radius > 0 {
                        self.rounds.push((rect, radius));
                    }
                }
                "field" => {
                    let label = if item.label.is_empty() { &item.name } else { &item.label };
                    buf.set_stringn(rect.x, rect.y, label, iw as usize, Style::default().fg(if focused { Color::Reset } else { soft }));
                    let line = Rect::new(rect.x, rect.y + 1, iw, 1);
                    let (st, radius) = self.class_style(&item.class, "campo", high);
                    buf.set_style(line, st);
                    if focused {
                        buf.set_style(Rect::new(line.x, line.y, 1, 1), Style::default().bg(accent));
                    }
                    let room = iw.saturating_sub(4) as usize;
                    let skip = item.value.chars().count().saturating_sub(room);
                    let shown: String = item.value.chars().skip(skip).collect();
                    buf.set_string(line.x + 2, line.y, &shown, st);
                    if focused {
                        cursor = Some((line.x + 2 + shown.chars().count() as u16, line.y));
                    }
                    if self.pixels && radius > 0 {
                        self.rounds.push((line, radius));
                    }
                }
                _ => {
                    let (mut st, radius) = self.class_style(&item.class, "botao", high);
                    if focused {
                        st = Style::default().bg(accent).fg(Color::Black).add_modifier(Modifier::BOLD);
                    }
                    let text: String = item.text.chars().take(iw.saturating_sub(2) as usize).collect();
                    buf.set_string(rect.x, rect.y, format!(" {text} "), st);
                    if self.pixels && radius > 0 {
                        self.rounds.push((rect, radius));
                    }
                }
            }
            if item.active() {
                self.screen_hits.push((rect, i));
            }
        }
        let (note, st) = match (s.busy, s.error.is_empty()) {
            (true, _) => ("carregando…", Style::default().fg(soft)),
            (false, false) => (s.error.as_str(), Style::default().fg(Color::Red)),
            (false, true) if s.items.is_empty() => ("a extensão devolveu uma tela vazia", Style::default().fg(soft)),
            _ => ("", Style::default()),
        };
        f.buffer_mut().set_stringn(x0, inner.y + inner.height.saturating_sub(1), note, inner_w as usize, st);
        self.panel_rect = area;
        cursor
    }
}
