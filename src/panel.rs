//! Janelas por cima da tela: painéis de lista e formulários. Tudo o que se faz
//! pelo teclado tem um botão ou um campo que o mouse alcança.

use std::path::Path;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, Clear, Paragraph};
use ratatui::Frame;

use crate::home::wrap;
use crate::skills::Status;
use crate::{auto, centered, plugins, skills, vault, App, Mode, Prompt, Tab, HELP};

pub struct Field {
    pub label: String,
    pub value: String,
    /// O que é digitado não aparece (senha, valor de segredo).
    pub masked: bool,
}

pub struct Form {
    pub ask: Prompt,
    pub title: String,
    pub hint: String,
    pub fields: Vec<Field>,
    pub focus: usize,
    pub error: String,
    /// Mostrar o que os campos escondidos têm.
    pub reveal: bool,
}

/// O que um clique no formulário alcança.
#[derive(Clone, Copy)]
pub enum Hit {
    Field(usize),
    Confirm,
    Cancel,
    Reveal,
    /// "Esqueci a senha", no formulário de abrir o cofre.
    Forgot,
}

impl Form {
    pub fn new(ask: Prompt, initial: String) -> Form {
        let name_rule = "Nome só com minúsculas, números e hífen.";
        let (title, hint, labels): (String, &str, Vec<(&str, bool)>) = match &ask {
            Prompt::Account(a, new) => (
                format!("{} · {}", a.service(), if *new { "Cadastrar conta" } else { "Editar apelido" }),
                if *new { "Depois de salvar, faça login na nova aba. Use um apelido como Pessoal ou Trabalho." }
                else { "O apelido identifica a conta ao abrir uma aba." },
                vec![("Apelido", false)],
            ),
            Prompt::Rename => ("Renomear a guia".into(), "", vec![("Nome", false)]),
            Prompt::Find => (
                "Buscar no arquivo".into(),
                "Enter com o campo vazio repete a última busca.",
                vec![("Texto", false)],
            ),
            Prompt::NewSkill => (
                "Nova skill".into(),
                "Nome e categoria só com minúsculas, números e hífen. A categoria é opcional.",
                vec![("Nome", false), ("Categoria", false)],
            ),
            Prompt::NewAgent => ("Novo agente".into(), name_rule, vec![("Nome", false)]),
            Prompt::NewRoutine => ("Nova rotina".into(), name_rule, vec![("Nome", false)]),
            Prompt::AddPlugin => (
                "Adicionar plugin do git".into(),
                "Cole o endereço do repositório (https ou ssh). O clone roda numa aba, à vista.",
                vec![("Endereço git", false)],
            ),
            Prompt::StoreRepo => (
                "Instalar do GitHub".into(),
                "Cole o endereço do repositório, ou só dono/repositório. Ele é clonado numa aba, à vista. Instale só o que vem de quem você confia.",
                vec![("Repositório", false)],
            ),
            Prompt::OpenPath => (
                "Abrir outra pasta".into(),
                "Caminho da pasta do projeto. O ~ vale como a sua pasta de usuário.",
                vec![("Pasta", false)],
            ),
            Prompt::NewFile => (
                "Novo arquivo".into(),
                "Termine o nome com / para criar uma pasta.",
                vec![("Nome", false)],
            ),
            Prompt::RenameFile => ("Renomear".into(), "", vec![("Novo nome", false)]),
            Prompt::Unlock(v, _) => (
                format!("Abrir o cofre {v}"),
                "A senha não é gravada. O cofre fica aberto até você fechar o leve.",
                vec![("Senha do cofre", true)],
            ),
            Prompt::Wake => (
                "Quando o assistente acorda".into(),
                "Vale para esta pasta de trabalho. Cada despertar gasta um pouco do seu plano do Claude.",
                vec![
                    ("Acorda a cada (ex.: 2m, 30m, 1h; vazio = nunca)", false),
                    ("Dorme entre (ex.: 22:00-07:00; vazio = não dorme)", false),
                    ("Acordar também com o leve fechado: sim ou não", false),
                ],
            ),
            Prompt::Access => (
                "Acesso de outros agentes".into(),
                "MCP do assistente em http://127.0.0.1:PORTA/mcp. O token fica no cofre (grupo leve-mcp) e só vale com ele aberto.",
                vec![
                    ("Ligado: sim ou não", false),
                    ("Cofre que guarda o token (precisa estar aberto)", false),
                    ("Porta", false),
                    ("Origens de navegador liberadas: * para todas, ou uma lista com vírgulas", false),
                    ("Pastas de trabalho liberadas, separadas por vírgula", false),
                ],
            ),
            Prompt::ResetVault(v) => (
                format!("Redefinir o cofre {v}"),
                "Sem a senha não há como recuperar os segredos. Redefinir APAGA tudo o que está neste cofre e cria um vazio, com a senha nova.",
                vec![("Para confirmar, digite o nome do cofre", false), ("Senha nova (mínimo 8 caracteres)", true), ("Repita a senha", true)],
            ),
            Prompt::NewVault => (
                "Novo cofre".into(),
                "Os segredos ficam cifrados com esta senha, só neste computador. Senha esquecida não tem recuperação.",
                vec![("Nome do cofre", false), ("Senha (mínimo 8 caracteres)", true), ("Repita a senha", true)],
            ),
            Prompt::NewGroup(v) => (
                format!("Novo grupo no cofre {v}"),
                "Um grupo junta os segredos de um ambiente, como producao ou testes.",
                vec![("Nome do grupo", false)],
            ),
            Prompt::NewSecret(v, g) => (
                format!("Novo segredo em {v}/{g}"),
                "O nome vira a variável de ambiente das abas que usam este grupo.",
                vec![("Nome da variável (ex.: API_KEY)", false), ("Valor", true)],
            ),
            Prompt::SecretValue(v, g, k) => (
                format!("Valor de {k} em {v}/{g}"),
                "Fica cifrado no cofre. Um agente que usa este segredo nunca recebe o valor.",
                vec![("Valor", true)],
            ),
        };
        let mut fields: Vec<Field> = labels
            .into_iter()
            .map(|(label, masked)| Field { label: label.to_owned(), value: String::new(), masked })
            .collect();
        fields[0].value = initial;
        Form { ask, title, hint: hint.to_owned(), fields, focus: 0, error: String::new(), reveal: false }
    }
}

/// Painel de lista: linhas com nome e detalhe, e os botões do que dá para fazer.
struct Panel {
    title: String,
    hint: String,
    empty: String,
    /// (nome, detalhe, apagada)
    rows: Vec<(String, String, bool)>,
    buttons: Vec<(&'static str, KeyCode)>,
}

fn key_name(k: KeyCode) -> String {
    match k {
        KeyCode::Enter => "Enter".into(),
        KeyCode::Esc => "Esc".into(),
        KeyCode::Char(' ') => "espaço".into(),
        KeyCode::Char(c) => c.to_string(),
        _ => String::new(),
    }
}

const ENTER: KeyCode = KeyCode::Enter;
const ESC: KeyCode = KeyCode::Esc;
const fn key(c: char) -> KeyCode {
    KeyCode::Char(c)
}

impl App {
    pub(crate) fn ask(&mut self, ask: Prompt, initial: String) {
        self.mode = Mode::Form(Form::new(ask, initial));
    }

    pub(crate) fn form_key(&mut self, k: KeyEvent, mut form: Form) {
        let n = form.fields.len();
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match k.code {
            KeyCode::Esc => return,
            KeyCode::Enter if form.focus + 1 < n => form.focus += 1,
            KeyCode::Enter => return self.submit(form),
            KeyCode::Tab | KeyCode::Down => form.focus = (form.focus + 1) % n,
            KeyCode::BackTab | KeyCode::Up => form.focus = (form.focus + n - 1) % n,
            KeyCode::Backspace => {
                form.fields[form.focus].value.pop();
            }
            KeyCode::Char(c) if !ctrl => form.fields[form.focus].value.push(c),
            _ => {}
        }
        self.mode = Mode::Form(form);
    }

    pub(crate) fn form_click(&mut self, x: u16, y: u16) {
        let inside = |r: &Rect| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height;
        let Some(&(_, hit)) = self.form_hits.iter().find(|(r, _)| inside(r)) else { return };
        let Mode::Form(mut form) = std::mem::replace(&mut self.mode, Mode::Normal) else { return };
        match hit {
            Hit::Cancel => return,
            Hit::Confirm => return self.submit(form),
            Hit::Field(i) => form.focus = i,
            Hit::Reveal => form.reveal = !form.reveal,
            Hit::Forgot => {
                if let Prompt::Unlock(name, _) = &form.ask {
                    return self.ask(Prompt::ResetVault(name.clone()), String::new());
                }
            }
        }
        self.mode = Mode::Form(form);
    }

    /// Confirma o formulário; se algo não serve, ele continua aberto com o motivo.
    fn submit(&mut self, mut form: Form) {
        let values: Vec<String> = form.fields.iter().map(|f| f.value.clone()).collect();
        if let Err(e) = self.commit(&form.ask, &values) {
            form.error = e;
            self.mode = Mode::Form(form);
        }
    }

    fn commit(&mut self, ask: &Prompt, v: &[String]) -> Result<(), String> {
        let first = v[0].as_str();
        let made = match ask {
            Prompt::Account(a, new) => {
                let account = a.save(first)?;
                if *new {
                    self.open_term(account.kind, None, vec![account]);
                } else {
                    for tab in &mut self.tabs {
                        if let Tab::Term(t) = tab {
                            t.refresh_accounts();
                        }
                    }
                    self.manage_accounts();
                }
                return Ok(());
            }
            Prompt::Rename => {
                let name = first.trim();
                if name.is_empty() {
                    return Err("o nome não pode ficar vazio".into());
                }
                if let Some(t) = self.active_term() {
                    t.name = name.to_owned();
                }
                return Ok(());
            }
            Prompt::Find => {
                if !first.is_empty() {
                    self.last_find = first.to_owned();
                }
                if let Some(Tab::File(d)) = self.tabs.get_mut(self.active) {
                    if !d.find(&self.last_find) {
                        self.msg = "não encontrado".into();
                    }
                }
                return Ok(());
            }
            Prompt::AddPlugin | Prompt::StoreRepo => {
                let url = if matches!(ask, Prompt::StoreRepo) { plugins::github_url(first)? } else { first.to_owned() };
                let (name, argv, cwd) = plugins::clone_cmd(&url)?;
                self.run_in_term(format!("instala {name}"), argv, cwd);
                return Ok(());
            }
            Prompt::OpenPath => {
                self.go_to(first.trim());
                return if self.switch.is_some() { Ok(()) } else { Err(std::mem::take(&mut self.msg)) };
            }
            Prompt::Unlock(name, list) => {
                let opened = vault::open(name, first)?;
                self.vaults.insert(name.clone(), opened);
                if *list {
                    self.open_groups(name.clone(), 0);
                }
                return Ok(());
            }
            #[cfg(not(unix))]
            Prompt::Access | Prompt::Wake => return Err("só em Linux e macOS".into()),
            #[cfg(unix)]
            Prompt::Wake => {
                use crate::assist;
                let every = match first.trim() {
                    "" => 0,
                    t => crate::auto::seconds(t).filter(|s| *s >= 60).ok_or("escreva o intervalo assim: 2m, 30m, 1h (mínimo 1m)")?,
                };
                let sleep = assist::parse_sleep(&v[1])?;
                let closed = matches!(v[2].trim().to_lowercase().as_str(), "sim" | "s");
                let cfg = assist::Cfg { every, sleep, closed };
                self.assist = cfg.clone();
                assist::save(&self.root, &cfg)?;
                self.msg = match (every, closed) {
                    (0, _) => "o assistente não acorda sozinho nesta pasta".into(),
                    (_, true) => format!("o assistente acorda a cada {}, também com o leve fechado", first.trim()),
                    (_, false) => format!("o assistente acorda a cada {}, com o leve aberto", first.trim()),
                };
                return Ok(());
            }
            #[cfg(unix)]
            Prompt::Access => {
                use crate::web;
                let on = matches!(first.trim().to_lowercase().as_str(), "sim" | "s" | "ligado");
                let list = |text: &str| -> Vec<String> {
                    text.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect()
                };
                let vault_name = v[1].trim().to_owned();
                let port: u16 = v[2].trim().parse().ok().filter(|p| *p >= 1024).ok_or("a porta é um número de 1024 a 65535")?;
                let mut folders = Vec::new();
                for f in list(&v[4]) {
                    let path = std::fs::canonicalize(&f).map_err(|_| format!("não achei a pasta {f}"))?;
                    folders.push(path);
                }
                if on && folders.is_empty() {
                    return Err("libere pelo menos uma pasta de trabalho".into());
                }
                if on {
                    let Some(vt) = self.vaults.get_mut(&vault_name) else {
                        return Err(format!("abra o cofre {vault_name} antes (Ctrl-A l): é ele que guarda o token"));
                    };
                    let group = vt.groups.entry(web::GROUP.into()).or_default();
                    if !group.contains_key(web::KEY) {
                        group.insert(web::KEY.into(), web::new_token());
                        vt.save()?;
                    }
                }
                let access = web::Access { on, vault: vault_name.clone(), port, origins: list(&v[3]), folders };
                web::save(&access)?;
                self.access = Some(access);
                if on {
                    web::listen(port, self.tx.clone())?;
                    self.msg = format!("acesso ligado em http://127.0.0.1:{port}/mcp · o token está no cofre {vault_name}, grupo {}", web::GROUP);
                } else {
                    web::stop();
                    self.msg = "acesso externo desligado".into();
                }
                return Ok(());
            }
            Prompt::ResetVault(name) => {
                if first.trim() != name {
                    return Err(format!("digite {name} no primeiro campo para confirmar"));
                }
                if v[1] != v[2] {
                    return Err("as duas senhas não são iguais".into());
                }
                // Confere a senha nova antes de apagar: não pode sobrar a pessoa sem cofre nenhum.
                if v[1].chars().count() < vault::MIN_PASSWORD {
                    return Err(format!("a senha precisa de pelo menos {} caracteres", vault::MIN_PASSWORD));
                }
                vault::remove(name)?;
                self.vaults.remove(name);
                if self.pick.as_ref().is_some_and(|(v, _)| v == name) {
                    self.pick = None;
                }
                let created = vault::create(name, &v[1])?;
                self.vaults.insert(name.clone(), created);
                self.open_groups(name.clone(), 0);
                self.msg = "cofre redefinido: está vazio, com a senha nova".into();
                return Ok(());
            }
            Prompt::NewVault => {
                let name = first.trim();
                vault::valid_name(name)?;
                if v[1] != v[2] {
                    return Err("as duas senhas não são iguais".into());
                }
                let created = vault::create(name, &v[1])?;
                self.vaults.insert(name.to_owned(), created);
                self.open_groups(name.to_owned(), 0);
                self.msg = "cofre criado: agora crie um grupo para guardar os segredos".into();
                return Ok(());
            }
            Prompt::NewGroup(name) => {
                let group = first.trim().to_owned();
                vault::valid_name(&group)?;
                self.vault_edit(name, |g| {
                    g.entry(group.clone()).or_default();
                });
                self.open_groups(name.clone(), 0);
                if let Mode::Groups(_, items, sel) = &mut self.mode {
                    *sel = items.iter().position(|g| *g == group).unwrap_or(0);
                }
                return Ok(());
            }
            Prompt::NewSecret(name, group) | Prompt::SecretValue(name, group, _) => {
                let (key, value) = match ask {
                    Prompt::SecretValue(_, _, k) => (k.clone(), first),
                    _ => (first.trim().to_owned(), v[1].as_str()),
                };
                vault::valid_key(&key)?;
                if value.is_empty() {
                    return Err("o valor não pode ficar vazio".into());
                }
                self.vault_edit(name, |g| {
                    g.entry(group.clone()).or_default().insert(key.clone(), value.to_owned());
                });
                self.open_secrets(name.clone(), group.clone(), 0);
                if let Mode::Secrets(_, _, items, sel, _) = &mut self.mode {
                    *sel = items.iter().position(|k| *k == key).unwrap_or(0);
                }
                return Ok(());
            }
            Prompt::NewFile | Prompt::RenameFile => {
                let name = first.trim();
                let sel = self.tree.selected().map(|n| (n.path.clone(), n.is_dir));
                if name.is_empty() || name.split('/').any(|p| p == "..") {
                    return Err("nome inválido".into());
                }
                if matches!(ask, Prompt::RenameFile) {
                    let Some((old, _)) = sel else { return Ok(()) };
                    let new = old.with_file_name(name);
                    if new.exists() {
                        return Err("já existe um com esse nome".into());
                    }
                    std::fs::rename(&old, &new).map_err(|e| format!("não renomeei: {e}"))?;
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
                    self.tree.rebuild();
                    return Ok(());
                }
                // Novo: dentro da pasta selecionada, ou ao lado do arquivo selecionado.
                let dir = match sel {
                    Some((p, true)) => p,
                    Some((p, false)) => p.parent().map(Path::to_path_buf).unwrap_or(self.root.clone()),
                    None => self.root.clone(),
                };
                let path = dir.join(name);
                if name.ends_with('/') {
                    std::fs::create_dir_all(&path).map_err(|e| format!("não criei: {e}"))?;
                    self.tree.rebuild();
                    return Ok(());
                }
                path.parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|()| std::fs::File::create_new(&path).map(|_| path))
                    .map_err(|e| format!("não criei: {e}"))
            }
            Prompt::NewSkill => skills::create(first.trim(), v.get(1).map_or("", |c| c.trim())),
            Prompt::NewAgent => auto::create_agent(&self.root, first.trim()),
            Prompt::NewRoutine => auto::create_routine(&self.root, first.trim()),
        };
        self.open_file(made?, true);
        self.tree.rebuild();
        Ok(())
    }

    /// Desenha a janela do modo atual; devolve onde fica o cursor de texto, se houver.
    pub(crate) fn draw_overlay(&mut self, f: &mut Frame) -> Option<(u16, u16)> {
        self.list_hit = None;
        self.btn_hits.clear();
        self.form_hits.clear();
        let mode = std::mem::replace(&mut self.mode, Mode::Normal);
        let mut cursor = None;
        match &mode {
            Mode::Form(form) => cursor = self.draw_form(f, form),
            Mode::Screen(s) => cursor = self.draw_screen(f, s),
            Mode::Help => {
                // Do tamanho do texto, com um espaço de cada lado, como os outros painéis.
                let w = HELP.lines().map(|l| l.chars().count()).max().unwrap_or(0) as u16 + 4;
                let h = HELP.lines().count() as u16 + 2;
                let area = centered(f.area(), w, h);
                self.panel_rect = area;
                f.render_widget(Clear, area);
                self.rounds.retain(|(r, _)| !r.intersects(area));
                self.round(area, "painel");
                let (bg, _, _, soft) = self.tones();
                let edge = if self.pixels { bg } else { soft };
                let title = format!(" sobre · leve {} ", env!("CARGO_PKG_VERSION"));
                let block = Block::bordered()
                    .style(Style::default().bg(bg))
                    .border_style(Style::default().fg(edge))
                    .title(title)
                    .title_style(Style::default().fg(Color::Reset).add_modifier(Modifier::BOLD));
                let inner = block.inner(area);
                f.render_widget(block, area);
                let text = Rect { x: inner.x + 1, width: inner.width.saturating_sub(1), ..inner };
                f.render_widget(Paragraph::new(HELP), text);
            }
            Mode::Normal | Mode::Leader | Mode::Scroll => {}
            _ => {
                let (panel, sel) = self.panel(&mode);
                self.draw_panel(f, panel, sel);
            }
        }
        self.mode = mode;
        cursor
    }

    /// O painel de cada lista: o que ela mostra e os botões dela.
    fn panel(&self, mode: &Mode) -> (Panel, usize) {
        let close = ("Fechar", ESC);
        let back = ("Voltar", ESC);
        match mode {
            Mode::Skills(items, sel) => {
                let dir = skills::library_dir().map(|d| d.display().to_string()).unwrap_or_default();
                let rows = items
                    .iter()
                    .map(|s| {
                        let mark = match s.status {
                            Status::On => "●",
                            Status::Off => "○",
                            Status::Global => "∞",
                        };
                        let category = if s.category.is_empty() { String::new() } else { format!("{}/", s.category) };
                        (format!("{mark} {category}{}", s.name), s.desc.clone(), s.status == Status::Global)
                    })
                    .collect();
                let panel = Panel {
                    title: "Biblioteca de skills".into(),
                    hint: "● ligada neste projeto   ○ desligada   ∞ vale em todo projeto   categoria/nome".into(),
                    empty: format!("Nenhuma skill ainda.\nCrie a primeira com o botão Nova; ela fica em {dir}."),
                    rows,
                    buttons: vec![("Ligar ou desligar", ENTER), ("Ver", key('v')), ("Nova", key('n')), close],
                };
                (panel, *sel)
            }
            Mode::Plugins(items, sel) => {
                let rows = items
                    .iter()
                    .map(|p| {
                        let label = p.label();
                        let (name, rest) = label.split_once("  ").unwrap_or((&label, ""));
                        (name.to_owned(), rest.to_owned(), false)
                    })
                    .collect();
                let panel = Panel {
                    title: "Plugins e extensões instalados".into(),
                    hint: "O que está instalado neste computador. A loja tem extensões prontas.".into(),
                    empty: "Nenhum plugin ainda.\nAbra a loja, ou adicione um repositório git.".into(),
                    rows,
                    buttons: vec![
                        ("Abrir a pasta", ENTER),
                        ("Loja", key('l')),
                        ("Adicionar do git", key('a')),
                        ("Atualizar", key('u')),
                        ("Apagar", key('d')),
                        close,
                    ],
                };
                (panel, *sel)
            }
            Mode::Accounts(items, sel, opening) => {
                let picking = opening.is_some();
                let panel = Panel {
                    title: if picking { format!("Qual conta do {} quer usar?", items[0].service()) }
                        else { "Contas do Claude e do Codex".into() },
                    hint: if picking { "A escolha vale só para esta aba.".into() }
                        else { "As contas principais usam o login atual. Cadastre outra conta ou edite o apelido.".into() },
                    empty: String::new(),
                    rows: items.iter().map(|a| (a.alias.clone(), a.service().into(), false)).collect(),
                    buttons: if picking { vec![("Usar nesta aba", ENTER), ("Cancelar", ESC)] }
                        else { vec![("Abrir", ENTER), ("Novo Claude", key('c')), ("Novo Codex", key('z')), ("Editar apelido", key('r')), close] },
                };
                (panel, *sel)
            }
            Mode::Agents(items, sel) => {
                let panel = Panel {
                    title: "Agentes".into(),
                    hint: "Agentes do Claude Code deste projeto e os de todo projeto (apagados).".into(),
                    empty: "Nenhum agente ainda.\nO botão Novo cria um em .claude/agents deste projeto.".into(),
                    rows: items.iter().map(|a| (a.name.clone(), a.desc.clone(), a.global)).collect(),
                    buttons: vec![("Abrir no Claude", ENTER), ("Editar", key('v')), ("Novo", key('n')), close],
                };
                (panel, *sel)
            }
            Mode::Routines(items, sel) => {
                let panel = Panel {
                    title: "Rotinas".into(),
                    hint: "Pedidos ou comandos que rodam quando você manda ou de tempos em tempos.".into(),
                    empty: "Nenhuma rotina ainda.\nO botão Nova cria uma em .leve/rotinas deste projeto.".into(),
                    rows: items.iter().map(|r| (r.name.clone(), r.label(), false)).collect(),
                    buttons: vec![("Rodar agora", ENTER), ("Editar", key('v')), ("Nova", key('n')), close],
                };
                (panel, *sel)
            }
            Mode::Commands(items, sel) => {
                let panel = Panel {
                    title: "Comandos das extensões".into(),
                    hint: "O que as extensões instaladas fazem. Clique duas vezes para rodar numa aba.".into(),
                    empty: "Nenhuma extensão com comandos.\nA loja (Ctrl-A j) tem extensões prontas.".into(),
                    rows: items.iter().map(|c| (c.title.clone(), format!("extensão {}", c.ext), false)).collect(),
                    buttons: vec![("Rodar", ENTER), close],
                };
                (panel, *sel)
            }
            Mode::Workspaces(items, sel) => {
                let rows = items
                    .iter()
                    .map(|p| {
                        let here = *p == self.root;
                        (p.display().to_string(), if here { "aberto agora".into() } else { String::new() }, here)
                    })
                    .collect();
                let panel = Panel {
                    title: "Workspaces".into(),
                    hint: "Pastas de projeto já usadas, da mais recente para a mais antiga.".into(),
                    empty: "Nenhum workspace usado ainda.\nO botão Outra pasta abre um projeto pelo caminho.".into(),
                    rows,
                    buttons: vec![("Abrir", ENTER), ("Outra pasta", key('n')), close],
                };
                (panel, *sel)
            }
            Mode::Store(items, sel) => {
                let rows = items
                    .iter()
                    .map(|i| {
                        let name = format!("{} {}", if i.installed { "●" } else { "○" }, i.name);
                        match &i.refused {
                            Some(why) => (name, format!("não pode ser instalada: {why}"), true),
                            None => (name, i.desc.clone(), false),
                        }
                    })
                    .collect();
                let panel = Panel {
                    title: "Loja de extensões".into(),
                    hint: "● instalada   ○ disponível. Clique duas vezes numa extensão para instalar e usar.".into(),
                    empty: "O catálogo está vazio.\nUse o botão Atualizar o catálogo.".into(),
                    rows,
                    buttons: vec![
                        ("Instalar e usar", ENTER),
                        ("Atualizar esta", key('a')),
                        ("Instalar do GitHub", key('g')),
                        ("Atualizar o catálogo", key('u')),
                        ("Instalados", key('i')),
                        close,
                    ],
                };
                (panel, *sel)
            }
            Mode::Vaults(items, sel) => {
                let rows = items
                    .iter()
                    .map(|v| {
                        let open = self.vaults.contains_key(v);
                        let state = if open { "aberto" } else { "trancado: abrir pede a senha" };
                        (v.clone(), state.to_owned(), !open)
                    })
                    .collect();
                let panel = Panel {
                    title: "Cofres".into(),
                    hint: "Um cofre guarda senhas e chaves cifradas neste computador. Abra um para ver os grupos de segredos.".into(),
                    empty: "Nenhum cofre ainda.\nCrie o primeiro com o botão Novo cofre.".into(),
                    rows,
                    buttons: vec![
                        ("Abrir", ENTER),
                        ("Novo cofre", key('n')),
                        ("Trancar", key('t')),
                        ("Apagar", key('d')),
                        close,
                    ],
                };
                (panel, *sel)
            }
            Mode::Groups(name, items, sel) => {
                let vault = self.vaults.get(name);
                let rows = items
                    .iter()
                    .map(|g| {
                        let used = self.pick.as_ref().is_some_and(|(v, p)| v == name && p == g);
                        let n = vault.and_then(|v| v.groups.get(g)).map_or(0, |g| g.len());
                        let detail = format!("{n} segredo(s){}", if used { " · em uso nas abas novas" } else { "" });
                        (format!("{} {g}", if used { "●" } else { "○" }), detail, false)
                    })
                    .collect();
                let panel = Panel {
                    title: format!("Cofres › {name}"),
                    hint: "Grupos de segredos. O grupo marcado com ● entra como variáveis de ambiente nas abas de terminal e do Claude abertas depois.".into(),
                    empty: "Nenhum grupo ainda.\nCrie um com o botão Novo grupo (por exemplo: producao, testes).".into(),
                    rows,
                    buttons: vec![
                        ("Ver os segredos", ENTER),
                        ("Usar nas abas", key('s')),
                        ("Novo grupo", key('n')),
                        ("Apagar", key('d')),
                        back,
                    ],
                };
                (panel, *sel)
            }
            Mode::Secrets(name, group, items, sel, shown) => {
                let values = self.vaults.get(name).and_then(|v| v.groups.get(group));
                let rows = items
                    .iter()
                    .map(|k| {
                        let value = values.and_then(|g| g.get(k)).filter(|_| *shown);
                        (k.clone(), value.map_or("••••••••", String::as_str).to_owned(), false)
                    })
                    .collect();
                let panel = Panel {
                    title: format!("Cofres › {name} › {group}"),
                    hint: "Cada segredo vira uma variável de ambiente com este nome.".into(),
                    empty: "Nenhum segredo ainda.\nCrie um com o botão Novo segredo.".into(),
                    rows,
                    buttons: vec![
                        ("Novo segredo", key('n')),
                        ("Trocar o valor", ENTER),
                        (if *shown { "Esconder os valores" } else { "Mostrar os valores" }, key('v')),
                        ("Apagar", key('d')),
                        back,
                    ],
                };
                (panel, *sel)
            }
            Mode::Normal | Mode::Leader | Mode::Scroll | Mode::Help | Mode::Form(_) | Mode::Screen(_) => (
                Panel { title: String::new(), hint: String::new(), empty: String::new(), rows: Vec::new(), buttons: Vec::new() },
                0,
            ),
        }
    }

    /// Botões em linha, quebrando quando não cabem. Devolve as linhas usadas.
    fn draw_buttons(&mut self, f: &mut Frame, area: Rect, buttons: &[(String, String)], draw: bool) -> u16 {
        let (_, _, _, soft) = self.tones();
        let chip = self.button();
        let (mut x, mut line) = (area.x, 0u16);
        for (i, (label, hotkey)) in buttons.iter().enumerate() {
            let hot = if hotkey.is_empty() { String::new() } else { format!("{hotkey} ") };
            let w = (label.chars().count() + hot.chars().count() + 2) as u16;
            if x > area.x && x + w > area.x + area.width {
                (x, line) = (area.x, line + 1);
            }
            if draw && line < area.height {
                let y = area.y + line;
                let buf = f.buffer_mut();
                buf.set_string(x, y, format!(" {label} "), chip);
                buf.set_string(x + w - hot.chars().count() as u16, y, &hot, chip.fg(soft));
                self.round(Rect::new(x, y, w, 1), "botao");
                self.chip_hits.push((Rect::new(x, y, w, 1), i));
            }
            x += w + 1;
        }
        line + 1
    }

    fn draw_panel(&mut self, f: &mut Frame, p: Panel, sel: usize) {
        let (bg, row_sel, accent, soft) = self.tones();
        let full = f.area();
        let w = full.width.saturating_sub(6).clamp(20, 100).min(full.width);
        let inner_w = w.saturating_sub(4);
        let hint = wrap(&p.hint, inner_w as usize, 2);
        let buttons: Vec<(String, String)> =
            p.buttons.iter().map(|(label, k)| ((*label).to_owned(), key_name(*k))).collect();
        self.chip_hits.clear();
        let blines = self.draw_buttons(f, Rect::new(0, 0, inner_w, 0), &buttons, false);
        let fixed = 2 + hint.len() as u16 + 1 + 1 + blines;
        let h = (p.rows.len().max(8) as u16 + fixed).min(full.height.saturating_sub(2)).max(fixed.min(full.height));
        let area = centered(full, w, h);
        f.render_widget(Clear, area);
        // Na janela o painel é uma superfície de cantos redondos, sem moldura de traços.
        let edge = if self.pixels { bg } else { soft };
        // O que ficou por baixo do painel não tem mais canto para arredondar.
        self.rounds.retain(|(r, _)| !r.intersects(area));
        self.round(area, "painel");
        let block = Block::bordered()
            .style(Style::default().bg(bg))
            .border_style(Style::default().fg(edge))
            .title(format!(" {} ", p.title))
            .title_style(Style::default().fg(Color::Reset).add_modifier(Modifier::BOLD));
        let inner = block.inner(area);
        f.render_widget(block, area);
        let (x, mut y) = (inner.x + 1, inner.y);
        for line in &hint {
            f.buffer_mut().set_stringn(x, y, line, inner_w as usize, Style::default().fg(soft));
            y += 1;
        }
        y += 1;
        let bottom = inner.y + inner.height;
        let rows = Rect::new(inner.x, y, inner.width, bottom.saturating_sub(y + 1 + blines));
        let top = (sel + 1).saturating_sub(rows.height as usize);
        if p.rows.is_empty() {
            f.render_widget(Paragraph::new(p.empty).style(Style::default().fg(soft)), Rect { x, width: inner_w, ..rows });
        }
        let name_w = p.rows.iter().map(|r| r.0.chars().count()).max().unwrap_or(0).min(34) as u16;
        let buf = f.buffer_mut();
        for (i, (name, detail, dim)) in p.rows.iter().enumerate().skip(top).take(rows.height as usize) {
            let ry = rows.y + (i - top) as u16;
            let mut st = Style::default();
            if i == sel {
                st = st.bg(row_sel).add_modifier(Modifier::BOLD);
                buf.set_style(Rect::new(rows.x, ry, rows.width, 1), Style::default().bg(row_sel));
                buf.set_style(Rect::new(rows.x, ry, 1, 1), Style::default().bg(accent));
            }
            if *dim {
                st = st.fg(soft);
            }
            buf.set_stringn(x + 1, ry, name, name_w as usize, st);
            let dx = x + 1 + name_w + 2;
            let room = (rows.x + rows.width).saturating_sub(dx + 1) as usize;
            buf.set_stringn(dx, ry, detail, room, Style::default().fg(soft));
        }
        let msg_y = bottom.saturating_sub(blines + 1);
        f.buffer_mut().set_stringn(x, msg_y, &self.msg, inner_w as usize, Style::default().fg(Color::Yellow));
        self.draw_buttons(f, Rect::new(x, bottom.saturating_sub(blines), inner_w, blines), &buttons, true);
        self.btn_hits = self.chip_hits.iter().map(|(r, i)| (*r, p.buttons[*i].1)).collect();
        self.list_hit = Some((rows, top));
        self.panel_rect = area;
    }

    fn draw_form(&mut self, f: &mut Frame, form: &Form) -> Option<(u16, u16)> {
        let (bg, field_bg, accent, soft) = self.tones();
        let full = f.area();
        let w = full.width.saturating_sub(4).clamp(20, 72).min(full.width);
        let inner_w = w.saturating_sub(4);
        let hint = if form.hint.is_empty() { Vec::new() } else { wrap(&form.hint, inner_w as usize, 3) };
        let masked = form.fields.iter().any(|f| f.masked);
        let mut buttons = vec![("Confirmar".to_owned(), "Enter".to_owned()), ("Cancelar".into(), "Esc".into())];
        if masked {
            buttons.push((if form.reveal { "Esconder o que digitei" } else { "Mostrar o que digitei" }.into(), String::new()));
        }
        if matches!(form.ask, Prompt::Unlock(..)) {
            buttons.push(("Esqueci a senha".into(), String::new()));
        }
        self.chip_hits.clear();
        let blines = self.draw_buttons(f, Rect::new(0, 0, inner_w, 0), &buttons, false);
        let gap = u16::from(!hint.is_empty());
        let h = (2 + hint.len() as u16 + gap + form.fields.len() as u16 * 3 + 1 + blines).min(full.height);
        let area = centered(full, w, h);
        f.render_widget(Clear, area);
        // Na janela o painel é uma superfície de cantos redondos, sem moldura de traços.
        let edge = if self.pixels { bg } else { soft };
        // O que ficou por baixo do painel não tem mais canto para arredondar.
        self.rounds.retain(|(r, _)| !r.intersects(area));
        self.round(area, "painel");
        let block = Block::bordered()
            .style(Style::default().bg(bg))
            .border_style(Style::default().fg(edge))
            .title(format!(" {} ", form.title))
            .title_style(Style::default().fg(Color::Reset).add_modifier(Modifier::BOLD));
        let inner = block.inner(area);
        f.render_widget(block, area);
        let (x, mut y) = (inner.x + 1, inner.y);
        let buf = f.buffer_mut();
        for line in &hint {
            buf.set_stringn(x, y, line, inner_w as usize, Style::default().fg(soft));
            y += 1;
        }
        y += gap;
        let mut cursor = None;
        let mut round = Vec::new();
        for (i, field) in form.fields.iter().enumerate() {
            let focused = i == form.focus;
            let label = Style::default().fg(if focused { Color::Reset } else { soft });
            buf.set_stringn(x, y, &field.label, inner_w as usize, label);
            let line = Rect::new(x, y + 1, inner_w, 1);
            buf.set_style(line, Style::default().bg(field_bg));
            round.push(line);
            if focused {
                buf.set_style(Rect::new(x, y + 1, 1, 1), Style::default().bg(accent));
            }
            let text = if field.masked && !form.reveal {
                "•".repeat(field.value.chars().count())
            } else {
                field.value.clone()
            };
            // Texto maior que o campo: fica à vista o fim, onde se digita.
            let room = inner_w.saturating_sub(4) as usize;
            let skip = text.chars().count().saturating_sub(room);
            let shown: String = text.chars().skip(skip).collect();
            buf.set_string(x + 2, y + 1, &shown, Style::default().bg(field_bg));
            if focused {
                cursor = Some((x + 2 + shown.chars().count() as u16, y + 1));
            }
            self.form_hits.push((Rect::new(x, y, inner_w, 2), Hit::Field(i)));
            y += 3;
        }
        buf.set_stringn(x, y, &form.error, inner_w as usize, Style::default().fg(Color::Red));
        for line in round {
            self.round(line, "campo");
        }
        self.draw_buttons(f, Rect::new(x, y + 1, inner_w, blines), &buttons, true);
        let hits = [Hit::Confirm, Hit::Cancel, Hit::Reveal, Hit::Forgot];
        self.form_hits.extend(self.chip_hits.iter().map(|(r, i)| (*r, hits[*i])));
        self.panel_rect = area;
        cursor
    }
}
