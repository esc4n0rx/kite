//! Configurações simples (chave → texto). Quem lê/escreve define o formato do valor.

use rusqlite::{Connection, OptionalExtension, params};

use super::Result;

pub const SIDEBAR_COLLAPSED: &str = "sidebar.collapsed";
pub const SEARCH_ENGINE: &str = "search.engine";
/// Minutos de ociosidade até a aba dormir / ser descartada (`0` = desligado).
pub const TAB_SLEEP_MINUTES: &str = "tabs.sleep_minutes";
pub const TAB_DISCARD_MINUTES: &str = "tabs.discard_minutes";
/// Pasta de downloads (vazio/ausente = a pasta Downloads do sistema).
pub const DOWNLOAD_DIR: &str = "downloads.dir";
/// `1` = deixar o WebView2 perguntar onde salvar a cada download.
pub const DOWNLOAD_ASK: &str = "downloads.ask";
/// `system`, `light` ou `dark`.
pub const THEME: &str = "appearance.theme";
pub const ACCENT: &str = "appearance.accent";
pub const BOOKMARKS_BAR: &str = "appearance.bookmarks_bar";
/// SmartScreen (ausente = ligado).
pub const SMARTSCREEN: &str = "privacy.smartscreen";
pub const ONBOARDING_DONE: &str = "onboarding.done";
/// Atalhos trocados pelo usuário (`id=combinação`, um por linha).
pub const SHORTCUTS: &str = "shortcuts.overrides";

pub fn get(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?)
}

pub fn set(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn get_bool(conn: &Connection, key: &str) -> Result<Option<bool>> {
    Ok(get(conn, key)?.map(|v| v == "1"))
}

pub fn set_bool(conn: &Connection, key: &str, value: bool) -> Result<()> {
    set(conn, key, if value { "1" } else { "0" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Db;

    #[test]
    fn missing_key_is_none() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.with(|c| get(c, "x")).unwrap(), None);
    }

    #[test]
    fn set_overwrites() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| set(c, "k", "a")).unwrap();
        db.with(|c| set(c, "k", "b")).unwrap();
        assert_eq!(db.with(|c| get(c, "k")).unwrap().as_deref(), Some("b"));
    }

    #[test]
    fn booleans_round_trip() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| set_bool(c, "flag", true)).unwrap();
        assert_eq!(db.with(|c| get_bool(c, "flag")).unwrap(), Some(true));
        db.with(|c| set_bool(c, "flag", false)).unwrap();
        assert_eq!(db.with(|c| get_bool(c, "flag")).unwrap(), Some(false));
        assert_eq!(db.with(|c| get_bool(c, "nope")).unwrap(), None);
    }
}
