use std::{fs, io, path::PathBuf};

use portable_pty::CommandBuilder;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{nav, state, App, KeyCode, KeyEvent, Kind, Mode, Prompt};

#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    pub kind: Kind,
    pub id: String,
    pub alias: String,
}

impl Account {
    pub fn service(&self) -> &'static str {
        match self.kind {
            Kind::Claude => "Claude",
            Kind::Codex => "Codex",
            Kind::Shell => "Terminal",
        }
    }

    pub fn label(&self) -> String {
        format!("{} · {}", self.service(), self.alias)
    }

    fn primary(kind: Kind) -> Self {
        Self { kind, id: String::new(), alias: "Principal".into() }
    }

    fn root(&self) -> Result<PathBuf, String> {
        let base = state::config().ok_or("pasta de configuração indisponível")?;
        Ok(base.join("contas").join(self.service()))
    }

    pub fn directory(&self) -> Result<Option<PathBuf>, String> {
        if self.id.is_empty() {
            return Ok(None);
        }
        let id = Uuid::parse_str(&self.id).map_err(|_| "identificador de conta inválido")?;
        let path = self.root()?.join(id.to_string());
        if !path.is_dir() {
            return Err(format!("pasta da conta {} indisponível", self.alias));
        }
        Ok(Some(path))
    }

    pub fn apply(&self, cmd: &mut CommandBuilder) -> Result<(), String> {
        let Some(dir) = self.directory()? else { return Ok(()) };
        self.configure(cmd, dir)
    }

    fn configure(&self, cmd: &mut CommandBuilder, dir: PathBuf) -> Result<(), String> {
        let (var, keys): (_, &[&str]) = match self.kind {
            Kind::Claude => (
                "CLAUDE_CONFIG_DIR",
                &[
                    "ANTHROPIC_API_KEY",
                    "ANTHROPIC_AUTH_TOKEN",
                    "CLAUDE_CODE_OAUTH_TOKEN",
                    "CLAUDE_CODE_OAUTH_TOKEN_FILE_DESCRIPTOR",
                    "CLAUDE_CODE_API_KEY_FILE_DESCRIPTOR",
                    "CLAUDE_CODE_USE_BEDROCK",
                    "CLAUDE_CODE_USE_VERTEX",
                    "CLAUDE_CODE_USE_FOUNDRY",
                ],
            ),
            Kind::Codex => ("CODEX_HOME", &["CODEX_API_KEY", "OPENAI_API_KEY", "CODEX_ACCESS_TOKEN"]),
            Kind::Shell => return Err("serviço inválido".into()),
        };
        cmd.env(var, dir);
        for key in keys {
            cmd.env_remove(key);
        }
        Ok(())
    }

    pub fn list(kind: Kind) -> Result<Vec<Self>, String> {
        let mut items = vec![Self::primary(kind)];
        let root = items[0].root()?;
        let files = match fs::read_dir(root) {
            Ok(files) => files,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(items),
            Err(e) => return Err(e.to_string()),
        };
        for f in files {
            let path = f.map_err(|e| e.to_string())?.path();
            if path.extension().is_none_or(|ext| ext != "txt") {
                continue;
            }
            let alias = fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let id = path.file_stem().unwrap().to_string_lossy().into_owned();
            if id == "principal" {
                items[0].alias = alias;
            } else if Uuid::parse_str(&id).is_ok() {
                items.push(Self { kind, id, alias });
            }
        }
        items[1..].sort_by_key(|a| a.alias.to_lowercase());
        Ok(items)
    }

    pub fn save(&self, alias: &str) -> Result<Self, String> {
        let alias = alias.trim();
        if alias.is_empty() || alias.chars().any(char::is_control) {
            return Err("informe um apelido em uma linha".into());
        }
        let items = Self::list(self.kind)?;
        if items.iter().any(|a| a.id != self.id && a.alias.to_lowercase() == alias.to_lowercase()) {
            return Err("já existe uma conta com esse apelido".into());
        }
        let root = self.root()?;
        fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let key = if self.id.is_empty() { "principal" } else { &self.id };
        if !self.id.is_empty() && !items.iter().any(|a| a.id == self.id) {
            let mut dir = fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
            dir.create(root.join(key)).map_err(|e| e.to_string())?;
        }
        let tmp = root.join(format!("{}.tmp", Uuid::new_v4()));
        fs::write(&tmp, alias)
            .and_then(|_| fs::rename(tmp, root.join(format!("{key}.txt"))))
            .map_err(|e| e.to_string())?;
        Ok(Self { alias: alias.into(), ..self.clone() })
    }
}

pub struct Opening {
    pub kind: Kind,
    pub agent: Option<String>,
    pub chosen: Vec<Account>,
}

impl App {
    pub fn manage_accounts(&mut self) {
        match Account::list(Kind::Claude).and_then(|mut items| {
            items.extend(Account::list(Kind::Codex)?);
            Ok(items)
        }) {
            Ok(items) => self.mode = Mode::Accounts(items, 0, None),
            Err(e) => self.msg = e,
        }
    }

    pub fn new_term(&mut self, kind: Kind, agent: Option<String>) {
        self.choose_account(Opening { kind, agent, chosen: Vec::new() });
    }

    fn choose_account(&mut self, mut opening: Opening) {
        for service in [Kind::Claude, Kind::Codex] {
            if (opening.kind != Kind::Shell && opening.kind != service)
                || opening.chosen.iter().any(|a| a.kind == service)
            {
                continue;
            }
            match Account::list(service) {
                Ok(items) if items.len() > 1 => {
                    self.mode = Mode::Accounts(items, 0, Some(opening));
                    return;
                }
                Ok(items) => opening.chosen.extend(items),
                Err(e) => {
                    self.msg = e;
                    return;
                }
            }
        }
        self.open_term(opening.kind, opening.agent, opening.chosen);
    }

    pub fn accounts_key(&mut self, k: KeyEvent, items: Vec<Account>, mut sel: usize, opening: Option<Opening>) {
        match k.code {
            _ if nav(&k, items.len(), &mut sel) => {}
            KeyCode::Esc | KeyCode::Char('q') => return,
            KeyCode::Enter => {
                let account = items[sel].clone();
                if let Some(mut next) = opening {
                    next.chosen.push(account);
                    self.choose_account(next);
                } else {
                    self.open_term(account.kind, None, vec![account]);
                }
                return;
            }
            KeyCode::Char('r') if opening.is_none() => {
                self.ask(Prompt::Account(items[sel].clone(), false), items[sel].alias.clone());
                return;
            }
            KeyCode::Char(c @ ('c' | 'z')) if opening.is_none() => {
                let kind = if c == 'c' { Kind::Claude } else { Kind::Codex };
                let account = Account { kind, id: Uuid::new_v4().to_string(), alias: String::new() };
                self.ask(Prompt::Account(account, true), String::new());
                return;
            }
            _ => {}
        }
        self.mode = Mode::Accounts(items, sel, opening);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_local_to_each_tab() {
        let mut first = CommandBuilder::new("claude");
        first.env("ANTHROPIC_API_KEY", "test");
        let mut second = first.clone();
        let claude = Account::primary(Kind::Claude);
        claude.apply(&mut first).unwrap();
        claude.configure(&mut second, "work".into()).unwrap();
        assert_eq!(first.get_env("ANTHROPIC_API_KEY"), Some("test".as_ref()));
        assert!(second.get_env("ANTHROPIC_API_KEY").is_none());
        assert_eq!(second.get_env("CLAUDE_CONFIG_DIR"), Some("work".as_ref()));
    }

    #[test]
    fn shell_keeps_both_choices() {
        let mut shell = CommandBuilder::new("sh");
        shell.env("OPENAI_API_KEY", "test");
        Account::primary(Kind::Claude).configure(&mut shell, "a".into()).unwrap();
        Account::primary(Kind::Codex).configure(&mut shell, "b".into()).unwrap();
        assert_eq!(shell.get_env("CLAUDE_CONFIG_DIR"), Some("a".as_ref()));
        assert_eq!(shell.get_env("CODEX_HOME"), Some("b".as_ref()));
        assert!(shell.get_env("OPENAI_API_KEY").is_none());
    }

    #[test]
    fn invalid_saved_account_does_not_fall_back_to_primary() {
        let mut a = Account::primary(Kind::Claude);
        a.id = "../other".into();
        assert!(a.directory().is_err());
    }
}
