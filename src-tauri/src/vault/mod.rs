//! Cofre de senhas do Kite (`<dados>/vault.bin`, ver [`crypto`]).
//!
//! Só a webview `shell` pode chamar estes comandos: páginas web e internas não têm IPC, e o
//! overlay é recusado aqui. O cofre tranca sozinho depois de [`IDLE_LOCK`] sem uso.
//!
//! O que ele **não** impede: um programa malicioso na mesma conta que leia a memória do Kite ou
//! capture o teclado enquanto o cofre está aberto.

mod crypto;
mod csv;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, Webview};
use zeroize::{Zeroize, Zeroizing};

use crate::nav::SHELL_LABEL;

/// Evento para o shell esconder o que estiver mostrando do cofre.
pub const LOCKED_EVENT: &str = "vault-locked";

const IDLE_LOCK: Duration = Duration::from_secs(5 * 60);
const CLIPBOARD_CLEAR: Duration = Duration::from_secs(30);
const MIN_PASSWORD: usize = 8;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Login {
    pub id: u64,
    pub site: String,
    pub url: String,
    pub username: String,
    pub password: String,
}

impl Drop for Login {
    fn drop(&mut self) {
        self.password.zeroize();
    }
}

impl Login {
    /// Sem nome, o site é o domínio do endereço.
    pub fn new(site: String, url: String, username: String, password: String) -> Self {
        let site = if site.trim().is_empty() {
            crate::storage::history::host_key(&url).unwrap_or_else(|| url.clone())
        } else {
            site
        };
        Self {
            id: 0,
            site,
            url,
            username,
            password,
        }
    }
}

/// O que a lista mostra: nunca a senha.
#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    id: u64,
    site: String,
    url: String,
    username: String,
}

/// Cofre aberto.
struct Open {
    path: PathBuf,
    key: crypto::Key,
    salt: crypto::Salt,
    logins: Vec<Login>,
    used: Instant,
}

impl Open {
    fn create(path: PathBuf, password: &str) -> Result<Self, String> {
        if path.exists() {
            return Err("o cofre já existe".into());
        }
        if password.chars().count() < MIN_PASSWORD {
            return Err(format!("use pelo menos {MIN_PASSWORD} caracteres"));
        }
        let salt = crypto::random().map_err(|e| e.to_string())?;
        let key = crypto::derive(password, &salt).map_err(|e| e.to_string())?;
        let open = Self {
            path,
            key,
            salt,
            logins: Vec::new(),
            used: Instant::now(),
        };
        open.save()?;
        Ok(open)
    }

    fn unlock(path: PathBuf, password: &str) -> Result<Self, String> {
        let file = std::fs::read(&path).map_err(|e| format!("não consegui ler o cofre: {e}"))?;
        let blob = crypto::unprotect(&file).map_err(|e| e.to_string())?;
        let salt = crypto::salt_of(&blob).map_err(|e| e.to_string())?;
        let key = crypto::derive(password, &salt).map_err(|e| e.to_string())?;
        let plain = crypto::decrypt(&key, &blob).map_err(|e| e.to_string())?;
        let logins = serde_json::from_slice(&plain).map_err(|e| e.to_string())?;
        Ok(Self {
            path,
            key,
            salt,
            logins,
            used: Instant::now(),
        })
    }

    /// Grava num temporário e renomeia: nunca deixa o cofre pela metade.
    fn save(&self) -> Result<(), String> {
        let plain = Zeroizing::new(serde_json::to_vec(&self.logins).map_err(|e| e.to_string())?);
        let blob = crypto::encrypt(&self.key, &self.salt, &plain).map_err(|e| e.to_string())?;
        let file = crypto::protect(&blob).map_err(|e| e.to_string())?;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        write_atomic(&self.path, &file).map_err(|e| format!("não consegui gravar o cofre: {e}"))
    }

    /// Acrescenta ou atualiza (mesmo endereço e usuário). Devolve se era novo.
    fn upsert(&mut self, mut login: Login) -> bool {
        let existing = self.logins.iter().position(|l| {
            (login.id != 0 && l.id == login.id)
                || (login.id == 0 && l.url == login.url && l.username == login.username)
        });
        match existing {
            Some(index) => {
                login.id = self.logins[index].id;
                self.logins[index] = login;
                false
            }
            None => {
                login.id = self.logins.iter().map(|l| l.id).max().unwrap_or(0) + 1;
                self.logins.push(login);
                true
            }
        }
    }
}

fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

#[derive(Default)]
pub struct Vault {
    open: Mutex<Option<Open>>,
    /// Último CSV importado (para o usuário poder apagá-lo: ele tem as senhas em texto puro).
    imported: Mutex<Option<PathBuf>>,
}

impl Vault {
    fn lock_open(&self) -> std::sync::MutexGuard<'_, Option<Open>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Usa o cofre aberto (e renova o prazo de bloqueio).
    fn with<T>(&self, f: impl FnOnce(&mut Open) -> Result<T, String>) -> Result<T, String> {
        let mut guard = self.lock_open();
        if guard
            .as_ref()
            .is_some_and(|o| o.used.elapsed() >= IDLE_LOCK)
        {
            *guard = None;
        }
        let open = guard.as_mut().ok_or("o cofre está trancado")?;
        open.used = Instant::now();
        f(open)
    }

    fn lock_if_idle(&self) -> bool {
        let mut guard = self.lock_open();
        let idle = guard
            .as_ref()
            .is_some_and(|o| o.used.elapsed() >= IDLE_LOCK);
        if idle {
            *guard = None;
        }
        idle
    }
}

/// Registra o estado e o vigia do bloqueio automático.
pub fn setup<R: Runtime>(app: &tauri::App<R>) {
    app.manage(Vault::default());
    let handle = app.handle().clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(20));
            if handle.state::<Vault>().lock_if_idle() {
                let _ = handle.emit_to(SHELL_LABEL, LOCKED_EVENT, ());
            }
        }
    });
}

fn only_shell<R: Runtime>(webview: &Webview<R>) -> Result<(), String> {
    if webview.label() == SHELL_LABEL {
        Ok(())
    } else {
        Err("o cofre só responde à interface principal".into())
    }
}

fn path<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    crate::storage::data_dir(app)
        .map(|dir| dir.join("vault.bin"))
        .ok_or_else(|| "sem diretório de dados".into())
}

#[derive(Serialize)]
pub struct Status {
    exists: bool,
    unlocked: bool,
}

#[tauri::command]
pub fn vault_status<R: Runtime>(webview: Webview<R>) -> Result<Status, String> {
    only_shell(&webview)?;
    let app = webview.app_handle();
    let vault = app.state::<Vault>();
    vault.lock_if_idle();
    let unlocked = vault.lock_open().is_some();
    Ok(Status {
        exists: path(app)?.exists(),
        unlocked,
    })
}

/// Cria (`create`) ou destranca o cofre. A derivação da chave é lenta: roda fora da thread da UI.
async fn open_with<R: Runtime>(
    webview: Webview<R>,
    password: String,
    create: bool,
) -> Result<(), String> {
    only_shell(&webview)?;
    let app = webview.app_handle().clone();
    let file = path(&app)?;
    let password = Zeroizing::new(password);
    let open = tauri::async_runtime::spawn_blocking(move || {
        if create {
            Open::create(file, &password)
        } else {
            Open::unlock(file, &password).inspect_err(|_| {
                // Atrasa tentativas em sequência.
                std::thread::sleep(Duration::from_secs(1));
            })
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    *app.state::<Vault>().lock_open() = Some(open);
    Ok(())
}

#[tauri::command]
pub async fn vault_create<R: Runtime>(webview: Webview<R>, password: String) -> Result<(), String> {
    open_with(webview, password, true).await
}

#[tauri::command]
pub async fn vault_unlock<R: Runtime>(webview: Webview<R>, password: String) -> Result<(), String> {
    open_with(webview, password, false).await
}

#[tauri::command]
pub fn vault_lock<R: Runtime>(webview: Webview<R>) -> Result<(), String> {
    only_shell(&webview)?;
    *webview.state::<Vault>().lock_open() = None;
    Ok(())
}

#[tauri::command]
pub fn vault_list<R: Runtime>(webview: Webview<R>) -> Result<Vec<Summary>, String> {
    only_shell(&webview)?;
    webview.state::<Vault>().with(|open| {
        let mut list: Vec<Summary> = open
            .logins
            .iter()
            .map(|l| Summary {
                id: l.id,
                site: l.site.clone(),
                url: l.url.clone(),
                username: l.username.clone(),
            })
            .collect();
        list.sort_by_key(|s| (s.site.to_lowercase(), s.username.to_lowercase()));
        Ok(list)
    })
}

fn secret<R: Runtime>(webview: &Webview<R>, id: u64) -> Result<String, String> {
    webview.state::<Vault>().with(|open| {
        open.logins
            .iter()
            .find(|l| l.id == id)
            .map(|l| l.password.clone())
            .ok_or_else(|| "senha não encontrada".into())
    })
}

#[tauri::command]
pub fn vault_reveal<R: Runtime>(webview: Webview<R>, id: u64) -> Result<String, String> {
    only_shell(&webview)?;
    secret(&webview, id)
}

/// Copia a senha sem deixá-la no histórico da área de transferência e a apaga depois de 30 s.
#[tauri::command]
pub fn vault_copy<R: Runtime>(webview: Webview<R>, id: u64) -> Result<(), String> {
    only_shell(&webview)?;
    let password = Zeroizing::new(secret(&webview, id)?);
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    let set = clipboard.set();
    #[cfg(windows)]
    let set = {
        use arboard::SetExtWindows;
        set.exclude_from_history().exclude_from_cloud()
    };
    set.text(password.as_str()).map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        std::thread::sleep(CLIPBOARD_CLEAR);
        let Ok(mut clipboard) = arboard::Clipboard::new() else {
            return;
        };
        // Só apaga se ainda for a senha: não destrói o que o usuário copiou depois.
        if clipboard.get_text().is_ok_and(|t| t == *password) {
            let _ = clipboard.clear();
        }
    });
    Ok(())
}

#[tauri::command]
pub fn vault_save<R: Runtime>(
    webview: Webview<R>,
    id: u64,
    url: String,
    username: String,
    password: String,
) -> Result<(), String> {
    only_shell(&webview)?;
    if url.trim().is_empty() || password.is_empty() {
        return Err("preencha o site e a senha".into());
    }
    webview.state::<Vault>().with(|open| {
        let mut login = Login::new(String::new(), url, username, password);
        login.id = id;
        open.upsert(login);
        open.save()
    })
}

#[tauri::command]
pub fn vault_delete<R: Runtime>(webview: Webview<R>, id: u64) -> Result<(), String> {
    only_shell(&webview)?;
    webview.state::<Vault>().with(|open| {
        open.logins.retain(|l| l.id != id);
        open.save()
    })
}

#[derive(Serialize)]
pub struct Imported {
    added: usize,
    updated: usize,
}

/// Pede o CSV exportado por outro navegador e guarda os logins. `None` = o usuário cancelou.
#[tauri::command]
pub async fn vault_import_csv<R: Runtime>(webview: Webview<R>) -> Result<Option<Imported>, String> {
    only_shell(&webview)?;
    let app = webview.app_handle().clone();
    app.state::<Vault>().with(|_| Ok(()))?;
    let picked = tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("CSV de senhas exportado pelo outro navegador")
            .add_filter("CSV", &["csv"])
            .pick_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(file) = picked else {
        return Ok(None);
    };
    let text = Zeroizing::new(
        std::fs::read_to_string(&file).map_err(|e| format!("não consegui ler o arquivo: {e}"))?,
    );
    let logins = csv::parse(&text)?;
    let vault = app.state::<Vault>();
    let result = vault.with(|open| {
        let mut result = Imported {
            added: 0,
            updated: 0,
        };
        for login in logins {
            if open.upsert(login) {
                result.added += 1;
            } else {
                result.updated += 1;
            }
        }
        open.save()?;
        Ok(result)
    })?;
    *vault.imported.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
    Ok(Some(result))
}

/// Apaga o CSV que acabou de ser importado (só esse arquivo).
#[tauri::command]
pub fn vault_remove_csv<R: Runtime>(webview: Webview<R>) -> Result<(), String> {
    only_shell(&webview)?;
    let vault = webview.state::<Vault>();
    let file = vault
        .imported
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    match file {
        Some(file) => std::fs::remove_file(file).map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        let name: [u8; 8] = crypto::random().unwrap();
        std::env::temp_dir().join(format!("kite-vault-test-{:x}", u64::from_le_bytes(name)))
    }

    #[test]
    fn create_save_and_unlock() {
        let path = temp();
        assert!(Open::create(path.clone(), "curta").is_err());
        let mut open = Open::create(path.clone(), "senha-mestra-1").unwrap();
        let login = Login::new(
            String::new(),
            "https://a.com".into(),
            "ana".into(),
            "s3gredo-unico".into(),
        );
        assert!(open.upsert(login.clone()));
        assert!(!open.upsert(login), "mesmo site e usuário atualiza");
        open.save().unwrap();

        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(13).any(|w| w == b"s3gredo-unico"));
        assert!(Open::unlock(path.clone(), "senha-errada").is_err());
        let again = Open::unlock(path.clone(), "senha-mestra-1").unwrap();
        assert_eq!(again.logins.len(), 1);
        assert_eq!(again.logins[0].password, "s3gredo-unico");
        assert!(
            Open::create(path.clone(), "senha-mestra-2").is_err(),
            "não sobrescreve"
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_locked_vault_refuses_access() {
        assert!(Vault::default().with(|_| Ok(())).is_err());
    }
}
