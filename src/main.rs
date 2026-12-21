#[cfg(unix)]
mod assist;
mod accounts;
mod auto;
mod editor;
mod home;
mod img;
#[cfg(feature = "janela")]
mod janela;
mod md;
mod memory;
#[cfg(unix)]
mod mcp;
mod panel;
mod plugins;
mod screen;
#[cfg(unix)]
mod search;
mod sessions;
mod skills;
mod state;
mod syntax;
mod term;
mod theme;
mod tree;
mod vault;
#[cfg(unix)]
mod web;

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
use ratatui::widgets::Paragraph;
use ratatui::{DefaultTerminal, Frame};

use accounts::{Account, Opening};
use auto::{Agent, Routine};
use editor::Doc;
use home::Big;
use img::Img;
use panel::{Form, Hit};
use plugins::{ExtCommand, Plugin, StoreItem};
use sessions::Session;
use skills::Skill;
use state::{State, TabState};
use syntax::Lang;
use term::{encode_key, Kind, Msg, Term};
use tree::Tree;
use vault::Vault;

const AUTOSAVE: Duration = Duration::from_secs(5);
/// O assistente só é avisado depois de ficar este tempo sem escrever nada.
const WAKE_QUIET: Duration = Duration::from_secs(15);
/// De quanto em quanto tempo a tela inicial relê as conversas do Claude.
const RESCAN: Duration = Duration::from_secs(30);

const HELP: &str = "\
leve: editor de terminal

Ctrl-A é a tecla de comando. Depois dela:
  t  novo terminal             c  Claude
  C  cadastrar e editar contas          z  Codex
  r  renomear a guia           x  fechar a aba (ou clique no ×)
  f  trocar a cor da guia do terminal
  n p  trocar de aba           1-9  ir para a aba
  e  alternar árvore/aba       b  mostrar/esconder a árvore
  w  trocar de workspace (pasta do projeto)
  h  tela inicial: conversas   l  cofre de segredos
  j  loja de extensões         i  assistente com memória
  u  acesso de outros agentes ao assistente (MCP por HTTP)
  d  ligar/desligar as ferramentas do leve para o Claude (MCP)
  y  quando o assistente acorda e dorme
  s  biblioteca de skills      g  plugins e extensões
  a  agentes                   o  rotinas
  k  comandos das extensões    v  Markdown: ler/editar
  .  rodar de novo o último comando do terminal
  m  memória: o Claude resume onde você parou
  S  compartilhar: copia o link do projeto no GitHub
  [  rolar o terminal          ?  ajuda e versão (sobre)
  q  sair (tudo fica salvo)    Ctrl-A  manda Ctrl-A ao terminal

Árvore:   setas movem · Enter abre · ← fecha a pasta
          n novo arquivo · F2 renomeia · Delete apaga
          a manda o arquivo ao Claude ou Codex · r atualiza
Arquivo:  Ctrl-S salva · Ctrl-F busca (Enter vazio repete)
Mouse:    clique em aba, arquivo, pasta, lista, botão e campo · roda rola
          × fecha a aba · + abre terminal
          na guia: botão direito renomeia · roda troca a cor
Janela:   arrastar seleciona e copia · dois cliques copiam o bloco de texto
          Ctrl-V, botão direito ou o botão colar cola
          Ctrl + e Ctrl - mudam o tamanho da letra

Abrindo de novo na mesma pasta, as abas, os nomes, o texto e os
comandos dos terminais e as conversas do Claude voltam, mesmo
depois de desligar.
";

/// Cores que uma guia de terminal pode ter (Ctrl-A f passa por elas).
const TAB_COLORS: [Color; 6] =
    [Color::Red, Color::Green, Color::Yellow, Color::Blue, Color::Magenta, Color::Cyan];

const LEADER_HINT: &str = " h início · l cofre · j loja · w workspace · t term · c Claude · C contas · z Codex · i assistente · a agentes · o rotinas · s skills · g plugins · k comandos · S compartilhar · r renomear · x fechar · ? todas";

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

#[derive(Clone)]
enum Prompt {
    Account(Account, bool),
    Rename,
    Find,
    NewSkill,
    AddPlugin,
    NewAgent,
    NewRoutine,
    OpenPath,
    NewFile,
    RenameFile,
    /// Senha do cofre; o segundo campo diz se depois abre a lista de grupos.
    Unlock(String, bool),
    /// Senha esquecida: apaga o cofre e cria um vazio com senha nova.
    ResetVault(String),
    NewVault,
    NewGroup(String),
    /// Segredo novo: (cofre, grupo).
    NewSecret(String, String),
    /// Valor novo de um segredo: (cofre, grupo, nome).
    SecretValue(String, String, String),
    /// Repositório do GitHub a instalar pela loja.
    StoreRepo,
    /// Acesso externo ao MCP: ligar, token, origens e pastas.
    Access,
    /// Quando o assistente acorda e dorme.
    Wake,
}

enum Mode {
    Normal,
    Leader,
    Scroll,
    Form(Form),
    /// Tela desenhada por uma extensão.
    Screen(screen::Screen),
    Skills(Vec<Skill>, usize),
    Plugins(Vec<Plugin>, usize),
    Accounts(Vec<Account>, usize, Option<Opening>),
    Agents(Vec<Agent>, usize),
    Routines(Vec<Routine>, usize),
    Commands(Vec<ExtCommand>, usize),
    Workspaces(Vec<PathBuf>, usize),
    Vaults(Vec<String>, usize),
    Store(Vec<StoreItem>, usize),
    /// Grupos de um cofre aberto: (cofre, grupos, seleção).
    Groups(String, Vec<String>, usize),
    /// Segredos de um grupo: (cofre, grupo, nomes, seleção, valores à mostra).
    Secrets(String, String, Vec<String>, usize, bool),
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
    /// O que aconteceu no editor e o assistente ainda não soube.
    events: Vec<String>,
    theme: theme::Theme,
    /// Retângulos que a janela arredonda nos cantos: (área, raio em pixels).
    rounds: Vec<(Rect, u16)>,
    /// O tema mudou: a janela precisa refazer a letra e o tamanho.
    restyle: bool,
    /// Acesso externo ao MCP, como está configurado.
    #[cfg(unix)]
    access: Option<web::Access>,
    last_wake: Option<Instant>,
    /// De quanto em quanto tempo o assistente acorda nesta pasta, e quando dorme.
    #[cfg(unix)]
    assist: assist::Cfg,
    /// Última vez que o assistente escreveu na aba dele.
    asst_out: Instant,
    /// O aviso foi colado na aba do assistente; falta o Enter.
    wake_enter: bool,
    /// Pasta para a qual trocar no próximo giro do laço.
    switch: Option<PathBuf>,
    /// Onde cada coisa foi desenhada, para o mouse saber o que foi clicado.
    tab_hits: Vec<(u16, u16, usize)>,
    plus_hit: (u16, u16),
    copy_hit: (u16, u16),
    paste_hit: (u16, u16),
    /// Comandos de extensão com botão na barra de abas, e onde cada botão foi desenhado.
    chat: Vec<ExtCommand>,
    chat_hits: Vec<(u16, u16, usize)>,
    /// Pedido à janela, que é quem alcança a área de transferência: copiar (true) ou colar.
    clip: Option<bool>,
    /// Texto que a janela põe na área de transferência (o link do projeto, por exemplo).
    clip_text: Option<String>,
    share_hit: (u16, u16),
    /// Aviso ao lado do texto selecionado na janela: onde fica e se a cópia já foi feita.
    sel_btn: Option<(u16, u16, bool)>,
    close_hit: (u16, u16),
    side: Rect,
    main: Rect,
    list_hit: Option<(Rect, usize)>,
    /// Botões do painel aberto e a tecla que cada um vale.
    btn_hits: Vec<(Rect, KeyCode)>,
    form_hits: Vec<(Rect, Hit)>,
    screen_hits: Vec<(Rect, usize)>,
    /// Número do último comando de tela pedido: resposta de outro número é velha.
    screen_seq: u64,
    /// As ferramentas do leve (MCP interno) estão ligadas para os agentes.
    mcp_on: bool,
    /// Um cofre foi aberto e a assinatura da ligação está gravada nele.
    mcp_signed: bool,
    chip_hits: Vec<(Rect, usize)>,
    /// Área da janela aberta por cima; clique fora dela fecha a lista.
    panel_rect: Rect,
    cursor: Option<(u16, u16)>,
    /// Arquivo que espera o segundo Delete para ser apagado.
    del: Option<PathBuf>,
    /// Tela inicial à frente das abas (sem aba aberta ela aparece sempre).
    home: bool,
    /// Rodando na janela própria, que desenha os títulos com a fonte fina.
    pixels: bool,
    big: Vec<Big>,
    sessions: Vec<Session>,
    /// A primeira lista de conversas já chegou.
    loaded: bool,
    /// Pede uma nova leitura das conversas.
    scan: Sender<sessions::Ask>,
    last_scan: Instant,
    home_sel: usize,
    home_top: usize,
    home_cards: Vec<(Rect, usize)>,
    home_chips: Vec<(Rect, char)>,
    /// Botões da busca e da conversa escolhida, e a ação de cada um.
    home_acts: Vec<(Rect, char)>,
    home_query: String,
    /// Aba da tela inicial: 0 são as conversas; as outras, os projetos em alta.
    home_tab: usize,
    home_trend: Vec<sessions::Session>,
    /// Marca do último pedido de lista feito; ver `sessions::view_key`.
    home_view: String,
    /// O teclado está no campo de busca.
    home_typing: bool,
    /// Comando que continua cada conversa pela tela inicial; sem comando é `claude`.
    home_cmds: HashMap<String, String>,
    /// O que está escrito no campo do comando, e de qual conversa ele é.
    home_cmd: String,
    home_cmd_id: String,
    /// O teclado está no campo do comando.
    home_cmd_typing: bool,
    /// Mostrando as conversas arquivadas.
    home_shelf: bool,
    /// Esperando a resposta de uma busca.
    home_busy: bool,
    /// Conversa cujo "excluir" espera a confirmação.
    home_del: Option<String>,
    home_hit: (u16, u16),
    /// Conversa a retomar depois da troca de workspace: (código, título).
    resume: Option<(String, String)>,
    /// Cofres destrancados nesta execução.
    vaults: HashMap<String, Vault>,
    /// Cofre e grupo de segredos das abas novas.
    pick: Option<(String, String)>,
}

/// Variáveis do grupo de segredos da aba; `Err` traz o cofre que falta destrancar.
fn secret_env(vaults: &HashMap<String, Vault>, t: &Term) -> Result<Vec<(String, String)>, String> {
    let Some((v, g)) = &t.secrets else { return Ok(Vec::new()) };
    match vaults.get(v) {
        Some(vault) => Ok(vault.env(g)),
        None if vault::exists(v) => Err(v.clone()),
        None => Ok(Vec::new()),
    }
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
    fn new(root: PathBuf, tx: Sender<Msg>, scan: Sender<sessions::Ask>) -> Self {
        #[cfg(unix)]
        let assist = {
            assist::mark_open(&root);
            assist::load(&root)
        };
        home::record_open(&root);
        let look = theme::Theme::load(&root);
        let st = state::load(&root);
        // Workspace novo começa nas conversas recentes, sem busca.
        let _ = scan.send(sessions::Ask::Archived(false));
        let _ = scan.send(sessions::Ask::Find(String::new()));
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
            tx,
            dirty: false,
            quit: false,
            last_find: String::new(),
            page: 10,
            langs: syntax::load(),
            main_size: (24, 80),
            ran: HashMap::new(),
            last_tick: Instant::now(),
            events: Vec::new(),
            theme: look,
            rounds: Vec::new(),
            restyle: false,
            #[cfg(unix)]
            access: web::load(),
            // O primeiro aviso não espera o intervalo.
            last_wake: None,
            #[cfg(unix)]
            assist,
            asst_out: Instant::now(),
            wake_enter: false,
            switch: None,
            tab_hits: Vec::new(),
            plus_hit: (0, 0),
            copy_hit: (0, 0),
            paste_hit: (0, 0),
            sel_btn: None,
            chat: plugins::chat_commands(),
            chat_hits: Vec::new(),
            clip: None,
            clip_text: None,
            share_hit: (0, 0),
            close_hit: (0, 0),
            side: Rect::default(),
            main: Rect::default(),
            list_hit: None,
            btn_hits: Vec::new(),
            form_hits: Vec::new(),
            screen_hits: Vec::new(),
            screen_seq: 0,
            #[cfg(unix)]
            mcp_on: mcp::enabled(),
            #[cfg(not(unix))]
            mcp_on: false,
            mcp_signed: false,
            chip_hits: Vec::new(),
            panel_rect: Rect::default(),
            cursor: None,
            del: None,
            home: false,
            pixels: false,
            big: Vec::new(),
            sessions: Vec::new(),
            loaded: false,
            scan,
            last_scan: Instant::now(),
            home_sel: 0,
            home_top: 0,
            home_cards: Vec::new(),
            home_chips: Vec::new(),
            home_acts: Vec::new(),
            home_query: String::new(),
            home_tab: 0,
            home_trend: Vec::new(),
            home_view: sessions::view_key(false, false, ""),
            home_typing: false,
            home_cmds: home::load_cmds(),
            home_cmd: String::new(),
            home_cmd_id: String::new(),
            home_cmd_typing: false,
            home_shelf: false,
            home_busy: false,
            home_del: None,
            home_hit: (0, 0),
            resume: None,
            vaults: HashMap::new(),
            pick: st.pick,
        };
        for t in st.tabs {
            match t {
                TabState::Term { name, kind, cwd, claude_id, accounts, history, agent, program, cmds, color, secrets } => {
                    let id = app.id();
                    let mut t = Term::new(id, name, kind, cwd, claude_id, history);
                    t.accounts = accounts;
                    t.refresh_accounts();
                    t.resume_codex = kind == Kind::Codex;
                    t.agent = agent;
                    t.program = program;
                    t.cmds = cmds;
                    t.color = color;
                    t.secrets = secrets;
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
        // Sem aba aberta quem ocupa a área principal é a tela inicial.
        app.focus = Focus::Main;
        app
    }

    /// Número de aba, único no processo: ao trocar de workspace nasce outro `App`, e os
    /// avisos dos terminais do anterior ainda chegam pelo mesmo canal.
    fn id(&mut self) -> u64 {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(2);
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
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
                    accounts: t.accounts.clone(),
                    history: t.history(),
                    agent: t.agent.clone(),
                    program: t.program.clone(),
                    cmds: t.cmds.clone(),
                    color: t.color,
                    secrets: t.secrets.clone(),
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
            pick: self.pick.clone(),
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
        self.home = false;
    }

    fn open_term(&mut self, kind: Kind, agent: Option<String>, accounts: Vec<Account>) {
        let n = self.tabs.iter().filter(|t| matches!(t, Tab::Term(x) if x.kind == kind)).count();
        let name = match (&agent, kind) {
            (Some(a), _) if a == memory::ASSISTANT => "assistente".into(),
            (Some(a), _) => a.clone(),
            (None, Kind::Claude | Kind::Codex) => accounts[0].label(),
            (None, Kind::Shell) => format!("term {}", n + 1),
        };
        let id = self.id();
        let mut t = Term::new(id, name, kind, self.root.clone(), None, Vec::new());
        t.accounts = accounts;
        t.agent = agent;
        t.secrets = self.pick.clone();
        self.push_tab(Tab::Term(t));
    }

    /// Terminal que roda um comando avulso, à vista, para senha e erro aparecerem.
    fn cmd_term(&mut self, name: String, argv: Vec<String>, cwd: PathBuf) -> Term {
        let id = self.id();
        let mut t = Term::new(id, name, Kind::Shell, cwd, None, Vec::new());
        t.run = Some(argv).filter(|a| !a.is_empty());
        t
    }

    /// Compartilhar o projeto: copia o link do repositório no GitHub. Sem repositório
    /// lá, abre o `gh repo create` numa aba, que pergunta nome, visibilidade e envio.
    fn share(&mut self) {
        let origin = std::process::Command::new("git")
            .arg("-C")
            .arg(&self.root)
            .args(["remote", "get-url", "origin"])
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
        match origin.as_deref().and_then(web_link) {
            Some(link) => {
                self.msg = if self.pixels {
                    self.clip_text = Some(link.clone());
                    format!("link do projeto copiado: {link}")
                } else {
                    format!("link do projeto: {link}")
                };
            }
            None => {
                let root = self.root.clone();
                self.run_in_term("GitHub".into(), vec!["gh".into(), "repo".into(), "create".into()], root);
                self.msg = "o projeto ainda não está no GitHub: responda ao gh nesta aba; depois, compartilhar copia o link".into();
            }
        }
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
                self.home = false;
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

    fn send_to_chat(&mut self, path: &Path) {
        let rel = path.strip_prefix(&self.root).unwrap_or(path).to_string_lossy().into_owned();
        let is_chat = |t: &Tab| matches!(t, Tab::Term(x) if x.kind != Kind::Shell && x.alive);
        let target = if self.tabs.get(self.active).is_some_and(is_chat) {
            Some(self.active)
        } else {
            self.tabs.iter().rposition(is_chat)
        };
        match target {
            Some(i) => {
                if let Tab::Term(t) = &mut self.tabs[i] {
                    t.write(format!("@{rel} ").as_bytes());
                }
                self.active = i;
                self.focus = Focus::Main;
                self.home = false;
            }
            None => self.msg = "abra Claude (Ctrl-A c) ou Codex (Ctrl-A z)".into(),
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
                    self.home = false;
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
            self.home = false;
        }
    }

    /// Dispara as rotinas agendadas cujo intervalo venceu.
    fn tick(&mut self) {
        if self.last_tick.elapsed() < AUTOSAVE {
            return;
        }
        self.last_tick = Instant::now();
        if self.theme.changed(&self.root) {
            self.theme = theme::Theme::load(&self.root);
            self.restyle = true;
        }
        self.wake();
        if self.show_home() && self.last_scan.elapsed() >= RESCAN {
            self.last_scan = Instant::now();
            let _ = self.scan.send(sessions::Ask::Scan);
        }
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

    /// Arquivo da aba ativa, ou o selecionado na árvore; vazio se não houver.
    fn context_file(&self) -> String {
        let file = match self.tabs.get(self.active) {
            Some(Tab::File(d)) => Some(d.path.clone()),
            Some(Tab::Image(i)) => Some(i.path.clone()),
            _ => self.tree.selected().map(|n| n.path.clone()),
        };
        file.map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()
    }

    fn run_command(&mut self, c: &ExtCommand) {
        if c.screen {
            return self.open_screen(c);
        }
        let argv = ["sh", "-c", c.run.as_str()].map(String::from).to_vec();
        let mut t = self.cmd_term(c.title.clone(), argv, self.root.clone());
        t.secrets = self.pick.clone();
        t.env = vec![
            ("LEVE_ROOT".into(), self.root.to_string_lossy().into_owned()),
            ("LEVE_FILE".into(), self.context_file()),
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
                let mut news = None;
                let mut assistant = false;
                if let Some(t) = self.term_by_id(id) {
                    let before = t.cmds.len();
                    t.feed(&data);
                    assistant = t.agent.as_deref() == Some(memory::ASSISTANT);
                    if t.cmds.len() > before {
                        news = t.cmds.last().map(|c| format!("comando no terminal \"{}\": {c}", t.name));
                    }
                }
                if assistant {
                    self.asst_out = Instant::now();
                }
                if let Some(e) = news {
                    self.event(e);
                }
            }
            Msg::Exited(id) => {
                let mut news = None;
                if let Some(t) = self.term_by_id(id) {
                    t.exited();
                    if t.agent.as_deref() != Some(memory::ASSISTANT) {
                        news = Some(format!("terminou o que rodava na aba \"{}\"", t.name));
                    }
                }
                if let Some(e) = news {
                    self.event(e);
                }
            }
            #[cfg(unix)]
            Msg::Web(request, reply) => {
                let _ = reply.send(self.web(request));
            }
            Msg::Ctl(tool, args, reply) => {
                #[cfg(unix)]
                self.ctl_gate(&tool, &args, reply);
                #[cfg(not(unix))]
                let _ = (tool, args, reply);
            }
            // Lista de um pedido que já não é o da tela (busca trocada no meio) não entra.
            Msg::Screen(seq, result) => self.screen_done(seq, result),
            Msg::Sessions(_, view) if view != self.home_view => {}
            Msg::Sessions(list, _) => {
                self.home_sel = self.home_sel.min(list.len().saturating_sub(1));
                self.sessions = list;
                self.loaded = true;
                self.home_busy = false;
            }
        }
    }

    /// Guarda um acontecimento para contar ao assistente.
    fn event(&mut self, text: String) {
        if self.events.last() != Some(&text) {
            self.events.push(text);
            let extra = self.events.len().saturating_sub(30);
            self.events.drain(..extra);
        }
    }

    /// Conta ao assistente o que aconteceu no editor, para ele não ficar parado.
    /// Só com a aba dele aberta, sem ele estar respondendo e sem você estar nela,
    /// e no máximo um aviso a cada dois minutos, com tudo junto.
    fn wake(&mut self) {
        let here = self.focus == Focus::Main && !self.show_home();
        let active = self.active;
        let quiet = self.asst_out.elapsed() >= WAKE_QUIET;
        let found = self.tabs.iter_mut().enumerate().find_map(|(i, t)| match t {
            Tab::Term(t) if t.agent.as_deref() == Some(memory::ASSISTANT) => Some((i, t)),
            _ => None,
        });
        let Some((i, t)) = found else {
            // Sem assistente não há a quem contar.
            self.events.clear();
            return;
        };
        if !t.alive || t.pending() {
            return;
        }
        if self.wake_enter {
            self.wake_enter = false;
            t.write(b"\r");
            return;
        }
        #[cfg(unix)]
        let (every, asleep) = (self.assist.every, self.assist.asleep());
        #[cfg(not(unix))]
        let (every, asleep) = (120, false);
        let soon = self.last_wake.is_some_and(|l| l.elapsed() < Duration::from_secs(every));
        if self.events.is_empty() || !quiet || (here && i == active) || every == 0 || asleep || soon {
            return;
        }
        let list: Vec<String> = self.events.drain(..).map(|e| format!("- {e}")).collect();
        t.paste(&format!(
            "[aviso automático do leve] Aconteceu no editor:\n{}\nSe algo merecer, anote na memória ou me avise em uma linha. Se não, responda só: ok.",
            list.join("\n")
        ));
        self.wake_enter = true;
        self.last_wake = Some(Instant::now());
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
            Mode::Form(_) => {
                if left {
                    self.form_click(x, y);
                }
                return;
            }
            Mode::Screen(_) => {
                if left {
                    self.screen_click(x, y);
                }
                return;
            }
            Mode::Skills(v, s) => Some((v.len(), s)),
            Mode::Plugins(v, s) => Some((v.len(), s)),
            Mode::Accounts(v, s, _) => Some((v.len(), s)),
            Mode::Agents(v, s) => Some((v.len(), s)),
            Mode::Routines(v, s) => Some((v.len(), s)),
            Mode::Commands(v, s) => Some((v.len(), s)),
            Mode::Workspaces(v, s) => Some((v.len(), s)),
            Mode::Vaults(v, s) => Some((v.len(), s)),
            Mode::Store(v, s) => Some((v.len(), s)),
            Mode::Groups(_, v, s) => Some((v.len(), s)),
            Mode::Secrets(_, _, v, s, _) => Some((v.len(), s)),
            Mode::Normal | Mode::Leader | Mode::Scroll => None,
        };
        if let Some((len, sel)) = list {
            let key = if wheel != 0 {
                if wheel > 0 { KeyCode::Up } else { KeyCode::Down }
            } else if !left {
                return;
            } else if let Some(&(_, key)) = self.btn_hits.iter().find(|(r, _)| inside(*r)) {
                key
            } else {
                match self.list_hit {
                    // Clique numa linha escolhe; clique na linha já escolhida vale Enter.
                    Some((r, top)) if inside(r) => {
                        let row = top + (y - r.y) as usize;
                        if row >= len {
                            return;
                        }
                        if *sel != row {
                            *sel = row;
                            return;
                        }
                        KeyCode::Enter
                    }
                    _ if inside(self.panel_rect) => return,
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
            if left && x >= self.home_hit.0 && x < self.home_hit.1 {
                self.go_home();
            } else if left && x >= self.share_hit.0 && x < self.share_hit.1 {
                self.share();
            } else if left && x >= self.copy_hit.0 && x < self.copy_hit.1 {
                self.clip = Some(true);
            } else if left && x >= self.paste_hit.0 && x < self.paste_hit.1 {
                self.clip = Some(false);
            } else if let Some(&(_, _, i)) = self.chat_hits.iter().find(|h| left && x >= h.0 && x < h.1) {
                let c = self.chat[i].clone();
                self.run_command(&c);
            } else if let Some(&(_, _, i)) = self.tab_hits.iter().find(|h| x >= h.0 && x < h.1) {
                let close = left && i == self.active && x >= self.close_hit.0 && x < self.close_hit.1;
                if left || middle {
                    self.active = i;
                    self.focus = Focus::Main;
                    self.home = false;
                }
                // Botão direito renomeia a guia; a roda troca a cor dela.
                if m.kind == MouseEventKind::Down(MouseButton::Right) || wheel != 0 {
                    self.active = i;
                    self.focus = Focus::Main;
                    self.home = false;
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
        if left {
            self.focus = Focus::Main;
        }
        if self.show_home() {
            self.home_mouse(x, y, left, wheel);
            return;
        }
        let page = self.page;
        let right = m.kind == MouseEventKind::Down(MouseButton::Right);
        match self.tabs.get_mut(self.active) {
            Some(Tab::File(d)) => {
                if wheel != 0 {
                    d.wheel(wheel * 3, page);
                } else if left {
                    d.click(cx, cy);
                } else if right {
                    self.clip = Some(false);
                }
            }
            Some(Tab::Term(t)) => {
                // Programa que pediu o mouse (vim, htop...) recebe o evento.
                if let Some(bytes) = t.mouse(m.kind, cx, cy) {
                    t.write(&bytes);
                } else if right {
                    // Botão direito cola, como nos terminais do sistema.
                    self.clip = Some(false);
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
        if matches!(self.mode, Mode::Normal) && self.focus == Focus::Main && self.show_home() {
            if self.home_cmd_typing {
                self.home_cmd.push_str(s.lines().next().unwrap_or(""));
            } else if self.home_typing {
                self.home_query.push_str(s.lines().next().unwrap_or(""));
            }
            return;
        }
        match &mut self.mode {
            Mode::Form(form) => {
                form.fields[form.focus].value.push_str(s.lines().next().unwrap_or(""));
            }
            Mode::Screen(_) => self.screen_paste(s),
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
        match std::mem::replace(&mut self.mode, Mode::Normal) {
            Mode::Help => {}
            Mode::Form(form) => self.form_key(k, form),
            Mode::Screen(s) => self.screen_key(k, s),
            Mode::Skills(items, sel) => self.skills_key(k, items, sel),
            Mode::Plugins(items, sel) => self.plugins_key(k, items, sel),
            Mode::Accounts(items, sel, opening) => self.accounts_key(k, items, sel, opening),
            Mode::Agents(items, sel) => self.agents_key(k, items, sel),
            Mode::Routines(items, sel) => self.routines_key(k, items, sel),
            Mode::Commands(items, sel) => self.commands_key(k, items, sel),
            Mode::Workspaces(items, sel) => self.workspaces_key(k, items, sel),
            Mode::Vaults(items, sel) => self.vaults_key(k, items, sel),
            Mode::Store(items, sel) => self.store_key(k, items, sel),
            Mode::Groups(vault, items, sel) => self.groups_key(k, vault, items, sel),
            Mode::Secrets(vault, group, items, sel, shown) => {
                self.secrets_key(k, vault, group, items, sel, shown)
            }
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
            KeyCode::Char('C') => self.manage_accounts(),
            KeyCode::Char('S') => self.share(),
            KeyCode::Char('z') => self.new_term(Kind::Codex, None),
            #[cfg(unix)]
            KeyCode::Char('y') => {
                let c = self.assist.clone();
                self.ask(Prompt::Wake, assist::show_every(c.every));
                if let Mode::Form(f) = &mut self.mode {
                    f.fields[1].value = assist::show_sleep(c.sleep);
                    f.fields[2].value = if c.closed { "sim" } else { "não" }.into();
                }
            }
            #[cfg(unix)]
            KeyCode::Char('u') => {
                let a = self.access.clone();
                self.ask(Prompt::Access, if a.as_ref().is_some_and(|a| a.on) { "sim" } else { "não" }.into());
                if let Mode::Form(f) = &mut self.mode {
                    let folder = self.root.display().to_string();
                    f.fields[1].value = a.as_ref().map(|a| a.vault.clone()).or_else(|| self.vaults.keys().next().cloned()).unwrap_or_default();
                    f.fields[2].value = a.as_ref().map_or(7333, |a| a.port).to_string();
                    f.fields[3].value = a.as_ref().map_or(String::new(), |a| a.origins.join(", "));
                    f.fields[4].value = a.as_ref().map_or(folder, |a| {
                        a.folders.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(", ")
                    });
                }
            }
            // O assistente é um só por workspace: se já está aberto, volta para ele.
            KeyCode::Char('i') => {
                let found = self
                    .tabs
                    .iter()
                    .position(|t| matches!(t, Tab::Term(x) if x.agent.as_deref() == Some(memory::ASSISTANT)));
                match found {
                    Some(i) => (self.active, self.focus, self.home) = (i, Focus::Main, false),
                    None => self.new_term(Kind::Claude, Some(memory::ASSISTANT.into())),
                }
            }
            KeyCode::Char('r') => match self.active_term() {
                Some(t) => {
                    let name = t.name.clone();
                    self.ask(Prompt::Rename, name);
                }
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
            KeyCode::Char('n') | KeyCode::Right if n > 0 => {
                self.active = (self.active + 1) % n;
                self.home = false;
            }
            KeyCode::Char('p') | KeyCode::Left if n > 0 => {
                self.active = (self.active + n - 1) % n;
                self.home = false;
            }
            KeyCode::Char(c @ '1'..='9') => {
                let i = c as usize - '1' as usize;
                if i < n {
                    self.active = i;
                    self.focus = Focus::Main;
                    self.home = false;
                }
            }
            KeyCode::Char('h') => {
                if self.home {
                    self.home = false;
                } else {
                    self.go_home();
                }
            }
            KeyCode::Char('l') => self.mode = Mode::Vaults(vault::list(), 0),
            KeyCode::Char('j') => self.open_store(),
            KeyCode::Char('e') => {
                if self.focus == Focus::Main {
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
            #[cfg(unix)]
            KeyCode::Char('d') => self.set_mcp(!self.mcp_on),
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
                    self.ask(Prompt::RenameFile, name);
                }
            }
            KeyCode::Char('n') => self.ask(Prompt::NewFile, String::new()),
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
                    self.send_to_chat(&p);
                }
            }
            KeyCode::Tab => self.focus = Focus::Main,
            _ => {}
        }
    }

    fn main_key(&mut self, k: KeyEvent) {
        if self.show_home() {
            return self.home_key(k);
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match self.tabs.get_mut(self.active) {
            None | Some(Tab::Image(_)) => {}
            Some(Tab::Term(t)) => {
                if k.code == KeyCode::PageUp && k.modifiers.contains(KeyModifiers::SHIFT) {
                    self.enter_scroll();
                } else if !t.alive {
                    // Os segredos entram de novo a cada início; cofre trancado pede a senha.
                    match (secret_env(&self.vaults, t), k.code) {
                        (Err(v), KeyCode::Enter) => {
                            self.ask(Prompt::Unlock(v, false), String::new());
                        }
                        (Err(_), KeyCode::Esc) if t.pending() => t.secrets = None,
                        (Ok(env), KeyCode::Enter) if !t.pending() => {
                            t.env.extend(env);
                            t.spawn(&self.tx);
                        }
                        _ => {}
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
                    let saved = d.save();
                    let path = d.path.strip_prefix(&self.root).unwrap_or(&d.path).display().to_string();
                    self.msg = match saved {
                        Ok(()) => {
                            self.event(format!("arquivo salvo: {path}"));
                            "salvo".into()
                        }
                        Err(e) => format!("não salvei: {e}"),
                    }
                }
                KeyCode::Char('f') if ctrl => self.ask(Prompt::Find, String::new()),
                _ => d.key(&k, self.page),
            },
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
                self.ask(Prompt::NewSkill, String::new());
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
                self.chat = plugins::chat_commands();
                return;
            }
            KeyCode::Char('a') => {
                self.ask(Prompt::AddPlugin, String::new());
                return;
            }
            KeyCode::Char('l') => {
                self.langs = syntax::load();
                self.chat = plugins::chat_commands();
                return self.open_store();
            }
            KeyCode::Char('u') | KeyCode::Enter => {
                if let Some(p) = items.get(sel) {
                    let (name, dir) = (p.name.clone(), p.dir.clone());
                    if k.code == KeyCode::Enter {
                        self.run_in_term(name, Vec::new(), dir);
                    } else if !dir.join(".git").exists() {
                        self.msg = format!("{name} veio da loja: atualize por lá (botão Loja)");
                        self.mode = Mode::Plugins(items, sel);
                        return;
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
                self.ask(Prompt::NewAgent, String::new());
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
                self.ask(Prompt::NewRoutine, String::new());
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
                self.ask(Prompt::OpenPath, String::new());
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

    /// Baixa ou atualiza o catálogo da loja numa aba, à vista.
    fn fetch_store(&mut self) {
        match plugins::store_fetch() {
            Ok((argv, env, cwd)) => {
                let mut t = self.cmd_term("loja".into(), argv, cwd);
                t.env = env;
                self.push_tab(Tab::Term(t));
            }
            Err(e) => self.msg = e,
        }
    }

    /// Abre a loja; na primeira vez, baixa o catálogo antes.
    fn open_store(&mut self) {
        if plugins::store_fetched() {
            self.mode = Mode::Store(plugins::store(), 0);
        } else {
            self.fetch_store();
        }
    }

    fn store_key(&mut self, k: KeyEvent, mut items: Vec<StoreItem>, mut sel: usize) {
        match k.code {
            _ if nav(&k, items.len(), &mut sel) => {}
            KeyCode::Esc | KeyCode::Char('q') => return,
            KeyCode::Char('u') => return self.fetch_store(),
            KeyCode::Char('g') => return self.ask(Prompt::StoreRepo, String::new()),
            KeyCode::Char('i') => {
                self.mode = Mode::Plugins(plugins::list(), 0);
                return;
            }
            // Enter instala o que falta e já leva aos comandos da extensão.
            KeyCode::Enter | KeyCode::Char('a') => {
                if let Some(item) = items.get(sel) {
                    let name = item.name.clone();
                    let mut ready = item.installed;
                    if !ready || k.code != KeyCode::Enter {
                        let done = plugins::store_install(item);
                        if done.is_ok() {
                            self.event(format!("extensão instalada pela loja: {name}"));
                        }
                        ready = done.is_ok() && k.code == KeyCode::Enter;
                        self.msg = done.unwrap_or_else(|e| e);
                        self.langs = syntax::load();
                self.chat = plugins::chat_commands();
                        items = plugins::store();
                    }
                    if ready {
                        let cmds: Vec<ExtCommand> = plugins::commands().into_iter().filter(|c| c.ext == name).collect();
                        if cmds.is_empty() {
                            self.msg = format!("{name} está instalada, mas não tem comandos: funciona pelo terminal e pelas skills");
                        } else {
                            self.msg = format!("{name}: escolha o que fazer. Depois, Ctrl-A k abre esta lista");
                            self.mode = Mode::Commands(cmds, 0);
                            return;
                        }
                    }
                }
            }
            _ => {}
        }
        self.mode = Mode::Store(items, sel);
    }

    /// Muda o conteúdo de um cofre aberto e grava na hora.
    fn vault_edit(&mut self, name: &str, change: impl FnOnce(&mut vault::Groups)) {
        let Some(v) = self.vaults.get_mut(name) else {
            self.msg = "o cofre está trancado".into();
            return;
        };
        change(&mut v.groups);
        if let Err(e) = v.save() {
            self.msg = format!("não gravei o cofre: {e}");
        }
    }

    fn open_groups(&mut self, name: String, sel: usize) {
        let groups: Vec<String> =
            self.vaults.get(&name).map(|v| v.groups.keys().cloned().collect()).unwrap_or_default();
        let sel = sel.min(groups.len().saturating_sub(1));
        self.mode = Mode::Groups(name, groups, sel);
    }

    fn open_secrets(&mut self, name: String, group: String, sel: usize) {
        let keys: Vec<String> = self
            .vaults
            .get(&name)
            .and_then(|v| v.groups.get(&group))
            .map(|g| g.keys().cloned().collect())
            .unwrap_or_default();
        let sel = sel.min(keys.len().saturating_sub(1));
        self.mode = Mode::Secrets(name, group, keys, sel, false);
    }

    fn vaults_key(&mut self, k: KeyEvent, mut items: Vec<String>, mut sel: usize) {
        let prev = self.confirm.take();
        let name = items.get(sel).cloned();
        match (k.code, name) {
            _ if nav(&k, items.len(), &mut sel) => {}
            (KeyCode::Esc | KeyCode::Char('q'), _) => return,
            (KeyCode::Char('n'), _) => {
                self.ask(Prompt::NewVault, String::new());
                return;
            }
            (KeyCode::Enter, Some(name)) => {
                if self.vaults.contains_key(&name) {
                    self.open_groups(name, 0);
                } else {
                    self.ask(Prompt::Unlock(name, true), String::new());
                }
                return;
            }
            (KeyCode::Char('t'), Some(name)) => {
                if self.vaults.remove(&name).is_some() {
                    self.msg = format!("cofre {name} trancado");
                }
            }
            (KeyCode::Char('d'), Some(name)) => {
                if !self.vaults.contains_key(&name) {
                    self.msg = "abra o cofre com a senha antes de apagar".into();
                } else if prev != Some('d') {
                    self.confirm = Some('d');
                    self.msg = format!("apagar o cofre {name} e todos os segredos dele? d de novo confirma");
                } else {
                    self.msg = match vault::remove(&name) {
                        Ok(()) => format!("cofre {name} apagado"),
                        Err(e) => format!("não apaguei: {e}"),
                    };
                    self.vaults.remove(&name);
                    items = vault::list();
                    sel = sel.min(items.len().saturating_sub(1));
                }
            }
            _ => {}
        }
        self.mode = Mode::Vaults(items, sel);
    }

    fn groups_key(&mut self, k: KeyEvent, name: String, items: Vec<String>, mut sel: usize) {
        let prev = self.confirm.take();
        let group = items.get(sel).cloned();
        match (k.code, group) {
            _ if nav(&k, items.len(), &mut sel) => {}
            (KeyCode::Esc | KeyCode::Char('q'), _) => {
                let all = vault::list();
                let at = all.iter().position(|v| *v == name).unwrap_or(0);
                self.mode = Mode::Vaults(all, at);
                return;
            }
            (KeyCode::Char('n'), _) => {
                self.ask(Prompt::NewGroup(name), String::new());
                return;
            }
            (KeyCode::Enter | KeyCode::Char('v'), Some(group)) => return self.open_secrets(name, group, 0),
            (KeyCode::Char('s' | ' '), Some(group)) => {
                let chosen = Some((name.clone(), group.clone()));
                self.pick = if self.pick == chosen { None } else { chosen };
                let pick = self.pick.clone();
                let on_tab = !self.show_home();
                let running = match self.active_term() {
                    Some(t) if on_tab => {
                        t.secrets = pick.clone();
                        t.alive
                    }
                    _ => false,
                };
                self.msg = match (pick, running) {
                    (None, _) => "sem segredos nas próximas abas".into(),
                    (Some(_), true) => format!(
                        "segredos {name}/{group}: valem nas próximas abas; nesta, quando ela reiniciar"
                    ),
                    (Some(_), false) => format!("segredos {name}/{group}: valem nas próximas abas"),
                };
            }
            (KeyCode::Char('d'), Some(group)) => {
                if prev != Some('d') {
                    self.confirm = Some('d');
                    self.msg = format!("apagar o grupo {group} e os segredos dele? d de novo confirma");
                } else {
                    self.vault_edit(&name, |g| {
                        g.remove(&group);
                    });
                    return self.open_groups(name, sel);
                }
            }
            _ => {}
        }
        self.mode = Mode::Groups(name, items, sel);
    }

    fn secrets_key(
        &mut self,
        k: KeyEvent,
        name: String,
        group: String,
        items: Vec<String>,
        mut sel: usize,
        mut shown: bool,
    ) {
        let prev = self.confirm.take();
        let key = items.get(sel).cloned();
        match (k.code, key) {
            _ if nav(&k, items.len(), &mut sel) => {}
            (KeyCode::Esc | KeyCode::Char('q'), _) => {
                self.open_groups(name, 0);
                if let Mode::Groups(_, groups, at) = &mut self.mode {
                    *at = groups.iter().position(|g| *g == group).unwrap_or(0);
                }
                return;
            }
            (KeyCode::Char('n'), _) => {
                self.ask(Prompt::NewSecret(name, group), String::new());
                return;
            }
            (KeyCode::Enter, Some(key)) => {
                self.ask(Prompt::SecretValue(name, group, key), String::new());
                return;
            }
            (KeyCode::Char('v'), _) => shown = !shown,
            (KeyCode::Char('d'), Some(key)) => {
                if prev != Some('d') {
                    self.confirm = Some('d');
                    self.msg = format!("apagar o segredo {key}? d de novo confirma");
                } else {
                    self.vault_edit(&name, |g| {
                        if let Some(g) = g.get_mut(&group) {
                            g.remove(&key);
                        }
                    });
                    return self.open_secrets(name, group, sel);
                }
            }
            _ => {}
        }
        self.mode = Mode::Secrets(name, group, items, sel, shown);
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
        self.rounds.clear();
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
        self.big.clear();
        self.draw_tabs(f, bar);
        self.draw_tree(f.buffer_mut(), side);
        let home = self.show_home();
        let mut cursor = match self.tabs.get_mut(self.active) {
            _ if home => {
                self.draw_home(main, f.buffer_mut());
                None
            }
            None => None,
            Some(Tab::Term(t)) => {
                // Antes do primeiro início entram os segredos do grupo da aba.
                let locked = match secret_env(&self.vaults, t) {
                    Ok(env) if t.pending() => {
                        t.env.extend(env);
                        None
                    }
                    Ok(_) => None,
                    Err(v) => Some(v).filter(|_| t.pending()),
                };
                match locked {
                    Some(v) => {
                        let text = format!(
                            "\n  Esta aba usa segredos do cofre \"{v}\", que está trancado.\n\n  Enter  digitar a senha do cofre\n  Esc    abrir a aba sem os segredos"
                        );
                        f.render_widget(Paragraph::new(text), main);
                        None
                    }
                    None => {
                        t.ensure(main.height, main.width, &self.tx);
                        render_term(t.parser.screen(), main, f.buffer_mut())
                    }
                }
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
        self.draw_status(f.buffer_mut(), status);
        if let Some(c) = self.draw_overlay(f) {
            cursor = Some(c);
        }
        // Janela aberta por cima: os títulos da tela inicial não podem vazar sobre ela.
        if !matches!(self.mode, Mode::Normal | Mode::Leader | Mode::Scroll) {
            let p = self.panel_rect;
            self.big.retain(|b| {
                b.y + b.rows <= p.y || b.y >= p.y + p.height || b.x >= p.x + p.width || b.x + b.max <= p.x
            });
        }
        if let Some((x, y, done)) = self.sel_btn {
            let label = if done { " copiado " } else { " copiar " };
            let st = self.button().add_modifier(Modifier::BOLD);
            f.buffer_mut().set_string(x, y, label, st);
            self.round(Rect::new(x, y, label.chars().count() as u16, 1), "botao");
        }
        self.cursor = cursor;
        if let Some(c) = cursor {
            f.set_cursor_position(c);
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
        // O começo da barra é o botão da tela inicial.
        const HOME: &str = " ⌂ ";
        self.home_hit = (area.x, area.x + 3);
        let mut start = 0;
        while start < self.active && width(start) + 3 > area.width as usize {
            start += 1;
        }
        self.tab_hits.clear();
        let mut x = area.x + 3;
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
                // Terminal é amarelo, arquivo é cinza; a aba ativa é a mais clara.
                let term = matches!(&self.tabs[i], Tab::Term(_));
                let (on, off) = match (term, self.pixels) {
                    (_, true) => {
                        let name = if term { "aba-terminal" } else { "aba-arquivo" };
                        let (on, off) = (self.theme.look(&format!("{name}:ativa")), self.theme.look(name));
                        (
                            (on.bg.unwrap_or(Color::Indexed(220)), on.fg.unwrap_or(Color::Black)),
                            (off.bg.unwrap_or(Color::Indexed(136)), off.fg.unwrap_or(Color::Black)),
                        )
                    }
                    (true, false) => ((Color::Indexed(220), Color::Black), (Color::Indexed(136), Color::Black)),
                    (false, false) => ((Color::Indexed(250), Color::Black), (Color::Indexed(243), Color::Black)),
                };
                let st = match (i == self.active && !self.home, color) {
                    (true, Some(c)) => Style::default().fg(Color::Black).bg(c).add_modifier(Modifier::BOLD),
                    (true, None) => Style::default().fg(on.1).bg(on.0).add_modifier(Modifier::BOLD),
                    (false, Some(c)) => Style::default().fg(c),
                    (false, None) => Style::default().fg(off.1).bg(off.0),
                };
                Span::styled(l.as_str(), st)
            })
            .collect();
        let home = match (self.pixels, self.show_home()) {
            // Na janela o ⌂ ativo é como uma aba ativa: fundo da área de baixo, na cor de destaque.
            (true, true) => Style::default()
                .bg(self.theme.look("janela").bg.unwrap_or(Color::Reset))
                .fg(self.tones().2)
                .add_modifier(Modifier::BOLD),
            (true, false) => Style::default().fg(self.tones().3),
            (false, true) => Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD),
            (false, false) => Style::default().add_modifier(Modifier::DIM),
        };
        spans.insert(0, Span::styled(HOME, home));
        spans.push(Span::raw(" + "));
        if self.pixels {
            if let Some(bg) = self.theme.look("barra").bg {
                f.buffer_mut().set_style(area, Style::default().bg(bg));
            }
        }
        f.render_widget(Paragraph::new(Line::from(spans)), area);
        // Só a janela alcança a área de transferência; no terminal, quem copia e cola é ele.
        (self.copy_hit, self.paste_hit) = ((0, 0), (0, 0));
        let mut end = area.x + area.width;
        if self.pixels && x + 3 + 17 <= end {
            let st = self.button();
            f.buffer_mut().set_string(end - 16, area.y, " copiar ", st);
            f.buffer_mut().set_string(end - 7, area.y, " colar ", st);
            self.round(Rect::new(end - 16, area.y, 8, 1), "botao");
            self.round(Rect::new(end - 7, area.y, 7, 1), "botao");
            self.copy_hit = (end - 16, end - 8);
            self.paste_hit = (end - 7, end);
            end -= 17;
        }
        // Compartilhar o projeto: à esquerda de copiar e colar (no terminal, no canto).
        self.share_hit = (0, 0);
        const SHARE: &str = " compartilhar ";
        let sw = SHARE.chars().count() as u16;
        if x + 3 + sw < end {
            f.buffer_mut().set_string(end - sw, area.y, SHARE, self.button());
            self.round(Rect::new(end - sw, area.y, sw, 1), "botao");
            self.share_hit = (end - sw, end);
            end -= sw + 1;
        }
        // Botões das extensões, à esquerda dos outros, só com um terminal à vista.
        self.chat_hits.clear();
        let mut right = end;
        if !self.show_home() && matches!(self.tabs.get(self.active), Some(Tab::Term(_))) {
            let st = self.button();
            for i in 0..self.chat.len() {
                let label = format!(" {} ", self.chat[i].ext);
                let w = label.chars().count() as u16;
                if x + 3 + w > right {
                    break;
                }
                f.buffer_mut().set_string(right - w, area.y, &label, st);
                self.round(Rect::new(right - w, area.y, w, 1), "botao");
                self.chat_hits.push((right - w, right, i));
                right -= w + 1;
            }
        }
    }

    fn draw_tree(&mut self, buf: &mut Buffer, area: Rect) {
        if area.width < 2 || area.height == 0 {
            return;
        }
        // Na janela a árvore é uma faixa de fundo próprio, sem traço separando.
        let side_bg = self.theme.look("lateral").bg.filter(|_| self.pixels);
        let (card, card_sel, accent, soft) = self.tones();
        let h = area.height as usize;
        let t = &mut self.tree;
        if t.sel < t.top {
            t.top = t.sel;
        } else if t.sel >= t.top + h {
            t.top = t.sel + 1 - h;
        }
        let w = area.width - 1;
        if let Some(bg) = side_bg {
            buf.set_style(area, Style::default().bg(bg));
        }
        let pad = u16::from(self.pixels);
        for row in 0..h {
            let y = area.y + row as u16;
            if side_bg.is_none() {
                buf[(area.x + w, y)]
                    .set_symbol("│")
                    .set_style(Style::default().add_modifier(Modifier::DIM));
            }
            let Some(n) = t.nodes.get(t.top + row) else { continue };
            let mark = match (n.is_dir, t.expanded.contains(&n.path)) {
                (true, true) => "▾ ",
                (true, false) => "▸ ",
                _ => "  ",
            };
            let selected = t.top + row == t.sel;
            let focused = self.focus == Focus::Tree;
            let mut st = Style::default();
            if self.pixels {
                // Seleção suave, com a marca de destaque quando a árvore tem o foco.
                if selected {
                    st = st.bg(if focused { card_sel } else { card });
                    buf.set_style(Rect::new(area.x, y, w, 1), st);
                    if focused {
                        buf.set_style(Rect::new(area.x, y, 1, 1), Style::default().bg(accent));
                    }
                }
                let indent = "  ".repeat(n.depth);
                let x = area.x + pad;
                let room = w.saturating_sub(pad) as usize;
                let name_st = if n.is_dir { st.fg(accent) } else { st };
                let (used, _) = buf.set_stringn(x, y, format!("{indent}{mark}"), room, st.fg(soft));
                buf.set_stringn(used, y, &n.name, room.saturating_sub((used - x) as usize), name_st);
                continue;
            }
            if n.is_dir {
                st = st.fg(Color::Blue).add_modifier(Modifier::BOLD);
            }
            if selected {
                let sel = if focused { Modifier::REVERSED } else { Modifier::UNDERLINED };
                st = st.add_modifier(sel);
                buf.set_style(Rect::new(area.x, y, w, 1), st);
            }
            let text = format!("{}{}{}", "  ".repeat(n.depth), mark, n.name);
            buf.set_stringn(area.x, y, text, w as usize, st);
        }
    }

    fn draw_status(&self, buf: &mut Buffer, area: Rect) {
        let foot = self.theme.look("rodape");
        let st = match (self.pixels, foot.bg, foot.fg) {
            (true, Some(bg), Some(fg)) => Style::default().bg(bg).fg(fg),
            _ => Style::default().add_modifier(Modifier::REVERSED),
        };
        buf.set_style(area, st);
        let left = match &self.mode {
            Mode::Form(_) => " Tab muda de campo · Enter confirma · Esc cancela".into(),
            Mode::Screen(_) => " Tab ou ↑↓ escolhe · Enter aciona · Esc fecha".into(),
            Mode::Leader => LEADER_HINT.into(),
            Mode::Help => " clique ou qualquer tecla fecha".into(),
            Mode::Normal | Mode::Scroll => self.status_text(),
            _ if !self.msg.is_empty() => format!(" {}", self.msg),
            _ => " ↑↓ escolhe · clique num botão, ou use a tecla que aparece ao lado dele".into(),
        };
        buf.set_stringn(area.x, area.y, &left, area.width as usize, st);
        let version = env!("CARGO_PKG_VERSION");
        let right = match ram_mb() {
            Some(mb) => format!("leve {version} · RAM {mb} MB · {} ", self.root.display()),
            None => format!("leve {version} · {} ", self.root.display()),
        };
        let (lw, rw) = (left.chars().count(), right.chars().count());
        if lw + rw + 2 <= area.width as usize {
            buf.set_string(area.x + area.width - rw as u16, area.y, right, st);
        }
    }

    /// Texto do rodapé quando não há janela aberta por cima.
    fn status_text(&self) -> String {
        match &self.mode {
            Mode::Scroll => " ROLAGEM  setas · PgUp/PgDn · g topo · outra tecla volta".into(),
            _ if !self.msg.is_empty() => format!(" {}", self.msg),
            _ if self.focus != Focus::Main => " Ctrl-A ? ajuda".into(),
            _ if self.show_home() => {
                if self.home_cmd_typing {
                    " comando que continua esta conversa (ex.: claude-strata) · Enter guarda · vazio volta a claude".into()
                } else if self.home_typing {
                    " Enter busca por palavras · Tab busca com IA · Esc limpa".into()
                } else {
                    " ↑↓ escolhe · ←→ troca de aba · Enter abre · / busca · c comando · a arquiva · d exclui · Ctrl-A ? ajuda".into()
                }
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
                Some(Tab::Term(t)) => {
                    // O código serve para continuar a mesma conversa fora do leve.
                    let mut s = match (t.kind, &t.claude_id) {
                        (Kind::Claude, Some(id)) if t.accounts.iter().any(|a| !a.id.is_empty()) =>
                            format!(" Claude · sessão {id}"),
                        (Kind::Codex, _) => " Codex · /resume para escolher uma conversa".into(),
                        (Kind::Claude, Some(id)) => {
                            let program = if t.program.trim().is_empty() { "claude" } else { t.program.trim() };
                            format!(" continuar esta conversa: {program} --resume {id}")
                        }
                        _ => " Ctrl-A ? ajuda".into(),
                    };
                    for account in &t.accounts {
                        s.push_str(&format!(" · {}: {}", account.service(), account.alias));
                    }
                    if let Some((v, g)) = &t.secrets {
                        s.push_str(&format!(" · segredos {v}/{g}"));
                    }
                    s
                }
                _ => " Ctrl-A ? ajuda".into(),
            },
        }
    }
}

/// Memória que o próprio leve ocupa agora, em MB (só no Linux).
fn ram_mb() -> Option<u64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages * 4096 / (1024 * 1024))
}

/// Endereço de navegador de um remoto do git: `git@host:dono/repo.git` e
/// `https://host/dono/repo.git` viram `https://host/dono/repo`.
fn web_link(remote: &str) -> Option<String> {
    let r = remote.trim().trim_end_matches('/');
    let r = r.strip_suffix(".git").unwrap_or(r);
    let rest = if let Some(rest) = r.strip_prefix("git@") {
        rest.replacen(':', "/", 1)
    } else if let Some(rest) = r.strip_prefix("ssh://git@") {
        rest.to_owned()
    } else {
        let rest = r.strip_prefix("https://").or_else(|| r.strip_prefix("http://"))?;
        // Tira usuário ou token que venha antes do @.
        rest.rsplit_once('@').map_or(rest, |(_, host)| host).to_owned()
    };
    rest.contains('/').then(|| format!("https://{rest}"))
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let (w, h) = (w.min(area.width), h.min(area.height));
    Rect::new(area.x + (area.width - w) / 2, area.y + (area.height - h) / 2, w, h)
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
        let mut next = App::new(path, app.tx.clone(), app.scan.clone());
        next.pixels = app.pixels;
        // Cofres abertos e conversas já lidas valem para qualquer workspace.
        next.vaults = std::mem::take(&mut app.vaults);
        next.sessions = std::mem::take(&mut app.sessions);
        next.loaded = app.loaded;
        let resume = app.resume.take();
        *app = next;
        if let Some((id, title)) = resume {
            app.resume_here(id, &title);
        }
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
    // `leve mcp` é o servidor MCP que as abas do Claude iniciam; não abre o editor.
    #[cfg(unix)]
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        return mcp::serve();
    }
    // `leve acordar` é chamado pelo temporizador do sistema, com o editor fechado.
    // `leve claude` é o `claude` digitado num terminal do leve (ver `plugins::shim_dir`).
    #[cfg(unix)]
    if std::env::args().nth(1).as_deref() == Some("claude") {
        plugins::claude(std::env::args_os().skip(2).collect());
    }
    #[cfg(unix)]
    if std::env::args().nth(1).as_deref() == Some("acordar") {
        return assist::run();
    }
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
    #[cfg(unix)]
    mcp::listen(tx.clone());
    #[cfg(unix)]
    if mcp::enabled() {
        mcp::register();
    }
    let mut app = App::new(root, tx.clone(), sessions::start(tx.clone()));
    #[cfg(unix)]
    if let Some(a) = app.access.as_ref().filter(|a| a.on) {
        if let Err(e) = web::listen(a.port, tx.clone()) {
            app.msg = format!("acesso externo: {e}");
        }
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

#[cfg(test)]
mod tests {
    use super::web_link;

    #[test]
    fn link_do_remoto() {
        let gh = Some("https://github.com/dono/repo".to_owned());
        assert_eq!(web_link("git@github.com:dono/repo.git"), gh);
        assert_eq!(web_link("https://github.com/dono/repo.git"), gh);
        assert_eq!(web_link("https://x-access-token:segredo@github.com/dono/repo"), gh);
        assert_eq!(web_link("ssh://git@github.com/dono/repo.git"), gh);
        assert_eq!(web_link("/caminho/local"), None);
    }
}
