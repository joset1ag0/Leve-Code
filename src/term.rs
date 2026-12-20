use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
use serde::{Deserialize, Serialize};

const SCROLLBACK: usize = 5000;
const SAVED_LINES: usize = 2000;

pub enum Msg {
    Input(Event),
    Output(u64, Vec<u8>),
    Exited(u64),
    /// Chamada do MCP interno: ferramenta, argumentos e por onde vai a resposta.
    Ctl(String, serde_json::Value, Sender<Result<String, String>>),
    /// Pedido do acesso externo (HTTP) e por onde vai a resposta.
    #[cfg(unix)]
    Web(crate::web::Request, Sender<crate::web::Answer>),
    /// Resposta de um comando de tela de extensão: número do pedido e a saída.
    Screen(u64, Result<String, String>),
    /// Lista nova das conversas recentes do Claude, para a tela inicial.
    /// A segunda parte diz a que pedido (busca, arquivadas) a lista responde.
    Sessions(Vec<crate::sessions::Session>, String),
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Shell,
    Claude,
    Codex,
}

pub struct Term {
    pub id: u64,
    pub name: String,
    pub kind: Kind,
    pub cwd: PathBuf,
    pub accounts: Vec<crate::accounts::Account>,
    pub resume_codex: bool,
    pub claude_id: Option<String>,
    pub parser: vt100::Parser,
    pub alive: bool,
    /// Comando avulso da primeira execução (ex.: git clone); depois vira shell.
    pub run: Option<Vec<String>>,
    /// Variáveis extras do comando avulso.
    pub env: Vec<(String, String)>,
    /// Agente do Claude Code desta aba.
    pub agent: Option<String>,
    /// Comando que abre o Claude nesta aba (ex.: `claude-strata`); vazio é `claude`.
    pub program: String,
    /// Últimos comandos digitados: a memória de trabalho do terminal.
    pub cmds: Vec<String>,
    /// Cor da guia: 0 é sem cor.
    pub color: u8,
    /// Cofre e grupo cujos segredos entram como variáveis de ambiente.
    pub secrets: Option<(String, String)>,
    input_start: Option<(u16, u16)>,
    /// Enter já foi apertado: guardar o comando quando a quebra de linha voltar.
    capture: Option<(u16, u16)>,
    started: bool,
    pending: Vec<String>,
    master: Option<Box<dyn MasterPty + Send>>,
    writer: Option<Box<dyn Write + Send>>,
    child: Option<Box<dyn Child + Send + Sync>>,
}

fn nz(v: u16) -> NonZeroU16 {
    NonZeroU16::new(v.max(1)).unwrap()
}

fn claude_session_exists(base: &std::path::Path, id: &str) -> bool {
    let Ok(projects) = std::fs::read_dir(base.join("projects")) else { return false };
    projects.flatten().any(|p| p.path().join(format!("{id}.jsonl")).is_file())
}

impl Term {
    /// O processo só nasce no primeiro `ensure`, quando o tamanho da área é conhecido.
    pub fn new(
        id: u64,
        name: String,
        kind: Kind,
        cwd: PathBuf,
        claude_id: Option<String>,
        history: Vec<String>,
    ) -> Self {
        Term {
            id,
            name,
            kind,
            cwd,
            claude_id,
            accounts: Vec::new(),
            resume_codex: false,
            parser: vt100::Parser::new(nz(24), nz(80), SCROLLBACK),
            alive: false,
            run: None,
            env: Vec::new(),
            agent: None,
            program: String::new(),
            cmds: Vec::new(),
            color: 0,
            secrets: None,
            input_start: None,
            capture: None,
            started: false,
            pending: history,
            master: None,
            writer: None,
            child: None,
        }
    }

    /// O processo ainda não foi iniciado nenhuma vez.
    pub fn pending(&self) -> bool {
        !self.started
    }

    pub fn ensure(&mut self, rows: u16, cols: u16, tx: &Sender<Msg>) {
        if rows == 0 || cols == 0 {
            return;
        }
        let (r, c) = self.parser.screen().size();
        if (r.get(), c.get()) != (rows, cols) {
            self.parser.set_size(nz(rows), nz(cols));
            if let Some(m) = &self.master {
                let _ = m.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
            }
        }
        if !self.started {
            self.started = true;
            let old = std::mem::take(&mut self.pending);
            if !old.is_empty() {
                for l in &old {
                    self.parser.process(l.as_bytes());
                    self.parser.process(b"\r\n");
                }
                self.parser.process("\x1b[2m── sessão restaurada ──\x1b[0m\r\n".as_bytes());
            }
            if let Some(last) = self.cmds.last() {
                let from = self.cmds.len().saturating_sub(5);
                let note = format!(
                    "\x1b[2múltimos comandos: {}\r\nCtrl-A . roda de novo: {last}\x1b[0m\r\n",
                    self.cmds[from..].join(" · ")
                );
                self.parser.process(note.as_bytes());
            }
            self.spawn(tx);
        }
    }

    pub fn spawn(&mut self, tx: &Sender<Msg>) {
        match self.try_spawn(tx) {
            Ok(()) => self.alive = true,
            Err(e) => {
                self.alive = false;
                self.parser.process(format!("\r\nfalha ao iniciar: {e}\r\n").as_bytes());
            }
        }
    }

    pub fn refresh_accounts(&mut self) {
        for account in &mut self.accounts {
            let Ok(items) = crate::accounts::Account::list(account.kind) else { continue };
            if let Some(current) = items.into_iter().find(|a| a.id == account.id) {
                if self.kind == account.kind && self.name == account.label() {
                    self.name = current.label();
                }
                *account = current;
            }
        }
    }

    fn command(&mut self) -> Result<CommandBuilder, String> {
        let mut cmd = match self.kind {
            _ if self.run.is_some() => CommandBuilder::from_argv(
                self.run.take().unwrap().into_iter().map(Into::into).collect(),
            ),
            Kind::Shell => CommandBuilder::new_default_prog(),
            Kind::Codex => {
                let mut c = CommandBuilder::new("codex");
                #[cfg(unix)]
                if let (Some(exe), Some(_)) = (crate::mcp::exe(), crate::mcp::socket()) {
                    c.arg("-c");
                    c.arg(format!(
                        r#"mcp_servers.leve={{command={},args=["mcp"],env_vars=["LEVE_SOCK"]}}"#,
                        serde_json::json!(exe)
                    ));
                }
                if self.resume_codex {
                    c.arg("resume");
                }
                c
            }
            Kind::Claude => {
                let id = self
                    .claude_id
                    .get_or_insert_with(|| uuid::Uuid::new_v4().to_string())
                    .clone();
                let mut words = self.program.split_whitespace();
                let mut c = CommandBuilder::new(words.next().unwrap_or("claude"));
                for w in words {
                    c.arg(w);
                }
                let base = self.accounts.iter().find(|a| a.kind == Kind::Claude)
                    .map(|a| a.directory()).transpose()?.flatten().or_else(crate::sessions::claude_home);
                let resume = base.as_ref().is_some_and(|p| claude_session_exists(p, &id));
                c.arg(if resume { "--resume" } else { "--session-id" });
                c.arg(id);
                match self.agent.as_deref() {
                    // O assistente do leve é o Claude Code com um papel e a memória de agora.
                    Some(crate::memory::ASSISTANT) => {
                        c.arg("--append-system-prompt");
                        c.arg(crate::memory::role(&self.cwd));
                    }
                    Some(a) => {
                        c.arg("--agent");
                        c.arg(a);
                    }
                    None => {}
                }
                for d in crate::plugins::claude_dirs() {
                    c.arg("--plugin-dir");
                    c.arg(d);
                }
                // O MCP interno deixa o Claude da aba operar o próprio leve.
                #[cfg(unix)]
                if let Some(config) = crate::mcp::claude_config() {
                    c.arg("--mcp-config");
                    c.arg(config);
                }
                c
            }
        };
        let mut path = crate::plugins::bin_dirs();
        #[cfg(unix)]
        if let Some(shim) = crate::plugins::shim_dir() {
            path.insert(0, shim);
        }
        if !path.is_empty() {
            path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
            if let Ok(joined) = std::env::join_paths(path) {
                cmd.env("PATH", joined);
            }
        }
        if self.cwd.is_dir() {
            cmd.cwd(&self.cwd);
        }
        cmd.env("TERM", "xterm-256color");
        // Um `claude` digitado no terminal acha por aqui o leve que abriu a aba.
        #[cfg(unix)]
        if let Some(sock) = crate::mcp::socket() {
            cmd.env("LEVE_SOCK", sock);
        }
        for (k, v) in self.env.drain(..) {
            cmd.env(k, v);
        }
        for account in &self.accounts {
            account.apply(&mut cmd)?;
        }
        Ok(cmd)
    }

    fn try_spawn(&mut self, tx: &Sender<Msg>) -> Result<(), String> {
        let (r, c) = self.parser.screen().size();
        let size = PtySize { rows: r.get(), cols: c.get(), pixel_width: 0, pixel_height: 0 };
        let pair = native_pty_system().openpty(size).map_err(|e| e.to_string())?;
        let cmd = self.command()?;
        let child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        self.writer = Some(pair.master.take_writer().map_err(|e| e.to_string())?);
        self.master = Some(pair.master);
        self.child = Some(child);
        let (id, tx) = (self.id, tx.clone());
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if tx.send(Msg::Output(id, buf[..n].to_vec())).is_err() {
                            return;
                        }
                    }
                }
            }
            let _ = tx.send(Msg::Exited(id));
        });
        Ok(())
    }

    pub fn exited(&mut self) {
        self.cwd = self.current_cwd();
        self.alive = false;
        self.writer = None;
        self.master = None;
        // Fora do laço da tela: se o processo ainda vive, esperar aqui travaria o leve.
        if let Some(mut c) = self.child.take() {
            std::thread::spawn(move || {
                let _ = c.wait();
            });
        }
        self.parser
            .process("\r\n\x1b[2m[processo terminou: Enter reinicia]\x1b[0m\r\n".as_bytes());
    }

    pub fn write(&mut self, bytes: &[u8]) {
        if let Some(w) = &mut self.writer {
            let _ = w.write_all(bytes);
            let _ = w.flush();
        }
    }

    /// Acompanha o que é digitado para guardar o comando ao apertar Enter.
    /// O texto vem da tela, não das teclas: senha digitada sem eco nunca entra.
    pub fn note_input(&mut self, enter: bool, cancel: bool) {
        let s = self.parser.screen();
        if self.kind != Kind::Shell || s.alternate_screen() || cancel {
            self.input_start = None;
            return;
        }
        if enter {
            self.capture = self.input_start.take();
        } else {
            self.input_start.get_or_insert(s.cursor_position());
        }
    }

    /// Saída do processo. Com um Enter pendente, o comando é lido da tela no
    /// instante em que a quebra de linha chega, depois do eco do que foi digitado.
    pub fn feed(&mut self, data: &[u8]) {
        let cut = self.capture.and_then(|_| data.iter().position(|&b| b == b'\n'));
        match (self.capture, cut) {
            (Some(start), Some(i)) => {
                self.parser.process(&data[..i]);
                self.capture = None;
                self.remember(start);
                self.parser.process(&data[i..]);
            }
            _ => self.parser.process(data),
        }
    }

    fn remember(&mut self, (r0, c0): (u16, u16)) {
        let s = self.parser.screen();
        let pos = s.cursor_position();
        let cols = s.size().1.get();
        let mut text = String::new();
        for (i, row) in s.rows(0, cols).enumerate() {
            let i = i as u16;
            if i == r0 {
                text.extend(row.chars().skip(c0 as usize));
            } else if i > r0 && i <= pos.0 {
                text.push_str(&row);
            }
        }
        let text = text.trim();
        if !text.is_empty() && self.cmds.last().map(String::as_str) != Some(text) {
            self.cmds.push(text.to_owned());
            let extra = self.cmds.len().saturating_sub(50);
            self.cmds.drain(..extra);
        }
    }

    pub fn paste(&mut self, text: &str) {
        if self.parser.screen().bracketed_paste() {
            self.write(format!("\x1b[200~{text}\x1b[201~").as_bytes());
        } else {
            self.write(text.replace('\n', "\r").as_bytes());
        }
    }

    /// Evento de mouse no formato que o programa pediu; `None` se ele não pediu mouse.
    pub fn mouse(&self, kind: MouseEventKind, x: u16, y: u16) -> Option<Vec<u8>> {
        use vt100::MouseProtocolEncoding as E;
        use vt100::MouseProtocolMode as M;
        let s = self.parser.screen();
        let mode = s.mouse_protocol_mode();
        if !self.alive || matches!(mode, M::None) {
            return None;
        }
        let btn = |b: MouseButton| match b {
            MouseButton::Left => 0u8,
            MouseButton::Middle => 1,
            MouseButton::Right => 2,
        };
        let motion = matches!(mode, M::ButtonMotion | M::AnyMotion);
        let (code, release) = match kind {
            MouseEventKind::Down(b) => (btn(b), false),
            MouseEventKind::Up(b) if !matches!(mode, M::Press) => (btn(b), true),
            MouseEventKind::Drag(b) if motion => (btn(b) + 32, false),
            MouseEventKind::Moved if matches!(mode, M::AnyMotion) => (35, false),
            MouseEventKind::ScrollUp => (64, false),
            MouseEventKind::ScrollDown => (65, false),
            _ => return Some(Vec::new()),
        };
        Some(match s.mouse_protocol_encoding() {
            E::Sgr => format!("\x1b[<{code};{};{}{}", x + 1, y + 1, if release { 'm' } else { 'M' })
                .into_bytes(),
            _ => {
                let c = if release { 3 } else { code };
                vec![0x1b, b'[', b'M', 32 + c, (x + 33).min(255) as u8, (y + 33).min(255) as u8]
            }
        })
    }

    pub fn scroll(&mut self, delta: isize) {
        let s = self.parser.screen_mut();
        let cur = s.scrollback() as isize;
        s.set_scrollback((cur + delta).max(0) as usize);
    }

    pub fn current_cwd(&self) -> PathBuf {
        #[cfg(target_os = "linux")]
        if let Some(pid) = self.child.as_ref().and_then(|c| c.process_id()) {
            if let Ok(p) = std::fs::read_link(format!("/proc/{pid}/cwd")) {
                return p;
            }
        }
        self.cwd.clone()
    }

    /// Texto do terminal (rolagem + tela) para guardar no estado.
    pub fn history(&mut self) -> Vec<String> {
        if !self.started {
            return self.pending.clone();
        }
        if self.kind != Kind::Shell {
            return Vec::new(); // o próprio assistente redesenha a conversa
        }
        let s = self.parser.screen_mut();
        let (rows, cols) = s.size();
        let (rows, cols) = (rows.get() as usize, cols.get());
        let keep = s.scrollback();
        let total = s.scrollback_len();
        let mut out: Vec<String> = Vec::new();
        let mut off = total;
        loop {
            s.set_scrollback(off);
            let start = total - off;
            let dup = out.len() - start;
            out.extend(s.rows(0, cols).skip(dup));
            if off == 0 {
                break;
            }
            off = off.saturating_sub(rows);
        }
        s.set_scrollback(keep);
        while out.last().is_some_and(|l| l.trim().is_empty()) {
            out.pop();
        }
        let cut = out.len().saturating_sub(SAVED_LINES);
        out.split_off(cut)
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
        }
    }
}

pub fn encode_key(k: &KeyEvent, app_cursor: bool) -> Vec<u8> {
    let alt = k.modifiers.contains(KeyModifiers::ALT);
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    let shift = k.modifiers.contains(KeyModifiers::SHIFT);
    let m = 1 + shift as u8 + 2 * alt as u8 + 4 * ctrl as u8;
    let mut out = Vec::new();
    let csi = |letter: char| -> Vec<u8> {
        if m > 1 {
            format!("\x1b[1;{m}{letter}").into_bytes()
        } else if app_cursor {
            format!("\x1bO{letter}").into_bytes()
        } else {
            format!("\x1b[{letter}").into_bytes()
        }
    };
    let tilde = |n: u8| -> Vec<u8> {
        if m > 1 {
            format!("\x1b[{n};{m}~").into_bytes()
        } else {
            format!("\x1b[{n}~").into_bytes()
        }
    };
    match k.code {
        KeyCode::Char(c) => {
            if alt {
                out.push(0x1b);
            }
            let ctl = match c {
                _ if !ctrl => None,
                '@' | ' ' => Some(0),
                'a'..='z' => Some(c as u8 - b'a' + 1),
                'A'..='Z' => Some(c as u8 - b'A' + 1),
                '[' | '3' => Some(27),
                '\\' | '4' => Some(28),
                ']' | '5' => Some(29),
                '^' | '6' => Some(30),
                '_' | '7' | '/' => Some(31),
                '8' | '?' => Some(127),
                _ => None,
            };
            match ctl {
                Some(b) => out.push(b),
                None => out.extend(c.to_string().as_bytes()),
            }
        }
        KeyCode::Enter => {
            if alt {
                out.push(0x1b);
            }
            out.push(b'\r');
        }
        KeyCode::Tab => out.push(b'\t'),
        KeyCode::BackTab => out.extend(b"\x1b[Z"),
        KeyCode::Backspace => {
            if alt {
                out.push(0x1b);
            }
            out.push(if ctrl { 0x08 } else { 0x7f });
        }
        KeyCode::Esc => out.push(0x1b),
        KeyCode::Up => out = csi('A'),
        KeyCode::Down => out = csi('B'),
        KeyCode::Right => out = csi('C'),
        KeyCode::Left => out = csi('D'),
        KeyCode::Home => out = csi('H'),
        KeyCode::End => out = csi('F'),
        KeyCode::Insert => out = tilde(2),
        KeyCode::Delete => out = tilde(3),
        KeyCode::PageUp => out = tilde(5),
        KeyCode::PageDown => out = tilde(6),
        KeyCode::F(n @ 1..=4) => out.extend([0x1b, b'O', b'P' + n - 1]),
        KeyCode::F(n @ 5..=12) => {
            out = tilde([15, 17, 18, 19, 20, 21, 23, 24][n as usize - 5]);
        }
        _ => {}
    }
    out
}
