mod auto;
mod editor;
mod img;
#[cfg(feature = "janela")]
mod janela;
mod md;
mod plugins;
mod skills;
mod state;
mod syntax;
mod term;
mod tree;

use std::collections::HashMap;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::crossterm::execute;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use ratatui::{DefaultTerminal, Frame};

use auto::{Agent, Routine};
use editor::Doc;
use img::Img;
use plugins::{ExtCommand, Plugin};
use skills::{Skill, Status};
use state::{State, TabState};
use syntax::Lang;
use term::{encode_key, Kind, Msg, Term};
use tree::Tree;

const AUTOSAVE: Duration = Duration::from_secs(5);

const HELP: &str = "\
leve: editor de terminal

Ctrl-A é a tecla de comando. Depois dela:
  t  novo terminal             c  novo Claude Code
  r  renomear a guia           x  fechar a aba (ou clique no ×)
  f  trocar a cor da guia do terminal
  n p  trocar de aba           1-9  ir para a aba
  e  alternar árvore/aba       b  mostrar/esconder a árvore
  w  trocar de workspace (pasta do projeto)
  s  biblioteca de skills      g  plugins e extensões
  a  agentes                   o  rotinas
  k  comandos das extensões    v  Markdown: ler/editar
  .  rodar de novo o último comando do terminal
  m  memória: o Claude resume onde você parou
  [  rolar o terminal          ?  ajuda e versão (sobre)
  q  sair (tudo fica salvo)    Ctrl-A  manda Ctrl-A ao terminal

Árvore:   setas movem · Enter abre · ← fecha a pasta
          n novo arquivo · F2 renomeia · Delete apaga
          a manda o arquivo ao Claude · r atualiza
Arquivo:  Ctrl-S salva · Ctrl-F busca (Enter vazio repete)
Mouse:    clique em aba, arquivo, pasta, lista e no texto · roda rola
          × fecha a aba · + abre terminal
          na guia: botão direito renomeia · roda troca a cor
Janela:   arrastar seleciona e copia · Ctrl-Shift-V cola (no arquivo, Ctrl-V)
          Ctrl + e Ctrl - mudam o tamanho da letra

Abrindo de novo na mesma pasta, as abas, os nomes, o texto e os
comandos dos terminais e as conversas do Claude voltam, mesmo
depois de desligar.
";

/// Cores que uma guia de terminal pode ter (Ctrl-A f passa por elas).
const TAB_COLORS: [Color; 6] =
    [Color::Red, Color::Green, Color::Yellow, Color::Blue, Color::Magenta, Color::Cyan];

const LEADER_HINT: &str = " w workspace · t term · c claude · a agentes · o rotinas · s skills · g plugins · k comandos · r renomear · x fechar · ? todas";

enum Tab {
    Term(Term),
    File(Doc),
    Image(Img),
}

#[derive(PartialEq)]
enum Focus {
    Tree,
    Main,
}

enum Prompt {
    Rename,
    Find,
    NewSkill,
    AddPlugin,
    NewAgent,
    NewRoutine,
    OpenPath,
    NewFile,
    RenameFile,
}

enum Mode {
    Normal,
    Leader,
    Scroll,
    Prompt(Prompt, String),
    Skills(Vec<Skill>, usize),
    Plugins(Vec<Plugin>, usize),
    Agents(Vec<Agent>, usize),
    Routines(Vec<Routine>, usize),
    Commands(Vec<ExtCommand>, usize),
    Workspaces(Vec<PathBuf>, usize),
    Help,
}

struct App {
    root: PathBuf,
    tree: Tree,
    tabs: Vec<Tab>,
    active: usize,
    focus: Focus,
    sidebar: bool,
    mode: Mode,
    msg: String,
    confirm: Option<char>,
    next_id: u64,
    tx: Sender<Msg>,
    dirty: bool,
    quit: bool,
    last_find: String,
    page: usize,
    langs: Vec<Lang>,
    /// Tamanho da área principal, para iniciar terminal que nasce fora da vista.
    main_size: (u16, u16),
    /// Última execução de cada rotina agendada.
    ran: HashMap<String, Instant>,
    last_tick: Instant,
    /// Pasta para a qual trocar no próximo giro do laço.
    switch: Option<PathBuf>,
    /// Onde cada coisa foi desenhada, para o mouse saber o que foi clicado.
    tab_hits: Vec<(u16, u16, usize)>,
    plus_hit: (u16, u16),
    close_hit: (u16, u16),
    side: Rect,
    main: Rect,
    list_hit: Option<(Rect, usize)>,
    cursor: Option<(u16, u16)>,
    /// Arquivo que espera o segundo Delete para ser apagado.
    del: Option<PathBuf>,
}

/// Move a seleção de uma lista; devolve falso se a tecla não é de navegação.
fn nav(k: &KeyEvent, len: usize, sel: &mut usize) -> bool {
    match k.code {
        KeyCode::Up | KeyCode::Char('k') => *sel = sel.saturating_sub(1),
        KeyCode::Down | KeyCode::Char('j') => *sel = (*sel + 1).min(len.saturating_sub(1)),
        _ => return false,
    }
    true
}

impl App {
    fn new(root: PathBuf, tx: Sender<Msg>) -> Self {
        let st = state::load(&root);
        let mut app = App {
            tree: Tree::new(root.clone(), st.expanded.into_iter().collect()),
            root,
            tabs: Vec::new(),
            active: 0,
            focus: Focus::Tree,
            sidebar: !st.sidebar_hidden,
            mode: Mode::Normal,
            msg: String::new(),
            confirm: None,
            next_id: 1,
            tx,
            dirty: false,
            quit: false,
            last_find: String::new(),
            page: 10,
            langs: syntax::load(),
            main_size: (24, 80),
            ran: HashMap::new(),
            last_tick: Instant::now(),
            switch: None,
            tab_hits: Vec::new(),
            plus_hit: (0, 0),
            close_hit: (0, 0),
            side: Rect::default(),
            main: Rect::default(),
            list_hit: None,
            cursor: None,
            del: None,
        };
        for t in st.tabs {
            match t {
                TabState::Term { name, kind, cwd, claude_id, history, agent, cmds, color } => {
                    let id = app.id();
                    let mut t = Term::new(id, name, kind, cwd, claude_id, history);
                    t.agent = agent;
                    t.cmds = cmds;
                    t.color = color;
                    app.tabs.push(Tab::Term(t));
                }
                TabState::File { path, cy } => {
                    if let Ok(mut tab) = app.load(path, false) {
                        if let Tab::File(d) = &mut tab {
                            d.cy = cy.min(d.lines.len() - 1);
                        }
                        app.tabs.push(tab);
                    }
                }
            }
        }
        app.active = st.active.min(app.tabs.len().saturating_sub(1));
        if !app.tabs.is_empty() {
            app.focus = Focus::Main;
        }
        app
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn snapshot(&mut self) -> State {
        let tabs = self
            .tabs
            .iter_mut()
            .map(|t| match t {
                Tab::Term(t) => TabState::Term {
                    name: t.name.clone(),
                    kind: t.kind,
                    cwd: t.current_cwd(),
                    claude_id: t.claude_id.clone(),
                    history: t.history(),
                    agent: t.agent.clone(),
                    cmds: t.cmds.clone(),
                    color: t.color,
                },
                Tab::File(d) => TabState::File { path: d.path.clone(), cy: d.cy },
                Tab::Image(i) => TabState::File { path: i.path.clone(), cy: 0 },
            })
            .collect();
        State {
            tabs,
            active: self.active,
            expanded: self.tree.expanded.iter().cloned().collect(),
            sidebar_hidden: !self.sidebar,
            root: self.root.clone(),
        }
    }

    fn save(&mut self) {
        let st = self.snapshot();
        if let Err(e) = state::save(&self.root, &st) {
            self.msg = format!("não consegui salvar o estado: {e}");
        }
        self.dirty = false;
    }

    fn push_tab(&mut self, tab: Tab) {
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        self.focus = Focus::Main;
    }

    fn new_term(&mut self, kind: Kind, agent: Option<String>) {
        let n = self.tabs.iter().filter(|t| matches!(t, Tab::Term(x) if x.kind == kind)).count();
        let name = match (&agent, kind) {
            (Some(a), _) => a.clone(),
            (None, Kind::Claude) => format!("claude {}", n + 1),
            (None, Kind::Shell) => format!("term {}", n + 1),
        };
        let id = self.id();
        let mut t = Term::new(id, name, kind, self.root.clone(), None, Vec::new());
        t.agent = agent;
        self.push_tab(Tab::Term(t));
    }

    /// Terminal que roda um comando avulso, à vista, para senha e erro aparecerem.
    fn cmd_term(&mut self, name: String, argv: Vec<String>, cwd: PathBuf) -> Term {
        let id = self.id();
        let mut t = Term::new(id, name, Kind::Shell, cwd, None, Vec::new());
        t.run = Some(argv).filter(|a| !a.is_empty());
        t
    }

    fn run_in_term(&mut self, name: String, argv: Vec<String>, cwd: PathBuf) {
        let t = self.cmd_term(name, argv, cwd);
        self.push_tab(Tab::Term(t));
    }

    fn load(&self, path: PathBuf, edit: bool) -> Result<Tab, String> {
        if img::is_image(&path) {
            return Img::open(path).map(Tab::Image);
        }
        let mut d = Doc::open(path, &self.langs)?;
        d.preview = d.is_markdown() && !edit;
        Ok(Tab::File(d))
    }

    /// Abre o arquivo numa aba; `edit` abre Markdown como texto em vez de formatado.
    fn open_file(&mut self, path: PathBuf, edit: bool) {
        let found = self.tabs.iter().position(|t| match t {
            Tab::File(d) => d.path == path,
            Tab::Image(i) => i.path == path,
            Tab::Term(_) => false,
        });
        match found {
            Some(i) => {
                self.active = i;
                if let (true, Tab::File(d)) = (edit, &mut self.tabs[i]) {
                    d.preview = false;
                }
                self.focus = Focus::Main;
            }
            None => match self.load(path, edit) {
                Ok(tab) => self.push_tab(tab),
                Err(e) => self.msg = format!("não abri: {e}"),
            },
        }
    }

    fn unsaved(&self) -> bool {
        self.tabs.iter().any(|t| matches!(t, Tab::File(d) if d.dirty))
    }

    fn send_to_claude(&mut self, path: &Path) {
        let rel = path.strip_prefix(&self.root).unwrap_or(path).to_string_lossy().into_owned();
        let is_claude = |t: &Tab| matches!(t, Tab::Term(x) if x.kind == Kind::Claude && x.alive);
        let target = if self.tabs.get(self.active).is_some_and(is_claude) {
            Some(self.active)
        } else {
            self.tabs.iter().rposition(is_claude)
        };
        match target {
            Some(i) => {
                if let Tab::Term(t) = &mut self.tabs[i] {
                    t.write(format!("@{rel} ").as_bytes());
                }
                self.active = i;
                self.focus = Focus::Main;
            }
            None => self.msg = "nenhum Claude aberto: Ctrl-A c abre um".into(),
        }
    }

    /// Roda a rotina numa aba própria; agendada não rouba o foco e não empilha.
    fn run_routine(&mut self, r: &Routine, scheduled: bool) {
        if r.command.is_none() && r.prompt.is_empty() {
            self.msg = format!("a rotina {} está vazia", r.name);
            return;
        }
        let name = format!("rotina {}", r.name);
        let found = self.tabs.iter().position(|t| matches!(t, Tab::Term(x) if x.name == name));
        if let Some(i) = found {
            if matches!(&self.tabs[i], Tab::Term(x) if x.alive) {
                if !scheduled {
                    self.active = i;
                    self.focus = Focus::Main;
                    self.msg = "essa rotina ainda está rodando".into();
                }
                return;
            }
        }
        let mut t = self.cmd_term(name, r.argv(scheduled), self.root.clone());
        if scheduled {
            t.ensure(self.main_size.0, self.main_size.1, &self.tx);
        }
        match found {
            Some(i) => self.tabs[i] = Tab::Term(t),
            None => self.tabs.push(Tab::Term(t)),
        }
        if !scheduled {
            self.active = found.unwrap_or(self.tabs.len() - 1);
            self.focus = Focus::Main;
        }
    }

    /// Dispara as rotinas agendadas cujo intervalo venceu.
    fn tick(&mut self) {
        if self.last_tick.elapsed() < AUTOSAVE {
            return;
        }
        self.last_tick = Instant::now();
        for r in auto::routines(&self.root) {
            let Some(every) = r.every else { continue };
            let last = self.ran.entry(r.name.clone()).or_insert_with(Instant::now);
            if last.elapsed() >= Duration::from_secs(every) {
                *last = Instant::now();
                self.run_routine(&r, true);
                self.dirty = true;
            }
        }
    }

    fn run_command(&mut self, c: &ExtCommand) {
        let file = match self.tabs.get(self.active) {
            Some(Tab::File(d)) => Some(d.path.clone()),
            Some(Tab::Image(i)) => Some(i.path.clone()),
            _ => self.tree.selected().map(|n| n.path.clone()),
        };
        let argv = ["sh", "-c", c.run.as_str()].map(String::from).to_vec();
        let mut t = self.cmd_term(c.title.clone(), argv, self.root.clone());
        t.env = vec![
            ("LEVE_ROOT".into(), self.root.to_string_lossy().into_owned()),
            ("LEVE_FILE".into(), file.map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()),
            ("LEVE_EXT_DIR".into(), c.dir.to_string_lossy().into_owned()),
        ];
        self.push_tab(Tab::Term(t));
    }

    /// Pede ao Claude um resumo de onde o trabalho parou, a partir dos terminais.
    fn recall(&mut self) {
        let mut notes = String::new();
        for t in self.tabs.iter_mut() {
            let Tab::Term(t) = t else { continue };
            if t.kind != Kind::Shell {
                continue;
            }
            let hist = t.history();
            if t.cmds.is_empty() && hist.is_empty() {
                continue;
            }
            let tail = &hist[hist.len().saturating_sub(15)..];
            let from = t.cmds.len().saturating_sub(10);
            notes.push_str(&format!(
                "\n## Terminal \"{}\" (pasta {})\nÚltimos comandos:\n{}\nFim da saída:\n{}\n",
                t.name,
                t.current_cwd().display(),
                t.cmds[from..].join("\n"),
                tail.join("\n"),
            ));
        }
        if notes.is_empty() {
            self.msg = "ainda não há terminal com histórico para resumir".into();
            return;
        }
        let prompt = format!(
            "Resuma em poucas linhas, em português, o que eu estava fazendo neste projeto e sugira o próximo passo. Baseie-se só no que está abaixo.\n{notes}"
        );
        self.run_in_term("memória".into(), vec!["claude".into(), prompt], self.root.clone());
    }

    fn on_msg(&mut self, msg: Msg) {
        self.dirty = true;
        match msg {
            Msg::Input(Event::Key(k)) if k.kind != KeyEventKind::Release => self.on_key(k),
            Msg::Input(Event::Paste(s)) => self.on_paste(&s),
            Msg::Input(Event::Mouse(m)) => self.on_mouse(m),
            Msg::Input(_) => {}
            Msg::Output(id, data) => {
                if let Some(t) = self.term_by_id(id) {
                    t.feed(&data);
                }
            }
            Msg::Exited(id) => {
                if let Some(t) = self.term_by_id(id) {
                    t.exited();
                }
            }
        }
    }

    fn term_by_id(&mut self, id: u64) -> Option<&mut Term> {
        self.tabs.iter_mut().find_map(|t| match t {
            Tab::Term(t) if t.id == id => Some(t),
            _ => None,
        })
    }

    fn active_term(&mut self) -> Option<&mut Term> {
        match self.tabs.get_mut(self.active) {
            Some(Tab::Term(t)) => Some(t),
            _ => None,
        }
    }

    fn on_mouse(&mut self, m: MouseEvent) {
        let (x, y) = (m.column, m.row);
        let inside = |r: Rect| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height;
        let left = m.kind == MouseEventKind::Down(MouseButton::Left);
        let wheel: isize = match m.kind {
            MouseEventKind::ScrollUp => 1,
            MouseEventKind::ScrollDown => -1,
            _ => 0,
        };
        // Janela de lista aberta: clicar numa linha é escolher; fora dela, fechar.
        let list = match &mut self.mode {
            Mode::Help => {
                if left {
                    self.mode = Mode::Normal;
                }
                return;
            }
            Mode::Prompt(..) => return,
            Mode::Skills(v, s) => Some((v.len(), s)),
            Mode::Plugins(v, s) => Some((v.len(), s)),
            Mode::Agents(v, s) => Some((v.len(), s)),
            Mode::Routines(v, s) => Some((v.len(), s)),
            Mode::Commands(v, s) => Some((v.len(), s)),
            Mode::Workspaces(v, s) => Some((v.len(), s)),
            Mode::Normal | Mode::Leader | Mode::Scroll => None,
        };
        if let Some((len, sel)) = list {
            let key = if wheel != 0 {
                if wheel > 0 { KeyCode::Up } else { KeyCode::Down }
            } else if !left {
                return;
            } else {
                match self.list_hit {
                    Some((r, top)) if inside(r) => {
                        let row = top + (y - r.y) as usize;
                        if row >= len {
                            return;
                        }
                        *sel = row;
                        KeyCode::Enter
                    }
                    _ => KeyCode::Esc,
                }
            };
            self.on_key(KeyEvent::new(key, KeyModifiers::NONE));
            return;
        }
        if matches!(self.mode, Mode::Leader) {
            self.mode = Mode::Normal;
        }
        if y == 0 {
            let middle = m.kind == MouseEventKind::Down(MouseButton::Middle);
            if let Some(&(_, _, i)) = self.tab_hits.iter().find(|h| x >= h.0 && x < h.1) {
                let close = left && i == self.active && x >= self.close_hit.0 && x < self.close_hit.1;
                if left || middle {
                    self.active = i;
                    self.focus = Focus::Main;
                }
                // Botão direito renomeia a guia; a roda troca a cor dela.
                if m.kind == MouseEventKind::Down(MouseButton::Right) || wheel != 0 {
                    self.active = i;
                    self.focus = Focus::Main;
                    let key = if wheel != 0 { 'f' } else { 'r' };
                    self.leader(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE));
                }
                if middle || close {
                    self.leader(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
                }
            } else if left && x >= self.plus_hit.0 && x < self.plus_hit.1 {
                self.new_term(Kind::Shell, None);
            }
            return;
        }
        if inside(self.side) {
            if wheel != 0 {
                self.tree.step(-wheel * 3);
            } else if left {
                let i = self.tree.top + (y - self.side.y) as usize;
                if i < self.tree.nodes.len() {
                    self.tree.sel = i;
                    self.focus = Focus::Tree;
                    if let Some(p) = self.tree.activate() {
                        self.open_file(p, false);
                    }
                }
            }
            return;
        }
        if !inside(self.main) {
            return;
        }
        let (cx, cy) = (x - self.main.x, y - self.main.y);
        if left && !self.tabs.is_empty() {
            self.focus = Focus::Main;
        }
        let page = self.page;
        match self.tabs.get_mut(self.active) {
            Some(Tab::File(d)) => {
                if wheel != 0 {
                    d.wheel(wheel * 3, page);
                } else if left {
                    d.click(cx, cy);
                }
            }
            Some(Tab::Term(t)) => {
                // Programa que pediu o mouse (vim, htop...) recebe o evento.
                if let Some(bytes) = t.mouse(m.kind, cx, cy) {
                    t.write(&bytes);
                } else if wheel != 0 && t.parser.screen().alternate_screen() {
                    t.write(if wheel > 0 { b"\x1b[A\x1b[A\x1b[A" } else { b"\x1b[B\x1b[B\x1b[B" });
                } else if wheel != 0 {
                    t.scroll(wheel * 3);
                    let rolled = t.parser.screen().scrollback() > 0;
                    self.mode = if rolled { Mode::Scroll } else { Mode::Normal };
                }
            }
            _ => {}
        }
    }

    fn on_paste(&mut self, s: &str) {
        match &mut self.mode {
            Mode::Prompt(_, buf) => buf.push_str(s.lines().next().unwrap_or("")),
            Mode::Normal if self.focus == Focus::Main => match self.tabs.get_mut(self.active) {
                Some(Tab::Term(t)) => {
                    t.note_input(false, false);
                    t.paste(s);
                }
                Some(Tab::File(d)) => d.insert_str(s),
                _ => {}
            },
            _ => {}
        }
    }

    fn on_key(&mut self, k: KeyEvent) {
        self.msg.clear();
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match std::mem::replace(&mut self.mode, Mode::Normal) {
            Mode::Help => {}
            Mode::Prompt(kind, mut buf) => match k.code {
                KeyCode::Esc => {}
                KeyCode::Enter => self.commit(kind, buf),
                KeyCode::Backspace => {
                    buf.pop();
                    self.mode = Mode::Prompt(kind, buf);
                }
                KeyCode::Char(c) if !ctrl => {
                    buf.push(c);
                    self.mode = Mode::Prompt(kind, buf);
                }
                _ => self.mode = Mode::Prompt(kind, buf),
            },
            Mode::Skills(items, sel) => self.skills_key(k, items, sel),
            Mode::Plugins(items, sel) => self.plugins_key(k, items, sel),
            Mode::Agents(items, sel) => self.agents_key(k, items, sel),
            Mode::Routines(items, sel) => self.routines_key(k, items, sel),
            Mode::Commands(items, sel) => self.commands_key(k, items, sel),
            Mode::Workspaces(items, sel) => self.workspaces_key(k, items, sel),
            Mode::Scroll => self.scroll_key(k),
            Mode::Leader => self.leader(k),
            Mode::Normal => {
                if k.code == KeyCode::Char('a') && k.modifiers == KeyModifiers::CONTROL {
                    self.mode = Mode::Leader;
                    return;
                }
                self.confirm = None;
                match self.focus {
                    Focus::Tree => self.tree_key(k),
                    Focus::Main => self.main_key(k),
                }
            }
        }
    }

    fn leader(&mut self, k: KeyEvent) {
        let prev = self.confirm.take();
        let n = self.tabs.len();
        match k.code {
            KeyCode::Char('a') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                if let Some(t) = self.active_term() {
                    t.write(&[1]);
                }
            }
            KeyCode::Char('t') => self.new_term(Kind::Shell, None),
            KeyCode::Char('c') => self.new_term(Kind::Claude, None),
            KeyCode::Char('r') => match self.active_term() {
                Some(t) => self.mode = Mode::Prompt(Prompt::Rename, t.name.clone()),
                None => self.msg = "renomear vale para terminal".into(),
            },
            KeyCode::Char('x') if n > 0 => {
                let dirty = matches!(&self.tabs[self.active], Tab::File(d) if d.dirty);
                if dirty && prev != Some('x') {
                    self.confirm = Some('x');
                    self.msg = "arquivo não salvo: Ctrl-A x de novo fecha sem salvar".into();
                } else {
                    self.tabs.remove(self.active);
                    self.active = self.active.min(self.tabs.len().saturating_sub(1));
                    if self.tabs.is_empty() {
                        self.focus = Focus::Tree;
                        self.sidebar = true;
                    }
                }
            }
            KeyCode::Char('n') | KeyCode::Right if n > 0 => self.active = (self.active + 1) % n,
            KeyCode::Char('p') | KeyCode::Left if n > 0 => self.active = (self.active + n - 1) % n,
            KeyCode::Char(c @ '1'..='9') => {
                let i = c as usize - '1' as usize;
                if i < n {
                    self.active = i;
                    self.focus = Focus::Main;
                }
            }
            KeyCode::Char('e') => {
                if self.focus == Focus::Main || n == 0 {
                    self.focus = Focus::Tree;
                    self.sidebar = true;
                    self.tree.rebuild();
                } else {
                    self.focus = Focus::Main;
                }
            }
            KeyCode::Char('b') => {
                self.sidebar = !self.sidebar;
                if !self.sidebar && n > 0 {
                    self.focus = Focus::Main;
                }
            }
            KeyCode::Char('s') => self.mode = Mode::Skills(skills::list(&self.root), 0),
            KeyCode::Char('g') => self.mode = Mode::Plugins(plugins::list(), 0),
            KeyCode::Char('a') => self.mode = Mode::Agents(auto::agents(&self.root), 0),
            KeyCode::Char('o') => self.mode = Mode::Routines(auto::routines(&self.root), 0),
            KeyCode::Char('k') => self.mode = Mode::Commands(plugins::commands(), 0),
            KeyCode::Char('w') => self.mode = Mode::Workspaces(state::workspaces(), 0),
            KeyCode::Char('v') => match self.tabs.get_mut(self.active) {
                Some(Tab::File(d)) if d.is_markdown() => d.preview = !d.preview,
                _ => self.msg = "ler/editar vale para arquivo Markdown".into(),
            },
            KeyCode::Char('.') => match self.active_term() {
                Some(t) if t.alive && !t.cmds.is_empty() => {
                    let cmd = format!("{}\r", t.cmds.last().unwrap());
                    t.write(cmd.as_bytes());
                }
                _ => self.msg = "este terminal ainda não tem comando guardado".into(),
            },
            KeyCode::Char('f') => match self.active_term() {
                Some(t) => t.color = (t.color + 1) % (TAB_COLORS.len() as u8 + 1),
                None => self.msg = "cor vale para guia de terminal".into(),
            },
            KeyCode::Char('m') => self.recall(),
            KeyCode::Char('[') | KeyCode::PageUp => self.enter_scroll(),
            KeyCode::Char('?') => self.mode = Mode::Help,
            KeyCode::Char('q') => {
                if self.unsaved() && prev != Some('q') {
                    self.confirm = Some('q');
                    self.msg = "há arquivo não salvo: Ctrl-A q de novo sai sem salvar".into();
                } else {
                    self.quit = true;
                }
            }
            _ => {}
        }
    }

    fn enter_scroll(&mut self) {
        let half = (self.page / 2).max(1) as isize;
        if let Some(t) = self.active_term() {
            t.scroll(half);
            self.mode = Mode::Scroll;
        }
    }

    fn scroll_key(&mut self, k: KeyEvent) {
        let half = (self.page / 2).max(1) as isize;
        let Some(t) = self.active_term() else { return };
        let delta = match k.code {
            KeyCode::Up | KeyCode::Char('k') => 1,
            KeyCode::Down | KeyCode::Char('j') => -1,
            KeyCode::PageUp | KeyCode::Char('u') => half,
            KeyCode::PageDown | KeyCode::Char('d') => -half,
            KeyCode::Char('g') => 1_000_000,
            _ => {
                t.parser.screen_mut().set_scrollback(0);
                return;
            }
        };
        t.scroll(delta);
        self.mode = Mode::Scroll;
    }

    fn tree_key(&mut self, k: KeyEvent) {
        let pending = self.del.take();
        let sel = self.tree.selected().map(|n| (n.path.clone(), n.is_dir, n.name.clone()));
        match k.code {
            KeyCode::Delete => {
                let Some((path, is_dir, name)) = sel else { return };
                if pending.as_ref() != Some(&path) {
                    let what = if is_dir { "a pasta e tudo dentro dela" } else { "o arquivo" };
                    self.msg = format!("apagar {what} \"{name}\"? Delete de novo confirma (não vai para a lixeira)");
                    self.del = Some(path);
                    return;
                }
                let res = if is_dir { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
                match res {
                    Ok(()) => {
                        self.tabs.retain(|t| match t {
                            Tab::File(d) => !d.path.starts_with(&path),
                            Tab::Image(i) => !i.path.starts_with(&path),
                            Tab::Term(_) => true,
                        });
                        self.active = self.active.min(self.tabs.len().saturating_sub(1));
                        self.msg = format!("{name} apagado");
                    }
                    Err(e) => self.msg = format!("não apaguei: {e}"),
                }
                self.tree.rebuild();
            }
            KeyCode::F(2) => {
                if let Some((_, _, name)) = sel {
                    self.mode = Mode::Prompt(Prompt::RenameFile, name);
                }
            }
            KeyCode::Char('n') => self.mode = Mode::Prompt(Prompt::NewFile, String::new()),
            KeyCode::Up | KeyCode::Char('k') => self.tree.step(-1),
            KeyCode::Down | KeyCode::Char('j') => self.tree.step(1),
            KeyCode::PageUp => self.tree.step(-(self.page as isize)),
            KeyCode::PageDown => self.tree.step(self.page as isize),
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                if let Some(p) = self.tree.activate() {
                    self.open_file(p, false);
                }
            }
            KeyCode::Left | KeyCode::Char('h') => self.tree.collapse(),
            KeyCode::Char('r') => self.tree.rebuild(),
            KeyCode::Char('a') => {
                if let Some(p) = self.tree.selected().map(|n| n.path.clone()) {
                    self.send_to_claude(&p);
                }
            }
            KeyCode::Tab if !self.tabs.is_empty() => self.focus = Focus::Main,
            _ => {}
        }
    }

    fn main_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match self.tabs.get_mut(self.active) {
            None | Some(Tab::Image(_)) => {}
            Some(Tab::Term(t)) => {
                if k.code == KeyCode::PageUp && k.modifiers.contains(KeyModifiers::SHIFT) {
                    self.enter_scroll();
                } else if !t.alive {
                    if k.code == KeyCode::Enter {
                        t.spawn(&self.tx);
                    }
                } else {
                    t.parser.screen_mut().set_scrollback(0);
                    let cancel = ctrl && matches!(k.code, KeyCode::Char('c' | 'u' | 'd'));
                    t.note_input(k.code == KeyCode::Enter, cancel);
                    let bytes = encode_key(&k, t.parser.screen().application_cursor());
                    t.write(&bytes);
                }
            }
            Some(Tab::File(d)) => match k.code {
                KeyCode::Char('s') if ctrl => {
                    self.msg = match d.save() {
                        Ok(()) => "salvo".into(),
                        Err(e) => format!("não salvei: {e}"),
                    }
                }
                KeyCode::Char('f') if ctrl => self.mode = Mode::Prompt(Prompt::Find, String::new()),
                _ => d.key(&k, self.page),
            },
        }
    }

    fn commit(&mut self, kind: Prompt, buf: String) {
        let made = match kind {
            Prompt::Rename => {
                let name = buf.trim().to_owned();
                if let (false, Some(t)) = (name.is_empty(), self.active_term()) {
                    t.name = name;
                }
                return;
            }
            Prompt::Find => {
                if !buf.is_empty() {
                    self.last_find = buf;
                }
                if let Some(Tab::File(d)) = self.tabs.get_mut(self.active) {
                    if !d.find(&self.last_find) {
                        self.msg = "não encontrado".into();
                    }
                }
                return;
            }
            Prompt::AddPlugin => {
                match plugins::clone_cmd(&buf) {
                    Ok((name, argv, cwd)) => self.run_in_term(format!("clone {name}"), argv, cwd),
                    Err(e) => self.msg = e,
                }
                return;
            }
            Prompt::OpenPath => {
                self.go_to(buf.trim());
                return;
            }
            Prompt::NewFile | Prompt::RenameFile => {
                let name = buf.trim();
                let sel = self.tree.selected().map(|n| (n.path.clone(), n.is_dir));
                if name.is_empty() || name.split('/').any(|p| p == "..") {
                    self.msg = "nome inválido".into();
                    return;
                }
                if matches!(kind, Prompt::RenameFile) {
                    let Some((old, _)) = sel else { return };
                    let new = old.with_file_name(name);
                    let res = if new.exists() {
                        Err("já existe um com esse nome".to_owned())
                    } else {
                        std::fs::rename(&old, &new).map_err(|e| e.to_string())
                    };
                    match res {
                        Ok(()) => {
                            // Abas abertas passam a apontar para o nome novo.
                            for t in &mut self.tabs {
                                let p = match t {
                                    Tab::File(d) => &mut d.path,
                                    Tab::Image(i) => &mut i.path,
                                    Tab::Term(_) => continue,
                                };
                                if let Ok(rest) = p.strip_prefix(&old) {
                                    *p = if rest.as_os_str().is_empty() { new.clone() } else { new.join(rest) };
                                }
                            }
                        }
                        Err(e) => self.msg = format!("não renomeei: {e}"),
                    }
                    self.tree.rebuild();
                    return;
                }
                // Novo: dentro da pasta selecionada, ou ao lado do arquivo selecionado.
                let dir = match sel {
                    Some((p, true)) => p,
                    Some((p, false)) => p.parent().map(Path::to_path_buf).unwrap_or(self.root.clone()),
                    None => self.root.clone(),
                };
                let path = dir.join(name);
                if name.ends_with('/') {
                    if let Err(e) = std::fs::create_dir_all(&path) {
                        self.msg = format!("não criei: {e}");
                    }
                    self.tree.rebuild();
                    return;
                }
                path.parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|()| std::fs::File::create_new(&path).map(|_| path))
                    .map_err(|e| format!("não criei: {e}"))
            }
            Prompt::NewSkill => skills::create(buf.trim()),
            Prompt::NewAgent => auto::create_agent(&self.root, buf.trim()),
            Prompt::NewRoutine => auto::create_routine(&self.root, buf.trim()),
        };
        match made {
            Ok(file) => {
                self.open_file(file, true);
                self.tree.rebuild();
            }
            Err(e) => self.msg = e,
        }
    }

    fn skills_key(&mut self, k: KeyEvent, mut items: Vec<Skill>, mut sel: usize) {
        match k.code {
            _ if nav(&k, items.len(), &mut sel) => {}
            KeyCode::Esc | KeyCode::Char('q') => return,
            KeyCode::Enter | KeyCode::Char(' ') => {
                if let Some(s) = items.get(sel) {
                    self.msg = skills::toggle(&self.root, s).unwrap_or_else(|e| e);
                    items = skills::list(&self.root);
                    self.tree.rebuild();
                }
            }
            KeyCode::Char('v') => {
                if let Some(s) = items.get(sel) {
                    self.open_file(s.dir.join("SKILL.md"), true);
                }
                return;
            }
            KeyCode::Char('n') => {
                self.mode = Mode::Prompt(Prompt::NewSkill, String::new());
                return;
            }
            _ => {}
        }
        self.mode = Mode::Skills(items, sel);
    }

    fn plugins_key(&mut self, k: KeyEvent, mut items: Vec<Plugin>, mut sel: usize) {
        let prev = self.confirm.take();
        match k.code {
            _ if nav(&k, items.len(), &mut sel) => {}
            KeyCode::Esc | KeyCode::Char('q') => {
                self.langs = syntax::load();
                return;
            }
            KeyCode::Char('a') => {
                self.mode = Mode::Prompt(Prompt::AddPlugin, String::new());
                return;
            }
            KeyCode::Char('u') | KeyCode::Enter => {
                if let Some(p) = items.get(sel) {
                    let (name, dir) = (p.name.clone(), p.dir.clone());
                    if k.code == KeyCode::Enter {
                        self.run_in_term(name, Vec::new(), dir);
                    } else {
                        let argv = ["git", "pull", "--ff-only"].map(String::from).to_vec();
                        self.run_in_term(format!("atualiza {name}"), argv, dir);
                    }
                    return;
                }
            }
            KeyCode::Char('d') => {
                if let Some(p) = items.get(sel) {
                    if prev != Some('d') {
                        self.confirm = Some('d');
                        self.msg = format!("apagar {}? d de novo confirma", p.name);
                    } else {
                        self.msg = match plugins::remove(p) {
                            Ok(()) => format!("{} removido", p.name),
                            Err(e) => format!("não removi: {e}"),
                        };
                        items = plugins::list();
                        sel = sel.min(items.len().saturating_sub(1));
                    }
                }
            }
            _ => {}
        }
        self.mode = Mode::Plugins(items, sel);
    }

    fn agents_key(&mut self, k: KeyEvent, items: Vec<Agent>, mut sel: usize) {
        match k.code {
            _ if nav(&k, items.len(), &mut sel) => {}
            KeyCode::Esc | KeyCode::Char('q') => return,
            KeyCode::Char('n') => {
                self.mode = Mode::Prompt(Prompt::NewAgent, String::new());
                return;
            }
            KeyCode::Enter | KeyCode::Char('v') => {
                if let Some(a) = items.get(sel) {
                    if k.code == KeyCode::Enter {
                        self.new_term(Kind::Claude, Some(a.name.clone()));
                    } else {
                        self.open_file(a.path.clone(), true);
                    }
                    return;
                }
            }
            _ => {}
        }
        self.mode = Mode::Agents(items, sel);
    }

    fn routines_key(&mut self, k: KeyEvent, items: Vec<Routine>, mut sel: usize) {
        match k.code {
            _ if nav(&k, items.len(), &mut sel) => {}
            KeyCode::Esc | KeyCode::Char('q') => return,
            KeyCode::Char('n') => {
                self.mode = Mode::Prompt(Prompt::NewRoutine, String::new());
                return;
            }
            KeyCode::Enter | KeyCode::Char('v') => {
                if let Some(r) = items.get(sel) {
                    if k.code == KeyCode::Enter {
                        self.run_routine(r, false);
                    } else {
                        self.open_file(r.path.clone(), true);
                    }
                    return;
                }
            }
            _ => {}
        }
        self.mode = Mode::Routines(items, sel);
    }

    /// Marca a troca de workspace; o laço principal salva este e abre o outro.
    fn go_to(&mut self, text: &str) {
        let path = match (text.strip_prefix('~'), state::home()) {
            (Some(rest), Some(h)) => h.join(rest.trim_start_matches('/')),
            _ => PathBuf::from(text),
        };
        match std::fs::canonicalize(path) {
            Ok(_) if self.unsaved() => {
                self.msg = "salve os arquivos abertos antes de trocar de workspace".into();
            }
            Ok(p) if p.is_dir() => self.switch = Some(p),
            _ => self.msg = "pasta inválida".into(),
        }
    }

    fn workspaces_key(&mut self, k: KeyEvent, items: Vec<PathBuf>, mut sel: usize) {
        match k.code {
            _ if nav(&k, items.len(), &mut sel) => {}
            KeyCode::Esc | KeyCode::Char('q') => return,
            KeyCode::Char('n') => {
                self.mode = Mode::Prompt(Prompt::OpenPath, String::new());
                return;
            }
            KeyCode::Enter => {
                if let Some(p) = items.get(sel) {
                    self.go_to(&p.to_string_lossy());
                    return;
                }
            }
            _ => {}
        }
        self.mode = Mode::Workspaces(items, sel);
    }

    fn commands_key(&mut self, k: KeyEvent, items: Vec<ExtCommand>, mut sel: usize) {
        match k.code {
            _ if nav(&k, items.len(), &mut sel) => {}
            KeyCode::Esc | KeyCode::Char('q') => return,
            KeyCode::Enter => {
                if let Some(c) = items.get(sel) {
                    self.run_command(c);
                    return;
                }
            }
            _ => {}
        }
        self.mode = Mode::Commands(items, sel);
    }

    fn draw(&mut self, f: &mut Frame) {
        let [bar, body, status] =
            Layout::vertical([Constraint::Length(1), Constraint::Min(0), Constraint::Length(1)])
                .areas(f.area());
        let side_w = if self.sidebar { (body.width / 3).min(30) } else { 0 };
        let [side, main] =
            Layout::horizontal([Constraint::Length(side_w), Constraint::Min(0)]).areas(body);
        self.page = main.height.max(2) as usize;
        if main.height > 0 && main.width > 0 {
            self.main_size = (main.height, main.width);
        }

        (self.side, self.main) = (side, main);
        self.draw_tabs(f, bar);
        self.draw_tree(f.buffer_mut(), side);
        let mut cursor = match self.tabs.get_mut(self.active) {
            None => {
                f.render_widget(Paragraph::new(HELP), main);
                None
            }
            Some(Tab::Term(t)) => {
                t.ensure(main.height, main.width, &self.tx);
                render_term(t.parser.screen(), main, f.buffer_mut())
            }
            Some(Tab::File(d)) => d.draw(main, f.buffer_mut()),
            Some(Tab::Image(i)) => {
                i.draw(main, f.buffer_mut());
                None
            }
        };
        if self.focus != Focus::Main || !matches!(self.mode, Mode::Normal | Mode::Leader) {
            cursor = None;
        }
        if let Some(c) = self.draw_status(f.buffer_mut(), status) {
            cursor = Some(c);
        }
        self.list_hit = self.draw_overlay(f);
        self.cursor = cursor;
        if let Some(c) = cursor {
            f.set_cursor_position(c);
        }
    }

    fn draw_overlay(&self, f: &mut Frame) -> Option<(Rect, usize)> {
        let row = |text: String| (text, false);
        match &self.mode {
            Mode::Skills(items, sel) => {
                let rows = items
                    .iter()
                    .map(|s| {
                        let mark = match s.status {
                            Status::On => "[x]",
                            Status::Off => "[ ]",
                            Status::Global => " ∞ ",
                        };
                        (format!("{mark} {}  {}", s.name, s.desc), s.status == Status::Global)
                    })
                    .collect();
                let dir = skills::library_dir().map(|d| d.display().to_string()).unwrap_or_default();
                draw_list(
                    f,
                    " biblioteca de skills ",
                    " espaço liga/desliga no projeto · v ver · n nova · Esc fecha ",
                    &format!("Nenhuma skill ainda.\nAperte n para criar a primeira em {dir}"),
                    rows,
                    *sel,
                )
            }
            Mode::Plugins(items, sel) => draw_list(
                f,
                " plugins e extensões ",
                " a adicionar · u atualizar · Enter abrir pasta · d apagar · Esc fecha ",
                "Nenhum plugin ainda.\nAperte a e cole o endereço git (https ou ssh) do repositório.",
                items.iter().map(|p| row(p.label())).collect(),
                *sel,
            ),
            Mode::Agents(items, sel) => draw_list(
                f,
                " agentes ",
                " Enter abre o Claude com o agente · v editar · n novo · Esc fecha ",
                "Nenhum agente ainda.\nAperte n para criar um em .claude/agents deste projeto.",
                items.iter().map(|a| (format!("{}  {}", a.name, a.desc), a.global)).collect(),
                *sel,
            ),
            Mode::Routines(items, sel) => draw_list(
                f,
                " rotinas ",
                " Enter roda agora · v editar · n nova · Esc fecha ",
                "Nenhuma rotina ainda.\nAperte n para criar uma em .leve/rotinas deste projeto.",
                items.iter().map(|r| row(format!("{}  {}", r.name, r.label()))).collect(),
                *sel,
            ),
            Mode::Commands(items, sel) => draw_list(
                f,
                " comandos das extensões ",
                " Enter roda · Esc fecha ",
                "Nenhuma extensão com comandos.\nCtrl-A g adiciona extensões.",
                items.iter().map(|c| row(format!("{}  ({})", c.title, c.ext))).collect(),
                *sel,
            ),
            Mode::Workspaces(items, sel) => draw_list(
                f,
                " workspaces ",
                " Enter abre · n outra pasta · Esc fecha ",
                "Nenhum workspace usado ainda.\nAperte n e digite o caminho da pasta do projeto.",
                items
                    .iter()
                    .map(|p| (p.display().to_string(), *p == self.root))
                    .collect(),
                *sel,
            ),
            Mode::Help => {
                let area = centered(f.area(), 76, 38);
                f.render_widget(Clear, area);
                let title = format!(" sobre · leve {} ", env!("CARGO_PKG_VERSION"));
                f.render_widget(Paragraph::new(HELP).block(Block::bordered().title(title)), area);
                None
            }
            _ => None,
        }
    }

    fn draw_tabs(&mut self, f: &mut Frame, area: Rect) {
        let labels: Vec<String> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| match t {
                Tab::Term(t) => format!(" {}:{}{} ", i + 1, t.name, if t.alive { "" } else { "·" }),
                Tab::File(d) => format!(" {}:{}{} ", i + 1, d.name(), if d.dirty { "*" } else { "" }),
                Tab::Image(m) => format!(" {}:{} ", i + 1, m.name()),
            })
            .collect();
        // A aba ativa ganha um × para fechar com o mouse.
        let mut labels = labels;
        if let Some(l) = labels.get_mut(self.active) {
            l.push_str("× ");
        }
        let width = |from: usize| -> usize {
            labels[from..=self.active].iter().map(|l| l.chars().count()).sum()
        };
        let mut start = 0;
        while start < self.active && width(start) > area.width as usize {
            start += 1;
        }
        self.tab_hits.clear();
        let mut x = area.x;
        for (i, l) in labels.iter().enumerate().skip(start) {
            let w = l.chars().count() as u16;
            self.tab_hits.push((x, x + w, i));
            x += w;
            if i == self.active {
                self.close_hit = (x - 2, x);
            }
        }
        self.plus_hit = (x, x + 3);
        let mut spans: Vec<Span> = labels
            .iter()
            .enumerate()
            .skip(start)
            .map(|(i, l)| {
                let color = match &self.tabs[i] {
                    Tab::Term(t) if t.color > 0 => TAB_COLORS.get(t.color as usize - 1).copied(),
                    _ => None,
                };
                let st = match (i == self.active, color) {
                    (true, Some(c)) => Style::default().fg(Color::Black).bg(c).add_modifier(Modifier::BOLD),
                    (true, None) => Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD),
                    (false, Some(c)) => Style::default().fg(c),
                    (false, None) => Style::default().add_modifier(Modifier::DIM),
                };
                Span::styled(l.as_str(), st)
            })
            .collect();
        spans.push(Span::raw(" + "));
        f.render_widget(Paragraph::new(Line::from(spans)), area);
    }

    fn draw_tree(&mut self, buf: &mut Buffer, area: Rect) {
        if area.width < 2 || area.height == 0 {
            return;
        }
        let h = area.height as usize;
        let t = &mut self.tree;
        if t.sel < t.top {
            t.top = t.sel;
        } else if t.sel >= t.top + h {
            t.top = t.sel + 1 - h;
        }
        let w = area.width - 1;
        for row in 0..h {
            let y = area.y + row as u16;
            buf[(area.x + w, y)]
                .set_symbol("│")
                .set_style(Style::default().add_modifier(Modifier::DIM));
            let Some(n) = t.nodes.get(t.top + row) else { continue };
            let mark = match (n.is_dir, t.expanded.contains(&n.path)) {
                (true, true) => "▾ ",
                (true, false) => "▸ ",
                _ => "  ",
            };
            let mut st = Style::default();
            if n.is_dir {
                st = st.fg(Color::Blue).add_modifier(Modifier::BOLD);
            }
            if t.top + row == t.sel {
                let sel = if self.focus == Focus::Tree { Modifier::REVERSED } else { Modifier::UNDERLINED };
                st = st.add_modifier(sel);
                buf.set_style(Rect::new(area.x, y, w, 1), st);
            }
            let text = format!("{}{}{}", "  ".repeat(n.depth), mark, n.name);
            buf.set_stringn(area.x, y, text, w as usize, st);
        }
    }

    fn draw_status(&self, buf: &mut Buffer, area: Rect) -> Option<(u16, u16)> {
        let st = Style::default().add_modifier(Modifier::REVERSED);
        buf.set_style(area, st);
        let mut cursor = None;
        let left = match &self.mode {
            Mode::Prompt(kind, b) => {
                let label = match kind {
                    Prompt::Rename => "nome da sessão",
                    Prompt::Find => "buscar",
                    Prompt::NewSkill => "nome da skill nova",
                    Prompt::AddPlugin => "endereço git do plugin ou extensão",
                    Prompt::NewAgent => "nome do agente novo",
                    Prompt::NewRoutine => "nome da rotina nova",
                    Prompt::OpenPath => "pasta do projeto",
                    Prompt::NewFile => "novo arquivo (termine com / para criar pasta)",
                    Prompt::RenameFile => "novo nome",
                };
                let text = format!(" {label}: {b}");
                cursor = Some((area.x + text.chars().count() as u16, area.y));
                text
            }
            Mode::Leader => LEADER_HINT.into(),
            Mode::Scroll => " ROLAGEM  setas · PgUp/PgDn · g topo · outra tecla volta".into(),
            _ if !self.msg.is_empty() => format!(" {}", self.msg),
            _ if self.focus != Focus::Main => {
                format!(" leve {} · Ctrl-A ? ajuda", env!("CARGO_PKG_VERSION"))
            }
            _ => match self.tabs.get(self.active) {
                Some(Tab::File(d)) if d.preview => {
                    " Markdown formatado · setas rolam · Ctrl-A v edita".into()
                }
                Some(Tab::File(d)) => format!(
                    " Ctrl-A ? ajuda · Ctrl-S salva · Ctrl-F busca · linha {}, coluna {}{}",
                    d.cy + 1,
                    d.cx + 1,
                    if d.readonly { " · somente leitura" } else { "" }
                ),
                Some(Tab::Image(i)) => format!(" imagem {} x {}", i.size().0, i.size().1),
                // O código serve para continuar a mesma conversa fora do leve.
                Some(Tab::Term(Term { kind: Kind::Claude, claude_id: Some(id), .. })) => {
                    format!(" continuar esta conversa: claude --resume {id}")
                }
                _ => " Ctrl-A ? ajuda".into(),
            },
        };
        buf.set_stringn(area.x, area.y, &left, area.width as usize, st);
        let right = match ram_mb() {
            Some(mb) => format!("RAM {mb} MB · {} ", self.root.display()),
            None => format!("{} ", self.root.display()),
        };
        let (lw, rw) = (left.chars().count(), right.chars().count());
        if lw + rw + 2 <= area.width as usize {
            buf.set_string(area.x + area.width - rw as u16, area.y, right, st);
        }
        cursor
    }
}

/// Memória que o próprio leve ocupa agora, em MB (só no Linux).
fn ram_mb() -> Option<u64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages * 4096 / (1024 * 1024))
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let (w, h) = (w.min(area.width), h.min(area.height));
    Rect::new(area.x + (area.width - w) / 2, area.y + (area.height - h) / 2, w, h)
}

/// Lista em janela sobre a tela; cada linha vem com o texto e se deve ficar apagada.
/// Devolve a área das linhas e a primeira linha visível, para o clique do mouse.
fn draw_list(
    f: &mut Frame,
    title: &str,
    footer: &str,
    empty: &str,
    rows: Vec<(String, bool)>,
    sel: usize,
) -> Option<(Rect, usize)> {
    let full = f.area();
    let area = centered(full, full.width.saturating_sub(8).max(20), full.height.saturating_sub(4).max(6));
    f.render_widget(Clear, area);
    let block = Block::bordered().title(title).title_bottom(footer);
    let inner = block.inner(area);
    f.render_widget(block, area);
    if rows.is_empty() {
        f.render_widget(Paragraph::new(empty), inner);
        return Some((inner, 0));
    }
    let h = inner.height as usize;
    let top = (sel + 1).saturating_sub(h);
    let buf = f.buffer_mut();
    for (row, (text, dim)) in rows.iter().enumerate().skip(top).take(h) {
        let mut st = Style::default();
        if *dim {
            st = st.add_modifier(Modifier::DIM);
        }
        if row == sel {
            st = st.add_modifier(Modifier::REVERSED);
        }
        let y = inner.y + (row - top) as u16;
        buf.set_style(Rect::new(inner.x, y, inner.width, 1), st);
        buf.set_stringn(inner.x, y, text, inner.width as usize, st);
    }
    Some((inner, top))
}

fn render_term(screen: &vt100::Screen, area: Rect, buf: &mut Buffer) -> Option<(u16, u16)> {
    let color = |c: vt100::Color| match c {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(i) => Color::Indexed(i),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    };
    for r in 0..area.height {
        for c in 0..area.width {
            let Some(cell) = screen.cell(r, c) else { continue };
            if cell.is_wide_continuation() {
                continue;
            }
            let mut m = Modifier::empty();
            m.set(Modifier::BOLD, cell.bold());
            m.set(Modifier::DIM, cell.dim());
            m.set(Modifier::ITALIC, cell.italic());
            m.set(Modifier::UNDERLINED, cell.underline());
            m.set(Modifier::REVERSED, cell.inverse());
            let st = Style::default().fg(color(cell.fgcolor())).bg(color(cell.bgcolor())).add_modifier(m);
            buf[(area.x + c, area.y + r)]
                .set_symbol(if cell.has_contents() { cell.contents() } else { " " })
                .set_style(st);
        }
    }
    (!screen.hide_cursor() && screen.scrollback() == 0).then(|| {
        let (r, c) = screen.cursor_position();
        (area.x + c, area.y + r)
    })
}

/// O que roda depois de cada leva de eventos, no terminal e na janela.
fn housekeeping(app: &mut App, last_save: &mut Instant) {
    if let Some(path) = app.switch.take() {
        // Os terminais do workspace anterior terminam; o estado dele fica salvo.
        app.save();
        let next_id = app.next_id;
        *app = App::new(path, app.tx.clone());
        app.next_id = next_id;
    }
    app.tick();
    if app.dirty && last_save.elapsed() >= AUTOSAVE {
        app.save();
        *last_save = Instant::now();
    }
}

fn run(terminal: &mut DefaultTerminal, app: &mut App, rx: Receiver<Msg>) -> std::io::Result<()> {
    let mut last_save = Instant::now();
    loop {
        terminal.draw(|f| app.draw(f))?;
        match rx.recv_timeout(AUTOSAVE) {
            Ok(m) => app.on_msg(m),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        for m in rx.try_iter().take(256) {
            app.on_msg(m);
        }
        if app.quit {
            return Ok(());
        }
        housekeeping(app, &mut last_save);
    }
}

const USAGE: &str = "uso: leve [--janela | --terminal] [pasta]

  --janela    abre na janela própria do leve
  --terminal  roda dentro do terminal atual
Sem opção: dentro de um terminal, usa o terminal; aberto pelo ícone, abre a janela.
";

fn main() {
    let mut folder = None;
    let mut window = !std::io::stdout().is_terminal();
    for a in std::env::args().skip(1) {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}\n{HELP}");
                return;
            }
            "-V" | "--version" => {
                println!("leve {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--janela" => window = true,
            "--terminal" => window = false,
            _ => folder = Some(a),
        }
    }
    let root = match std::fs::canonicalize(folder.as_deref().unwrap_or(".")) {
        Ok(p) if p.is_dir() => p,
        _ => {
            eprintln!("leve: pasta inválida");
            std::process::exit(2);
        }
    };
    let (tx, rx) = mpsc::channel();
    // Aberto sem pasta e fora de um projeto (pelo ícone, por exemplo): pergunta qual.
    let ask = folder.is_none() && state::home().is_some_and(|h| h == root);
    let mut app = App::new(root, tx.clone());
    if ask {
        app.mode = Mode::Workspaces(state::workspaces(), 0);
    }
    if window {
        #[cfg(feature = "janela")]
        if let Err(e) = janela::run(app, rx) {
            eprintln!("leve: não consegui abrir a janela ({e}). Rode dentro de um terminal: leve --terminal");
            std::process::exit(1);
        }
        #[cfg(not(feature = "janela"))]
        eprintln!("leve: este binário foi compilado sem a janela própria; rode dentro de um terminal");
        return;
    }
    let mut terminal = ratatui::init();
    let _ = execute!(std::io::stdout(), EnableBracketedPaste, EnableMouseCapture);
    std::thread::spawn(move || {
        while let Ok(ev) = event::read() {
            if tx.send(Msg::Input(ev)).is_err() {
                break;
            }
        }
    });
    let res = run(&mut terminal, &mut app, rx);
    app.save();
    let _ = execute!(std::io::stdout(), DisableMouseCapture, DisableBracketedPaste);
    ratatui::restore();
    if let Err(e) = res {
        eprintln!("leve: {e}");
    }
}
