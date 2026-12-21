//! Janela própria do leve: desenha a grade de letras direto em pixels, com fonte
//! embutida, sem depender de nenhum terminal instalado. A interface é a mesma do
//! modo terminal; aqui só mudam a tela e a origem do teclado e do mouse.

use std::collections::HashMap;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use copypasta::ClipboardProvider;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};
use ratatui::Terminal;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use winit::window::{Icon, Window, WindowId};

use crate::term::Msg;
use crate::{housekeeping, App, AUTOSAVE};

const FONT: &[u8] = include_bytes!("../assets/DejaVuSansMono.ttf");
/// Fonte fina dos títulos da tela inicial.
const LIGHT: &[u8] = include_bytes!("../assets/DejaVuSans-ExtraLight.ttf");
const ICON: &[u8] = include_bytes!("../assets/leve.png");
const FONT_PT: f32 = 15.0;
const BG: u32 = 0x1b1d23;
const FG: u32 = 0xd8dae0;
const ANSI: [u32; 16] = [
    0x1b1d23, 0xe0606b, 0x8cc570, 0xe0b050, 0x5fa8ee, 0xc27be0, 0x4fbcc8, 0xb8bcc6, 0x5d6370,
    0xf07882, 0xa5d889, 0xf0c674, 0x7dbcf5, 0xd595ee, 0x6fd2dc, 0xf2f3f5,
];

type Clip = Box<dyn ClipboardProvider>;

/// Largura do aviso " copiado " que aparece ao lado da seleção.
const SEL_BTN: u16 = 9;

fn rgb(c: Color, default: u32) -> u32 {
    let idx = |i: u8| -> u32 {
        match i {
            0..=15 => ANSI[i as usize],
            16..=231 => {
                let v = |n: u8| if n == 0 { 0 } else { 55 + 40 * n as u32 };
                let i = i - 16;
                v(i / 36) << 16 | v(i / 6 % 6) << 8 | v(i % 6)
            }
            _ => (8 + 10 * (i as u32 - 232)) * 0x010101,
        }
    };
    match c {
        Color::Reset => default,
        Color::Black => ANSI[0],
        Color::Red => ANSI[1],
        Color::Green => ANSI[2],
        Color::Yellow => ANSI[3],
        Color::Blue => ANSI[4],
        Color::Magenta => ANSI[5],
        Color::Cyan => ANSI[6],
        Color::Gray => ANSI[7],
        Color::DarkGray => ANSI[8],
        Color::LightRed => ANSI[9],
        Color::LightGreen => ANSI[10],
        Color::LightYellow => ANSI[11],
        Color::LightBlue => ANSI[12],
        Color::LightMagenta => ANSI[13],
        Color::LightCyan => ANSI[14],
        Color::White => ANSI[15],
        Color::Indexed(i) => idx(i),
        Color::Rgb(r, g, b) => (r as u32) << 16 | (g as u32) << 8 | b as u32,
    }
}

/// Mistura `fg` sobre `bg` com cobertura `a` (0 a 255).
fn blend(bg: u32, fg: u32, a: u32) -> u32 {
    let ch = |s: u32| ((fg >> s & 255) * a + (bg >> s & 255) * (255 - a)) / 255;
    ch(16) << 16 | ch(8) << 8 | ch(0)
}

/// Linhas de moldura: (esquerda, direita, cima, baixo).
fn frame(c: char) -> Option<(bool, bool, bool, bool)> {
    Some(match c {
        '─' => (true, true, false, false),
        '│' => (false, false, true, true),
        '┌' | '╭' => (false, true, false, true),
        '┐' | '╮' => (true, false, false, true),
        '└' | '╰' => (false, true, true, false),
        '┘' | '╯' => (true, false, true, false),
        '├' => (false, true, true, true),
        '┤' => (true, false, true, true),
        '┬' => (true, true, false, true),
        '┴' => (true, true, true, false),
        '┼' => (true, true, true, true),
        _ => return None,
    })
}

struct Glyph {
    w: usize,
    h: usize,
    x: i32,
    y: i32,
    cover: Vec<u8>,
}

struct Screen {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    clip: Option<Clip>,
    w: usize,
    h: usize,
}

struct Gui {
    app: App,
    term: Terminal<TestBackend>,
    screen: Option<Screen>,
    font: fontdue::Font,
    glyphs: HashMap<char, Glyph>,
    light: fontdue::Font,
    /// Letras da fonte fina, por letra e tamanho.
    titles: HashMap<(char, u32), Glyph>,
    zoom: f32,
    px: f32,
    cw: usize,
    ch: usize,
    ascent: i32,
    mods: ModifiersState,
    cell: (u16, u16),
    pressed: Option<MouseButton>,
    wheel: f64,
    /// Seleção de texto com o mouse: (começo, fim, área em que vale).
    sel: Option<((u16, u16), (u16, u16), Rect)>,
    /// Último clique simples, para reconhecer os dois cliques seguidos.
    click: Option<(Instant, (u16, u16))>,
    last_save: Instant,
}

impl Gui {
    fn set_font(&mut self, scale: f64) {
        self.px = (FONT_PT * self.zoom * scale as f32).round().max(6.0);
        let lm = self.font.horizontal_line_metrics(self.px);
        let (asc, line) = lm.map_or((self.px, self.px * 1.2), |m| (m.ascent, m.new_line_size));
        self.ascent = asc.round() as i32;
        // O tema pode pedir linhas mais altas; a letra fica no meio da linha.
        let natural = line.ceil().max(1.0);
        self.ch = (natural * self.app.theme.line()).round() as usize;
        self.ascent += ((self.ch as f32 - natural) / 2.0).round() as i32;
        self.cw = self.font.metrics('M', self.px).advance_width.ceil().max(1.0) as usize;
        self.glyphs.clear();
        self.titles.clear();
    }

    fn fit(&mut self) {
        let Some(s) = &mut self.screen else { return };
        let size = s.window.inner_size();
        (s.w, s.h) = (size.width as usize, size.height as usize);
        if let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) {
            let _ = s.surface.resize(w, h);
        }
        let cols = (s.w / self.cw).clamp(20, 1000) as u16;
        let rows = (s.h / self.ch).clamp(5, 500) as u16;
        self.term.backend_mut().resize(cols, rows);
        s.window.request_redraw();
    }

    fn redraw(&self) {
        if let Some(s) = &self.screen {
            s.window.request_redraw();
        }
    }

    fn send(&mut self, ev: Event) {
        self.app.on_msg(Msg::Input(ev));
        self.redraw();
    }

    fn mouse(&mut self, kind: MouseEventKind) {
        let mut modifiers = KeyModifiers::NONE;
        modifiers.set(KeyModifiers::SHIFT, self.mods.shift_key());
        modifiers.set(KeyModifiers::CONTROL, self.mods.control_key());
        modifiers.set(KeyModifiers::ALT, self.mods.alt_key());
        self.send(Event::Mouse(MouseEvent { kind, column: self.cell.0, row: self.cell.1, modifiers }));
        // Botões "copiar" e "colar" e o botão direito: o pedido vem do editor.
        match self.app.clip.take() {
            Some(true) => {
                self.copy();
                self.redraw();
            }
            Some(false) if !self.paste() => {
                self.app.msg = "não há texto copiado para colar".into();
                self.redraw();
            }
            _ => {}
        }
    }

    fn selected(&self, x: u16, y: u16) -> bool {
        let Some((a, b, r)) = self.sel else { return false };
        let (a, b) = if (a.1, a.0) <= (b.1, b.0) { (a, b) } else { (b, a) };
        let in_rect = x >= r.x && x < r.x + r.width;
        in_rect && (y, x) >= (a.1, a.0) && (y, x) <= (b.1, b.0)
    }

    fn unselect(&mut self) {
        self.sel = None;
        self.app.sel_btn = None;
    }

    /// Põe o aviso de cópia logo abaixo do fim da seleção; sem linha abaixo, acima dela.
    fn place_button(&mut self) {
        let Some((a, b, r)) = self.sel else { return };
        let (a, b) = if (a.1, a.0) <= (b.1, b.0) { (a, b) } else { (b, a) };
        let y = if b.1 + 1 < r.y + r.height {
            b.1 + 1
        } else if a.1 > r.y {
            a.1 - 1
        } else {
            b.1
        };
        let x = (b.0 + 1).min(r.x + r.width).saturating_sub(SEL_BTN).max(r.x);
        self.app.sel_btn = Some((x, y, false));
    }

    /// Bloco de texto em volta da linha clicada: as linhas vizinhas até uma linha em branco.
    fn block(&self, r: Rect) -> Option<((u16, u16), (u16, u16), Rect)> {
        let buf = self.term.backend().buffer();
        // Última coluna com letra na linha; nenhuma se a linha está em branco.
        let last = |y: u16| (r.x..r.x + r.width).rev().find(|&x| !buf[(x, y)].symbol().trim().is_empty());
        let y = self.cell.1;
        if y >= r.y + r.height {
            return None;
        }
        last(y)?;
        let (mut top, mut bottom) = (y, y);
        while top > r.y && last(top - 1).is_some() {
            top -= 1;
        }
        while bottom + 1 < r.y + r.height && last(bottom + 1).is_some() {
            bottom += 1;
        }
        let end = (top..=bottom).filter_map(last).max()?;
        Some(((r.x, top), (end, bottom), r))
    }

    /// Texto da seleção, linha a linha, sem os espaços do fim.
    fn selection_text(&self) -> String {
        let buf = self.term.backend().buffer();
        let mut out = String::new();
        for y in 0..buf.area.height {
            let mut line = String::new();
            for x in 0..buf.area.width {
                if self.selected(x, y) {
                    line.push_str(buf[(x, y)].symbol());
                }
            }
            if !line.is_empty() {
                out.push_str(line.trim_end());
                out.push('\n');
            }
        }
        out.trim_end().to_owned()
    }

    fn key(&mut self, ev: winit::event::KeyEvent) {
        let (ctrl, alt, shift) = (self.mods.control_key(), self.mods.alt_key(), self.mods.shift_key());
        let mut m = KeyModifiers::NONE;
        m.set(KeyModifiers::CONTROL, ctrl);
        m.set(KeyModifiers::ALT, alt);
        m.set(KeyModifiers::SHIFT, shift);
        let code = match &ev.logical_key {
            Key::Named(n) => match n {
                NamedKey::Insert if shift => {
                    self.paste();
                    return;
                }
                NamedKey::Enter => KeyCode::Enter,
                NamedKey::Tab if shift => KeyCode::BackTab,
                NamedKey::Tab => KeyCode::Tab,
                NamedKey::Backspace => KeyCode::Backspace,
                NamedKey::Escape => KeyCode::Esc,
                NamedKey::ArrowUp => KeyCode::Up,
                NamedKey::ArrowDown => KeyCode::Down,
                NamedKey::ArrowLeft => KeyCode::Left,
                NamedKey::ArrowRight => KeyCode::Right,
                NamedKey::Home => KeyCode::Home,
                NamedKey::End => KeyCode::End,
                NamedKey::PageUp => KeyCode::PageUp,
                NamedKey::PageDown => KeyCode::PageDown,
                NamedKey::Delete => KeyCode::Delete,
                NamedKey::Insert => KeyCode::Insert,
                NamedKey::Space => KeyCode::Char(' '),
                NamedKey::F1 => KeyCode::F(1),
                NamedKey::F2 => KeyCode::F(2),
                NamedKey::F3 => KeyCode::F(3),
                NamedKey::F4 => KeyCode::F(4),
                NamedKey::F5 => KeyCode::F(5),
                NamedKey::F6 => KeyCode::F(6),
                NamedKey::F7 => KeyCode::F(7),
                NamedKey::F8 => KeyCode::F(8),
                NamedKey::F9 => KeyCode::F(9),
                NamedKey::F10 => KeyCode::F(10),
                NamedKey::F11 => KeyCode::F(11),
                NamedKey::F12 => KeyCode::F(12),
                _ => return,
            },
            Key::Character(s) if ctrl || alt => {
                let Some(c) = s.chars().next() else { return };
                let c = c.to_ascii_lowercase();
                // Ctrl-V cola em todo lugar; sem texto copiado, o terminal recebe a tecla
                // (é assim que o Claude cola imagem). Ctrl-C copia quando há seleção;
                // sem seleção, no terminal, é do programa.
                let file = matches!(self.app.mode, crate::Mode::Form(_))
                    || (self.app.focus == crate::Focus::Main
                        && matches!(self.app.tabs.get(self.app.active), Some(crate::Tab::File(_))));
                match c {
                    'v' if ctrl && (self.paste() || shift || file) => return,
                    'c' if ctrl && (shift || self.sel.is_some()) => {
                        self.copy();
                        return self.redraw();
                    }
                    '=' | '+' if ctrl => return self.zoom_by(1.1),
                    '-' if ctrl => return self.zoom_by(1.0 / 1.1),
                    '0' if ctrl => return self.zoom_by(0.0),
                    _ => KeyCode::Char(c),
                }
            }
            // Letras e acentos: o texto já vem composto pelo teclado do sistema.
            _ => {
                let Some(text) = ev.text else { return };
                self.unselect();
                for c in text.chars().filter(|c| !c.is_control()) {
                    self.app.on_msg(Msg::Input(Event::Key(KeyEvent::new(
                        KeyCode::Char(c),
                        KeyModifiers::NONE,
                    ))));
                }
                return self.redraw();
            }
        };
        self.unselect();
        self.send(Event::Key(KeyEvent::new(code, m)));
    }

    fn zoom_by(&mut self, factor: f32) {
        self.zoom = if factor == 0.0 { 1.0 } else { (self.zoom * factor).clamp(0.5, 3.0) };
        let scale = self.screen.as_ref().map_or(1.0, |s| s.window.scale_factor());
        self.set_font(scale);
        self.fit();
    }

    /// Cola o texto copiado; devolve se havia o que colar.
    fn paste(&mut self) -> bool {
        let text = self.screen.as_mut().and_then(|s| s.clip.as_mut()?.get_contents().ok());
        match text.filter(|t| !t.is_empty()) {
            Some(t) => {
                self.send(Event::Paste(t));
                true
            }
            None => false,
        }
    }

    fn copy(&mut self) {
        let text = self.selection_text();
        if text.is_empty() {
            self.app.msg = "arraste o mouse sobre o texto para selecionar; ele é copiado ao soltar".into();
            return;
        }
        if let Some(c) = self.screen.as_mut().and_then(|s| s.clip.as_mut()) {
            let _ = c.set_contents(text);
            self.app.msg = "copiado".into();
            if let Some(b) = &mut self.app.sel_btn {
                b.2 = true;
            }
        }
    }

    fn glyph(&mut self, c: char) -> &Glyph {
        let (font, px) = (&self.font, self.px);
        self.glyphs.entry(c).or_insert_with(|| {
            let (m, cover) = font.rasterize(c, px);
            Glyph { w: m.width, h: m.height, x: m.xmin, y: m.ymin, cover }
        })
    }

    fn paint(&mut self) {
        let Some((sw, sh)) = self.screen.as_ref().map(|s| (s.w, s.h)) else { return };
        if sw == 0 || sh == 0 {
            return;
        }
        let Some(px) = self.raster(sw, sh) else { return };
        let Some(s) = &mut self.screen else { return };
        if let Ok(mut frame) = s.surface.buffer_mut() {
            if frame.len() == px.len() {
                frame.copy_from_slice(&px);
                s.window.pre_present_notify();
                let _ = frame.present();
            }
        }
    }

    /// Desenha a interface em pixels: a grade de letras e, por cima, os títulos.
    fn raster(&mut self, sw: usize, sh: usize) -> Option<Vec<u32>> {
        self.term.draw(|f| self.app.draw(f)).ok()?;
        let cursor = self.app.cursor;
        let (cw, ch, ascent) = (self.cw, self.ch, self.ascent);
        let area = self.term.backend().buffer().area;
        let window = self.app.theme.look("janela");
        let (bg0, fg0) = (window.bg.map_or(BG, |c| rgb(c, BG)), window.fg.map_or(FG, |c| rgb(c, FG)));
        let mut px = vec![bg0; sw * sh];
        let rect = |px: &mut [u32], x0: usize, y0: usize, w: usize, h: usize, color: u32| {
            for y in y0..(y0 + h).min(sh) {
                let row = y * sw;
                px[row + x0.min(sw)..row + (x0 + w).min(sw)].fill(color);
            }
        };
        let thick = (self.px / 12.0).round().max(1.0) as usize;
        for y in 0..area.height {
            for x in 0..area.width {
                let cell = &self.term.backend().buffer()[(x, y)];
                let (mut fg, mut bg) = (rgb(cell.fg, fg0), rgb(cell.bg, bg0));
                let md = cell.modifier;
                let on_cursor = cursor == Some((x, y));
                if md.contains(Modifier::REVERSED) != (on_cursor || self.selected(x, y)) {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if md.contains(Modifier::DIM) {
                    fg = blend(bg, fg, 150);
                }
                let c = cell.symbol().chars().next().unwrap_or(' ');
                let (x0, y0) = (x as usize * cw, y as usize * ch);
                rect(&mut px, x0, y0, cw, ch, bg);
                if md.contains(Modifier::UNDERLINED) {
                    rect(&mut px, x0, y0 + ch - thick - 1, cw, thick, fg);
                }
                let (mx, my) = (x0 + (cw - thick.min(cw)) / 2, y0 + (ch - thick.min(ch)) / 2);
                match c {
                    ' ' => {}
                    '█' => rect(&mut px, x0, y0, cw, ch, fg),
                    '▀' => rect(&mut px, x0, y0, cw, ch / 2, fg),
                    '▄' => rect(&mut px, x0, y0 + ch / 2, cw, ch - ch / 2, fg),
                    _ => match frame(c) {
                        Some((l, r, u, d)) => {
                            if l {
                                rect(&mut px, x0, my, mx - x0 + thick, thick, fg);
                            }
                            if r {
                                rect(&mut px, mx, my, x0 + cw - mx, thick, fg);
                            }
                            if u {
                                rect(&mut px, mx, y0, thick, my - y0 + thick, fg);
                            }
                            if d {
                                rect(&mut px, mx, my, thick, y0 + ch - my, fg);
                            }
                        }
                        None => {
                            let bold = md.contains(Modifier::BOLD) as i32;
                            let g = self.glyph(c);
                            let (gx, gy) = (x0 as i32 + g.x, y0 as i32 + ascent - g.h as i32 - g.y);
                            for row in 0..g.h {
                                let py = gy + row as i32;
                                if py < 0 || py as usize >= sh {
                                    continue;
                                }
                                for col in 0..g.w {
                                    let a = g.cover[row * g.w + col] as u32;
                                    // Negrito: a mesma letra repetida um pixel ao lado.
                                    for shift in 0..=bold {
                                        let pxx = gx + col as i32 + shift;
                                        if a > 0 && pxx >= 0 && (pxx as usize) < sw {
                                            let i = py as usize * sw + pxx as usize;
                                            px[i] = blend(px[i], fg, a);
                                        }
                                    }
                                }
                            }
                        }
                    },
                }
            }
        }
        // Cantos redondos: fora do arco, o pixel volta a ser o fundo que está em volta.
        for &(r, radius) in &self.app.rounds {
            let (x0, y0) = (r.x as usize * cw, r.y as usize * ch);
            let (x1, y1) = (((r.x + r.width) as usize * cw).min(sw), ((r.y + r.height) as usize * ch).min(sh));
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let rad = (radius as usize).min((x1 - x0) / 2).min((y1 - y0) / 2);
            // O fundo em volta é o do pixel logo acima do canto, ou o da janela.
            let around = |px: &[u32], x: usize, y: usize| if y > 0 && x < sw { px[(y - 1) * sw + x] } else { bg0 };
            let outside = [around(&px, x0, y0), around(&px, x1 - 1, y0)];
            let below = |px: &[u32], x: usize| if y1 < sh { px[y1 * sw + x] } else { bg0 };
            let outside_low = [below(&px, x0), below(&px, x1 - 1)];
            for dy in 0..rad {
                for dx in 0..rad {
                    // Distância ao centro do arco; a borda é suavizada em um pixel.
                    let (fx, fy) = (rad as f32 - dx as f32 - 0.5, rad as f32 - dy as f32 - 0.5);
                    let cover = ((fx * fx + fy * fy).sqrt() - rad as f32 + 0.5).clamp(0.0, 1.0);
                    if cover <= 0.0 {
                        continue;
                    }
                    let a = (cover * 255.0) as u32;
                    for (px_x, px_y, color) in [
                        (x0 + dx, y0 + dy, outside[0]),
                        (x1 - 1 - dx, y0 + dy, outside[1]),
                        (x0 + dx, y1 - 1 - dy, outside_low[0]),
                        (x1 - 1 - dx, y1 - 1 - dy, outside_low[1]),
                    ] {
                        let i = px_y * sw + px_x;
                        px[i] = blend(px[i], color, a);
                    }
                }
            }
        }
        for b in &self.app.big {
            let rows = b.rows as usize * ch;
            let size = (rows as f32 * if b.rows == 1 { 0.9 } else { 0.72 }).round();
            let (asc, desc) = self
                .light
                .horizontal_line_metrics(size)
                .map_or((size, 0.0), |m| (m.ascent, m.descent));
            let base = b.y as f32 * ch as f32 + (rows as f32 - (asc - desc)) / 2.0 + asc;
            let fg = rgb(b.fg, fg0);
            let end = ((b.x + b.max) as usize * cw).min(sw) as f32;
            let mut pen = b.x as f32 * cw as f32;
            for c in b.text.chars() {
                let m = self.light.metrics(c, size);
                if pen + m.advance_width > end {
                    break;
                }
                let light = &self.light;
                let g = self.titles.entry((c, size as u32)).or_insert_with(|| {
                    let (m, cover) = light.rasterize(c, size);
                    Glyph { w: m.width, h: m.height, x: m.xmin, y: m.ymin, cover }
                });
                let (gx, gy) = (pen.round() as i32 + g.x, base.round() as i32 - g.h as i32 - g.y);
                for row in 0..g.h {
                    let py = gy + row as i32;
                    if py < 0 || py as usize >= sh {
                        continue;
                    }
                    for col in 0..g.w {
                        let (a, pxx) = (g.cover[row * g.w + col] as u32, gx + col as i32);
                        if a > 0 && pxx >= 0 && (pxx as usize) < sw {
                            let i = py as usize * sw + pxx as usize;
                            px[i] = blend(px[i], fg, a);
                        }
                    }
                }
                pen += m.advance_width;
            }
        }
        // Com um painel aberto, o que fica em volta escurece; o rodapé, que diz as teclas, não.
        if !matches!(self.app.mode, crate::Mode::Normal | crate::Mode::Leader | crate::Mode::Scroll) {
            let p = self.app.panel_rect;
            let (px0, py0) = (p.x as usize * cw, p.y as usize * ch);
            let (px1, py1) = ((p.x + p.width) as usize * cw, (p.y + p.height) as usize * ch);
            let foot = (area.height.saturating_sub(1) as usize * ch).min(sh);
            for y in 0..foot {
                let inside_y = y >= py0 && y < py1;
                for x in 0..sw {
                    if !(inside_y && x >= px0 && x < px1) {
                        let i = y * sw + x;
                        px[i] = blend(px[i], 0, 110);
                    }
                }
            }
        }
        Some(px)
    }
}

fn clipboard(window: &Window) -> Option<Clip> {
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Ok(RawDisplayHandle::Wayland(h)) = window.display_handle().map(|d| d.as_raw()) {
        // Seguro: o ponteiro vem da própria janela, que vive mais que a área de transferência.
        let (_, clip) = unsafe {
            copypasta::wayland_clipboard::create_clipboards_from_external(h.display.as_ptr())
        };
        return Some(Box::new(clip));
    }
    let _ = window;
    copypasta::ClipboardContext::new().ok().map(|c| Box::new(c) as Clip)
}

impl ApplicationHandler<Msg> for Gui {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.screen.is_some() {
            return;
        }
        let icon = image::load_from_memory(ICON).ok().and_then(|i| {
            let i = i.into_rgba8();
            let (w, h) = i.dimensions();
            Icon::from_rgba(i.into_raw(), w, h).ok()
        });
        let mut attrs = Window::default_attributes()
            .with_title("leve")
            .with_inner_size(LogicalSize::new(1180.0, 760.0))
            .with_window_icon(icon);
        // O nome "leve" liga a janela ao atalho leve.desktop, que traz o ícone.
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use winit::platform::wayland::WindowAttributesExtWayland as Wl;
            use winit::platform::x11::WindowAttributesExtX11 as X;
            attrs = Wl::with_name(attrs, "leve", "leve");
            attrs = X::with_name(attrs, "leve", "leve");
        }
        let Ok(window) = el.create_window(attrs).map(Rc::new) else { return el.exit() };
        let surface = softbuffer::Context::new(window.clone())
            .and_then(|c| softbuffer::Surface::new(&c, window.clone()));
        let Ok(surface) = surface else { return el.exit() };
        let scale = window.scale_factor();
        let clip = clipboard(&window);
        self.screen = Some(Screen { window, surface, clip, w: 0, h: 0 });
        self.set_font(scale);
        self.fit();
    }

    fn user_event(&mut self, _: &ActiveEventLoop, msg: Msg) {
        self.app.on_msg(msg);
        self.redraw();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                // Mesmo caminho do Ctrl-A q: avisa se há arquivo não salvo.
                self.app.leader(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
                self.redraw();
            }
            WindowEvent::Resized(_) => self.fit(),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.set_font(scale_factor);
                self.fit();
            }
            WindowEvent::RedrawRequested => self.paint(),
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.key(event)
            }
            WindowEvent::CursorMoved { position, .. } => {
                let size = self.term.backend().buffer().area;
                let cell = (
                    ((position.x.max(0.0) as usize / self.cw) as u16).min(size.width.saturating_sub(1)),
                    ((position.y.max(0.0) as usize / self.ch) as u16).min(size.height.saturating_sub(1)),
                );
                if cell != self.cell {
                    self.cell = cell;
                    match self.pressed {
                        Some(b) => {
                            // Depois de dois cliques o bloco já está escolhido: arrastar não o desfaz.
                            if let (MouseButton::Left, Some(sel), true) = (b, &mut self.sel, self.click.is_some()) {
                                sel.1 = cell;
                            }
                            self.mouse(MouseEventKind::Drag(b));
                        }
                        None => self.mouse(MouseEventKind::Moved),
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let b = match button {
                    winit::event::MouseButton::Left => MouseButton::Left,
                    winit::event::MouseButton::Right => MouseButton::Right,
                    winit::event::MouseButton::Middle => MouseButton::Middle,
                    _ => return,
                };
                if state == ElementState::Pressed {
                    // Clique no aviso ao lado da seleção copia de novo e mantém a seleção.
                    if let (MouseButton::Left, Some((bx, by, _))) = (b, self.app.sel_btn) {
                        if self.cell.1 == by && self.cell.0 >= bx && self.cell.0 < bx + SEL_BTN {
                            self.copy();
                            return self.redraw();
                        }
                    }
                    self.pressed = Some(b);
                    // Clique na barra de abas (onde fica o botão copiar) não desfaz a seleção.
                    if b == MouseButton::Left && self.cell.1 > 0 {
                        // A seleção vale dentro da área em que começou (árvore ou aba).
                        let (x, y) = self.cell;
                        let inside = |r: Rect| x >= r.x && x < r.x + r.width && y >= r.y;
                        let mut area = [self.app.main, self.app.side]
                            .into_iter()
                            .find(|r| inside(*r))
                            .unwrap_or(self.term.backend().buffer().area);
                        // Aba de terminal ou de arquivo à vista, sem janela por cima.
                        let tab = match self.app.tabs.get(self.app.active) {
                            _ if area != self.app.main || self.app.show_home() => None,
                            _ if !matches!(self.app.mode, crate::Mode::Normal | crate::Mode::Scroll) => None,
                            Some(crate::Tab::Image(_)) | None => None,
                            t => t,
                        };
                        // No arquivo, os números das linhas ficam fora da seleção.
                        if let Some(crate::Tab::File(d)) = tab {
                            let g = (d.gutter() as u16).min(area.width);
                            (area.x, area.width) = (area.x + g, area.width - g);
                        }
                        let twice = self
                            .click
                            .is_some_and(|(t, c)| c == self.cell && t.elapsed() < Duration::from_millis(400));
                        // Dois cliques seguidos escolhem o bloco de texto inteiro.
                        let block = if twice && tab.is_some() { self.block(area) } else { None };
                        self.click = block.is_none().then(|| (Instant::now(), self.cell));
                        self.sel = Some(block.unwrap_or((self.cell, self.cell, area)));
                        self.app.sel_btn = None;
                    }
                    self.mouse(MouseEventKind::Down(b));
                } else {
                    if self.pressed.take().is_none() {
                        return;
                    }
                    if b == MouseButton::Left {
                        // Arrastou ou deu dois cliques: copia. Só clicou: não há seleção.
                        match self.sel {
                            Some((a, z, _)) if a != z => {
                                self.place_button();
                                self.copy();
                            }
                            _ => self.unselect(),
                        }
                    }
                    self.mouse(MouseEventKind::Up(b));
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.wheel += match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64,
                    MouseScrollDelta::PixelDelta(p) => p.y / self.ch as f64,
                };
                while self.wheel.abs() >= 1.0 {
                    let up = self.wheel > 0.0;
                    self.wheel -= if up { 1.0 } else { -1.0 };
                    self.unselect();
                    self.mouse(if up { MouseEventKind::ScrollUp } else { MouseEventKind::ScrollDown });
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.app.quit {
            self.app.save();
            return el.exit();
        }
        // O editor pediu para pôr um texto na área de transferência (o link do projeto).
        if let Some(text) = self.app.clip_text.take() {
            if let Some(c) = self.screen.as_mut().and_then(|s| s.clip.as_mut()) {
                let _ = c.set_contents(text);
            }
            self.redraw();
        }
        let before = self.app.root.clone();
        housekeeping(&mut self.app, &mut self.last_save);
        if std::mem::take(&mut self.app.restyle) {
            let scale = self.screen.as_ref().map_or(1.0, |s| s.window.scale_factor());
            self.set_font(scale);
            self.fit();
        }
        if before != self.app.root {
            self.redraw();
        }
        el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + AUTOSAVE.min(Duration::from_secs(5))));
    }
}

pub fn run(mut app: App, rx: Receiver<Msg>) -> Result<(), String> {
    app.pixels = true;
    // Programas abertos dentro do leve podem usar cores de 24 bits.
    std::env::set_var("COLORTERM", "truecolor");
    let el = EventLoop::<Msg>::with_user_event().build().map_err(|e| e.to_string())?;
    let proxy = el.create_proxy();
    // A saída dos terminais chega por canal; esta ponte acorda a janela.
    std::thread::spawn(move || {
        while let Ok(msg) = rx.recv() {
            if proxy.send_event(msg).is_err() {
                break;
            }
        }
    });
    let font = fontdue::Font::from_bytes(FONT, fontdue::FontSettings::default())?;
    let light = fontdue::Font::from_bytes(LIGHT, fontdue::FontSettings::default())?;
    let term = Terminal::new(TestBackend::new(80, 24)).map_err(|e| e.to_string())?;
    let mut gui = Gui {
        app,
        term,
        screen: None,
        font,
        glyphs: HashMap::new(),
        light,
        titles: HashMap::new(),
        zoom: 1.0,
        px: FONT_PT,
        cw: 8,
        ch: 16,
        ascent: 12,
        mods: ModifiersState::empty(),
        cell: (0, 0),
        pressed: None,
        wheel: 0.0,
        sel: None,
        click: None,
        last_save: Instant::now(),
    };
    el.run_app(&mut gui).map_err(|e| e.to_string())
}
