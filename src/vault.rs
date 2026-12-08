//! Cofres de segredos: um arquivo cifrado por cofre, em `~/.config/leve/cofres/`.
//! Dentro do cofre os segredos ficam em grupos; o grupo escolhido numa aba vira
//! variáveis de ambiente do terminal dela, no papel de um arquivo `.env`.
//!
//! A senha do cofre nunca é gravada: dela sai a chave (Argon2id) que cifra o
//! conteúdo (AES-256-GCM). Sem a senha não há como recuperar o que está dentro.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;

use aes_gcm::aead::rand_core::RngCore;
use aes_gcm::aead::{Aead, AeadCore, KeyInit, OsRng};
use aes_gcm::{Aes256Gcm, Nonce};
use serde::{Deserialize, Serialize};

pub const MIN_PASSWORD: usize = 8;

/// Grupo → nome da variável → valor.
pub type Groups = BTreeMap<String, BTreeMap<String, String>>;

/// Cofre destrancado. Guarda a chave, não a senha.
pub struct Vault {
    name: String,
    key: [u8; 32],
    salt: [u8; 16],
    pub groups: Groups,
}

#[derive(Serialize, Deserialize)]
struct Sealed {
    v: u32,
    salt: String,
    nonce: String,
    data: String,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.is_ascii() {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

fn derive(password: &str, salt: &[u8]) -> Result<[u8; 32], String> {
    let mut key = [0u8; 32];
    argon2::Argon2::default()
        .hash_password_into(password.as_bytes(), salt, &mut key)
        .map_err(|e| e.to_string())?;
    Ok(key)
}

fn dir() -> Option<PathBuf> {
    Some(crate::state::config()?.join("cofres"))
}

fn file(name: &str) -> Result<PathBuf, String> {
    Ok(dir().ok_or("sem pasta de usuário")?.join(format!("{name}.cofre")))
}

/// Nome de cofre ou de grupo.
pub fn valid_name(name: &str) -> Result<(), String> {
    let ok = !name.is_empty()
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if ok {
        Ok(())
    } else {
        Err("nome só com minúsculas, números e hífen".into())
    }
}

/// Nome de segredo: tem de servir de variável de ambiente.
pub fn valid_key(key: &str) -> Result<(), String> {
    let ok = key.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if ok {
        Ok(())
    } else {
        Err("nome de variável só com letras, números e _ (ex.: API_KEY)".into())
    }
}

/// Nomes dos cofres que existem em disco.
pub fn list() -> Vec<String> {
    let Some(Ok(rd)) = dir().map(std::fs::read_dir) else { return Vec::new() };
    let mut v: Vec<String> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "cofre"))
        .filter_map(|p| Some(p.file_stem()?.to_string_lossy().into_owned()))
        .collect();
    v.sort();
    v
}

pub fn exists(name: &str) -> bool {
    file(name).is_ok_and(|f| f.is_file())
}

pub fn create(name: &str, password: &str) -> Result<Vault, String> {
    valid_name(name)?;
    if password.chars().count() < MIN_PASSWORD {
        return Err(format!("a senha precisa de pelo menos {MIN_PASSWORD} caracteres"));
    }
    if exists(name) {
        return Err("já existe um cofre com esse nome".into());
    }
    let mut salt = [0u8; 16];
    OsRng.fill_bytes(&mut salt);
    let vault = Vault { name: name.to_owned(), key: derive(password, &salt)?, salt, groups: Groups::new() };
    vault.save()?;
    Ok(vault)
}

pub fn open(name: &str, password: &str) -> Result<Vault, String> {
    let bytes = std::fs::read(file(name)?).map_err(|e| e.to_string())?;
    let broken = "arquivo do cofre danificado";
    let sealed: Sealed = serde_json::from_slice(&bytes).map_err(|_| broken)?;
    let salt: [u8; 16] = unhex(&sealed.salt).and_then(|s| s.try_into().ok()).ok_or(broken)?;
    let nonce: [u8; 12] = unhex(&sealed.nonce).and_then(|n| n.try_into().ok()).ok_or(broken)?;
    let data = unhex(&sealed.data).ok_or(broken)?;
    let key = derive(password, &salt)?;
    let plain = Aes256Gcm::new(&key.into())
        .decrypt(Nonce::from_slice(&nonce), data.as_slice())
        .map_err(|_| "senha errada")?;
    let groups = serde_json::from_slice(&plain).map_err(|_| broken)?;
    Ok(Vault { name: name.to_owned(), key, salt, groups })
}

pub fn remove(name: &str) -> Result<(), String> {
    std::fs::remove_file(file(name)?).map_err(|e| e.to_string())
}

impl Vault {
    /// Grava o cofre cifrado, só para o dono ler. Cada gravação usa um número novo.
    pub fn save(&self) -> Result<(), String> {
        let file = file(&self.name)?;
        std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let plain = serde_json::to_vec(&self.groups).map_err(|e| e.to_string())?;
        let data = Aes256Gcm::new(&self.key.into())
            .encrypt(&nonce, plain.as_slice())
            .map_err(|e| e.to_string())?;
        let sealed = Sealed { v: 1, salt: hex(&self.salt), nonce: hex(&nonce), data: hex(&data) };
        let tmp = file.with_extension("tmp");
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        opts.open(&tmp)
            .and_then(|mut f| f.write_all(&serde_json::to_vec(&sealed).unwrap_or_default()))
            .and_then(|()| std::fs::rename(&tmp, &file))
            .map_err(|e| e.to_string())
    }

    /// Variáveis de ambiente de um grupo.
    pub fn env(&self, group: &str) -> Vec<(String, String)> {
        self.groups.get(group).map(|g| g.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default()
    }
}
