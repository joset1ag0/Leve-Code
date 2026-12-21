//! Tela inicial: as conversas recentes do Claude Code, com o resumo de cada uma,
//! e os atalhos para começar algo novo. Aparece sem aba aberta e com Ctrl-A h.

use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

use crate::sessions::{ago, Ask, Session};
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

/// Abas da tela inicial: as conversas e os projetos mais abertos em cada período (em dias).
const TABS: [(&str, u64); 5] = [("conversas", 0), ("em alta hoje", 1), ("na semana", 7), ("no mês", 30), ("no ano", 365)];

fn opens_file() -> Option<std::path::PathBuf> {
    Some(crate::state::state_dir()?.join("aberturas.tsv"))
}

fn cmd_file() -> Option<std::path::PathBuf> {
    Some(crate::state::state_dir()?.join("comandos-conversas.tsv"))
}

/// Comando que continua cada conversa (código da conversa → comando); quem não está aqui continua com `claude`.
pub fn load_cmds() -> std::collections::HashMap<String, String> {
    let text = cmd_file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    text.lines().filter_map(|l| l.split_once('\t')).map(|(id, cmd)| (id.to_owned(), cmd.to_owned())).collect()
}

/// Anota que a pasta foi aberta agora: é o que conta para os projetos em alta.
pub fn record_open(root: &std::path::Path) {
    use std::io::Write;
    let Some(f) = opens_file() else { return };
    let _ = std::fs::create_dir_all(f.parent().unwrap());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
        let _ = writeln!(file, "{now}\t{}", root.display());
    }
}

/// Pastas mais abertas nos últimos `days` dias, da mais para a menos aberta.
fn trending(days: u64) -> Vec<Session> {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    let text = opens_file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut count: std::collections::HashMap<&str, (usize, u64)> = std::collections::HashMap::new();
    for line in text.lines() {
        let Some((at, path)) = line.split_once('\t') else { continue };
        let Ok(at) = at.parse::<u64>() else { continue };
        if now.saturating_sub(at) <= days * 86_400 {
            let e = count.entry(path).or_default();
            (e.0, e.1) = (e.0 + 1, e.1.max(at));
        }
    }
    let mut list: Vec<(&str, (usize, u64))> = count.into_iter().collect();
    list.sort_by(|a, b| (b.1).cmp(&a.1));
    list.into_iter()
        .filter(|(path, _)| std::path::Path::new(path).is_dir())
        .take(12)
        .map(|(path, (n, at))| {
            let cwd = std::path::PathBuf::from(path);
            let title = cwd.file_name().map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned());
            let times = if n == 1 { "aberto 1 vez".to_owned() } else { format!("aberto {n} vezes") };
            Session { id: String::new(), cwd, title, last: String::new(), summary: times, when: UNIX_EPOCH + Duration::from_secs(at), busy: false }
        })
        .collect()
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
        let _ = self.scan.send(Ask::Scan);
    }

    /// Cores de (cartão, cartão escolhido, destaque, texto apagado). Na janela são
    /// as da paleta dela; no terminal, as de 256 cores.
    pub(crate) fn tones(&self) -> (Color, Color, Color, Color) {
        if self.pixels {
            let t = &self.theme;
            (
                t.look("cartao").bg.unwrap_or(Color::Indexed(235)),
                t.look("cartao:escolhido").bg.unwrap_or(Color::Indexed(238)),
                t.look("destaque").fg.unwrap_or(Color::Indexed(75)),
                t.look("apagado").fg.unwrap_or(Color::Indexed(246)),
            )
        } else {
            (Color::Indexed(235), Color::Indexed(238), Color::Indexed(75), Color::Indexed(246))
        }
    }

    /// Estilo de botão: o do tema na janela; no terminal, o fundo de cartão escolhido.
    pub(crate) fn button(&self) -> Style {
        let look = self.theme.look("botao");
        match (self.pixels, look.bg) {
            (true, Some(bg)) => Style::default().bg(bg).fg(look.fg.unwrap_or(Color::Reset)),
            _ => Style::default().bg(self.tones().1),
        }
    }

    /// Pede à janela para arredondar os cantos desta área, com o raio do componente.
    pub(crate) fn round(&mut self, area: Rect, name: &str) {
        let radius = self.theme.look(name).radius;
        if self.pixels && radius > 0 {
            self.rounds.push((area, radius));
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
        self.home_acts.clear();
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
        // Primeiro o que abre uma aba nova; o Claude, que é o mais usado, em destaque.
        let chips = [('c', "+ Claude".to_owned()), ('z', "+ Codex".into()), ('t', "+ terminal".into()), ('i', "assistente".into()), ('C', "contas".into()), ('k', "comandos".into()), ('j', "loja".into()), ('w', "workspaces".into()), ('S', "compartilhar".into()), ('l', secrets)];
        let main_look = self.theme.look("botao:principal");
        let mut cx = x;
        for (key, label) in chips {
            let text = format!(" {label} ");
            let cw = text.chars().count() as u16;
            // Não coube: os botões continuam na linha de baixo.
            if cx + cw > x + w && cx > x {
                cx = x;
                y += 2;
            }
            let (st, look) = match (key, self.pixels, main_look.bg) {
                ('c', true, Some(bg)) => (Style::default().bg(bg).fg(main_look.fg.unwrap_or(Color::Black)).add_modifier(Modifier::BOLD), "botao:principal"),
                _ => (self.button(), "botao"),
            };
            buf.set_string(cx, y, &text, st);
            self.round(Rect::new(cx, y, cw, 1), look);
            self.home_chips.push((Rect::new(cx, y, cw, 1), key));
            cx += cw + 1;
        }
        y += 2;

        // Abas: as conversas, ou os projetos mais abertos em cada período.
        let mut tx = x;
        for (i, (name, _)) in TABS.iter().enumerate() {
            let text = format!(" {name} ");
            let tw = text.chars().count() as u16;
            if tx + tw > x + w {
                break;
            }
            let st = if i == self.home_tab && self.pixels {
                // Na janela, a aba escolhida é sublinhada na cor de destaque, sem bloco.
                Style::default().fg(accent).add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
            } else if i == self.home_tab {
                Style::default().fg(Color::Black).bg(accent).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(soft)
            };
            buf.set_string(tx, y, &text, st);
            self.home_acts.push((Rect::new(tx, y, tw, 1), char::from(b'0' + i as u8)));
            tx += tw + 1;
        }
        y += 2;
        let trend = self.home_tab > 0;

        // Campo de busca, com os dois jeitos de buscar ao lado.
        if !trend {
        let buttons = [('\n', " buscar "), ('i', " buscar com IA ")];
        let bw: u16 = buttons.iter().map(|(_, t)| t.chars().count() as u16 + 1).sum();
        let fw = w.saturating_sub(bw);
        let field = Rect::new(x, y, fw, 1);
        buf.set_style(field, Style::default().bg(if self.home_typing { card_sel } else { card }));
        self.round(field, "campo");
        if self.home_query.is_empty() && !self.home_typing {
            buf.set_stringn(x + 1, y, "buscar nas conversas: clique aqui ou tecle /", fw.saturating_sub(2) as usize, Style::default().fg(soft));
        } else {
            let room = fw.saturating_sub(3) as usize;
            let skip = self.home_query.chars().count().saturating_sub(room);
            let shown: String = self.home_query.chars().skip(skip).collect();
            buf.set_string(x + 1, y, &shown, Style::default());
            if self.home_typing {
                let cx = x + 1 + shown.chars().count() as u16;
                buf.set_string(cx, y, " ", Style::default().add_modifier(Modifier::REVERSED));
            }
        }
        self.home_acts.push((field, '/'));
        let mut bx = x + fw + 1;
        for (act, text) in buttons {
            let tw = text.chars().count() as u16;
            buf.set_string(bx, y, text, self.button());
            self.round(Rect::new(bx, y, tw, 1), "botao");
            self.home_acts.push((Rect::new(bx, y, tw, 1), act));
            bx += tw + 1;
        }
        y += 2;
        }

        let searching = !self.home_query.is_empty() && !self.home_typing;
        let label = match (self.loaded && !self.home_busy, self.sessions.is_empty()) {
            _ if trend && self.home_trend.is_empty() => "Nenhum projeto aberto neste período.",
            _ if trend => "projetos que você mais abriu no período · Enter ou clique abre",
            (false, _) => "procurando…",
            (true, true) if searching => "Nenhuma conversa encontrada. Tente outras palavras, ou buscar com IA.",
            (true, true) if self.home_shelf => "Nenhuma conversa arquivada.",
            (true, true) => "Nenhuma conversa do Claude Code ainda. Ctrl-A c abre a primeira.",
            (true, false) if searching => "conversas encontradas",
            (true, false) if self.home_shelf => "conversas arquivadas",
            (true, false) => "conversas recentes",
        };
        buf.set_stringn(x, y, label, w as usize, Style::default().fg(soft));
        let shelf = if self.home_shelf { " ver as recentes " } else { " ver as arquivadas " };
        let sw = shelf.chars().count() as u16;
        if sw + 30 < w && !trend {
            buf.set_string(x + w - sw, y, shelf, self.button());
            self.round(Rect::new(x + w - sw, y, sw, 1), "botao");
            self.home_acts.push((Rect::new(x + w - sw, y, sw, 1), 'v'));
        }
        y += 2;

        let fit = ((bottom.saturating_sub(y) + 1) / (CARD_H + 1)).max(1) as usize;
        if self.home_sel < self.home_top {
            self.home_top = self.home_sel;
        } else if self.home_sel >= self.home_top + fit {
            self.home_top = self.home_sel + 1 - fit;
        }
        let shown: Vec<Session> = self.home_list().iter().skip(self.home_top).take(fit).cloned().collect();
        let inner = w.saturating_sub(4) as usize;
        for (n, s) in shown.iter().enumerate() {
            if y + CARD_H > bottom {
                break;
            }
            let i = self.home_top + n;
            let selected = i == self.home_sel;
            let r = Rect::new(x, y, w, CARD_H);
            buf.set_style(r, Style::default().bg(if selected { card_sel } else { card }));
            self.round(r, "cartao");
            if selected {
                buf.set_style(Rect::new(x, y, 1, CARD_H), Style::default().bg(accent));
            }
            let when = ago(s.when);
            let wl = when.chars().count();
            buf.set_string(x + w - 2 - wl as u16, y, &when, Style::default().fg(soft));
            let room = inner.saturating_sub(wl + 2) as u16;
            self.heading(buf, (x + 2, y), 1, room, &s.title, Color::Reset);
            let mut meta = tilde(&s.cwd);
            // Na conversa escolhida o comando aparece no botão, que fica por cima deste texto.
            let own = self.home_cmds.get(&s.id).cloned();
            if let (Some(cmd), false) = (&own, selected && w > 50) {
                meta.push_str("  ·  continua com ");
                meta.push_str(cmd);
            }
            if s.busy {
                meta.push_str("  ·  resumindo…");
            }
            buf.set_stringn(x + 2, y + 1, meta, inner, Style::default().fg(accent));
            // Trocando o comando desta conversa: o campo fica no lugar dos botões dela.
            if self.home_cmd_typing && self.home_cmd_id == s.id && w > 50 && !trend {
                let label = "continuar com ";
                let (lw, cw) = (label.chars().count() as u16, 30);
                let fx = x + w - 2 - cw;
                buf.set_string(fx - lw, y + 1, label, Style::default().fg(soft));
                let field = Rect::new(fx, y + 1, cw, 1);
                buf.set_style(field, Style::default().bg(card));
                self.round(field, "campo");
                let room = cw.saturating_sub(3) as usize;
                let skip = self.home_cmd.chars().count().saturating_sub(room);
                let text: String = self.home_cmd.chars().skip(skip).collect();
                buf.set_string(fx + 1, y + 1, &text, Style::default());
                let cx = fx + 1 + text.chars().count() as u16;
                buf.set_string(cx, y + 1, " ", Style::default().add_modifier(Modifier::REVERSED));
                self.home_acts.push((field, 'C'));
            } else if selected && w > 50 && !trend {
                // A conversa escolhida mostra o que dá para fazer com ela.
                let ask = self.home_del.as_deref() == Some(s.id.as_str());
                let cmd = own.map_or_else(|| " trocar comando ".to_owned(), |c| format!(" comando: {c} "));
                let acts = [
                    ('c', cmd.as_str()),
                    ('a', if self.home_shelf { " desarquivar " } else { " arquivar " }),
                    ('d', if ask { " excluir mesmo? " } else { " excluir " }),
                ];
                let mut ax = x + w - 2 - acts.iter().map(|(_, t)| t.chars().count() as u16 + 1).sum::<u16>();
                for (act, text) in acts {
                    let tw = text.chars().count() as u16;
                    buf.set_string(ax + 1, y + 1, text, Style::default().bg(card));
                    self.round(Rect::new(ax + 1, y + 1, tw, 1), "botao");
                    self.home_acts.push((Rect::new(ax + 1, y + 1, tw, 1), act));
                    ax += tw + 1;
                }
            }
            let body = if s.summary.is_empty() { format!("último pedido: {}", s.last) } else { s.summary.clone() };
            for (row, line) in wrap(&body, inner, 2).iter().enumerate() {
                buf.set_stringn(x + 2, y + 2 + row as u16, line, inner, Style::default().fg(soft));
            }
            self.home_cards.push((r, i));
            y += CARD_H + 1;
        }
    }

    /// O que a lista da tela inicial mostra agora: conversas ou projetos em alta.
    fn home_list(&self) -> &Vec<Session> {
        if self.home_tab > 0 { &self.home_trend } else { &self.sessions }
    }

    fn home_show(&mut self, tab: usize) {
        self.home_tab = tab.min(TABS.len() - 1);
        self.home_trend = if self.home_tab > 0 { trending(TABS[self.home_tab].1) } else { Vec::new() };
        (self.home_sel, self.home_top, self.home_typing, self.home_del) = (0, 0, false, None);
    }

    /// Botões da tela inicial: busca, arquivadas e o que fazer com a conversa escolhida.
    fn home_act(&mut self, act: char) {
        if let Some(tab) = act.to_digit(10) {
            return self.home_show(tab as usize);
        }
        if self.home_tab > 0 {
            return;
        }
        let picked = self.sessions.get(self.home_sel).map(|s| (s.id.clone(), s.title.clone()));
        if act != 'd' {
            self.home_del = None;
        }
        match act {
            '/' => self.home_typing = true,
            'c' => {
                let Some((id, _)) = picked else { return };
                self.home_cmd = self.home_cmds.get(&id).cloned().unwrap_or_default();
                (self.home_cmd_id, self.home_typing, self.home_cmd_typing) = (id, false, true);
            }
            '\n' | 'i' => {
                self.home_typing = false;
                let q = self.home_query.trim().to_owned();
                if act == 'i' && q.is_empty() {
                    self.msg = "escreva no campo de busca o que você procura".into();
                    self.home_typing = true;
                    return;
                }
                if act == 'i' {
                    self.msg = "a IA está procurando; leva alguns segundos".into();
                }
                self.home_view = crate::sessions::view_key(self.home_shelf, act == 'i', &q);
                let _ = self.scan.send(if act == 'i' { Ask::Smart(q) } else { Ask::Find(q) });
                (self.home_busy, self.home_sel, self.home_top) = (true, 0, 0);
            }
            'v' => {
                self.home_shelf = !self.home_shelf;
                // Trocar de lista desfaz a busca: o campo e o pedido andam juntos.
                self.home_query.clear();
                self.home_view = crate::sessions::view_key(self.home_shelf, false, "");
                let _ = self.scan.send(Ask::Find(String::new()));
                let _ = self.scan.send(Ask::Archived(self.home_shelf));
                (self.home_busy, self.home_sel, self.home_top) = (true, 0, 0);
            }
            'a' => {
                let Some((id, _)) = picked else { return };
                self.msg = if self.home_shelf { "conversa de volta às recentes" } else { "conversa arquivada: veja em \"ver as arquivadas\"" }.into();
                let _ = self.scan.send(Ask::Archive(id, !self.home_shelf));
            }
            'd' => {
                let Some((id, title)) = picked else { return };
                if self.home_del.as_deref() == Some(id.as_str()) {
                    self.home_del = None;
                    self.msg = "conversa excluída (fica na lixeira do leve)".into();
                    let _ = self.scan.send(Ask::Delete(id));
                } else {
                    self.msg = format!("excluir \"{title}\"? aperte d ou clique em excluir de novo");
                    self.home_del = Some(id);
                }
            }
            _ => {}
        }
    }

    /// Sai do campo do comando e guarda o que ficou escrito, para aquela conversa.
    fn keep_cmd(&mut self) {
        self.home_cmd_typing = false;
        let cmd = self.home_cmd.trim().to_owned();
        if cmd.is_empty() {
            self.home_cmds.remove(&self.home_cmd_id);
        } else {
            self.home_cmds.insert(self.home_cmd_id.clone(), cmd.clone());
        }
        let text: String = self.home_cmds.iter().map(|(id, cmd)| format!("{id}\t{cmd}\n")).collect();
        let saved = cmd_file().ok_or_else(|| "sem pasta de usuário".to_owned()).and_then(|f| {
            std::fs::create_dir_all(f.parent().unwrap()).and_then(|()| std::fs::write(f, text)).map_err(|e| e.to_string())
        });
        self.msg = match saved {
            Ok(()) if cmd.is_empty() => "essa conversa volta a continuar com: claude".into(),
            Ok(()) => format!("essa conversa continua com: {cmd}"),
            Err(e) => format!("não consegui guardar o comando: {e}"),
        };
    }

    pub(crate) fn home_key(&mut self, k: KeyEvent) {
        if self.home_cmd_typing {
            match k.code {
                KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => self.home_cmd.push(c),
                KeyCode::Backspace => {
                    self.home_cmd.pop();
                }
                KeyCode::Enter | KeyCode::Esc | KeyCode::Down => self.keep_cmd(),
                _ => {}
            }
            return;
        }
        if self.home_typing {
            match k.code {
                KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => self.home_query.push(c),
                KeyCode::Backspace => {
                    self.home_query.pop();
                }
                KeyCode::Enter => self.home_act('\n'),
                KeyCode::Tab => self.home_act('i'),
                KeyCode::Down => self.home_typing = false,
                KeyCode::Esc => {
                    self.home_query.clear();
                    self.home_act('\n');
                }
                _ => {}
            }
            return;
        }
        match k.code {
            _ if nav(&k, self.home_list().len(), &mut self.home_sel) => self.home_del = None,
            KeyCode::Right => self.home_show(self.home_tab + 1),
            KeyCode::Left => self.home_show(self.home_tab.saturating_sub(1)),
            KeyCode::Enter => self.open_session(self.home_sel),
            KeyCode::Char('r') => {
                let _ = self.scan.send(Ask::Scan);
                self.msg = "atualizando as conversas".into();
            }
            KeyCode::Char(c @ ('/' | 'a' | 'c' | 'd' | 'v' | 'i' | '0'..='4')) => self.home_act(c),
            KeyCode::Tab if self.sidebar => self.focus = Focus::Tree,
            KeyCode::Esc if !self.home_query.is_empty() => {
                self.home_query.clear();
                self.home_act('\n');
            }
            KeyCode::Esc if !self.tabs.is_empty() => self.home = false,
            _ => {}
        }
    }

    pub(crate) fn home_mouse(&mut self, x: u16, y: u16, left: bool, wheel: isize) {
        let inside = |r: &Rect| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height;
        // Clicar fora do campo do comando guarda o que foi escrito nele.
        if left && self.home_cmd_typing && !self.home_acts.iter().any(|(r, act)| *act == 'C' && inside(r)) {
            self.keep_cmd();
        }
        if wheel != 0 {
            let last = self.home_list().len().saturating_sub(1) as isize;
            self.home_sel = (self.home_sel as isize - wheel).clamp(0, last) as usize;
        } else if let Some(&(_, key)) = self.home_chips.iter().find(|(r, _)| inside(r)) {
            if left {
                self.leader(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE));
            }
        } else if let Some(&(_, act)) = self.home_acts.iter().find(|(r, _)| inside(r)) {
            if left {
                self.home_act(act);
            }
        } else if let Some(&(_, i)) = self.home_cards.iter().find(|(r, _)| inside(r)) {
            // Passar o mouse escolhe a conversa e mostra os botões dela; o clique abre.
            if self.home_sel != i {
                (self.home_sel, self.home_del) = (i, None);
            }
            if left {
                self.home_typing = false;
                self.open_session(i);
            }
        }
    }

    /// Continua a conversa: na pasta dela, trocando de workspace se for outra.
    fn open_session(&mut self, i: usize) {
        let Some(s) = self.home_list().get(i).cloned() else { return };
        // Projeto em alta não tem conversa: só abre a pasta.
        let project = s.id.is_empty();
        match std::fs::canonicalize(&s.cwd) {
            Ok(p) if p == self.root && project => self.msg = "essa já é a pasta aberta".into(),
            Ok(p) if p == self.root => self.resume_here(s.id, &s.title),
            Ok(p) if p.is_dir() => {
                if self.unsaved() {
                    self.msg = "salve os arquivos abertos antes de trocar de workspace".into();
                } else {
                    self.switch = Some(p);
                    if !project {
                        self.resume = Some((s.id, s.title));
                    }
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
        let program = self.home_cmds.get(&id).cloned().unwrap_or_default();
        let mut t = Term::new(tid, name, Kind::Claude, self.root.clone(), Some(id), Vec::new());
        t.secrets = self.pick.clone();
        t.program = program;
        self.push_tab(Tab::Term(t));
    }
}
