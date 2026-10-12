//! Sessão: as abas abertas, para restaurar ao iniciar (de forma lazy: só a ativa carrega).

use rusqlite::{Connection, params};

use super::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTab {
    /// Vazia = página de nova aba.
    pub url: String,
    pub title: String,
    pub active: bool,
}

/// Substitui a sessão salva pela lista dada (ordem = posição das abas), numa transação.
pub fn save(conn: &Connection, tabs: &[SessionTab]) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM session_tabs", [])?;
    {
        let mut insert = tx.prepare(
            "INSERT INTO session_tabs (position, url, title, active) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (position, tab) in tabs.iter().enumerate() {
            insert.execute(params![position as i64, tab.url, tab.title, tab.active])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn load(conn: &Connection) -> Result<Vec<SessionTab>> {
    let mut stmt =
        conn.prepare_cached("SELECT url, title, active FROM session_tabs ORDER BY position")?;
    let rows = stmt.query_map([], |r| {
        Ok(SessionTab {
            url: r.get(0)?,
            title: r.get(1)?,
            active: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Db;

    fn tab(url: &str, active: bool) -> SessionTab {
        SessionTab {
            url: url.to_owned(),
            title: format!("t {url}"),
            active,
        }
    }

    #[test]
    fn empty_by_default() {
        let db = Db::open_in_memory().unwrap();
        assert!(db.with(load).unwrap().is_empty());
    }

    #[test]
    fn round_trips_order_and_active() {
        let db = Db::open_in_memory().unwrap();
        let tabs = vec![
            tab("https://a.com/", false),
            tab("", false),
            tab("https://c.com/", true),
        ];
        db.with(|c| save(c, &tabs)).unwrap();
        assert_eq!(db.with(load).unwrap(), tabs);
    }

    #[test]
    fn saving_replaces_the_previous_session() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            save(
                c,
                &[tab("https://a.com/", true), tab("https://b.com/", false)],
            )
        })
        .unwrap();
        db.with(|c| save(c, &[tab("https://z.com/", true)]))
            .unwrap();
        let loaded = db.with(load).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].url, "https://z.com/");
    }

    #[test]
    fn saving_nothing_clears_it() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| save(c, &[tab("https://a.com/", true)]))
            .unwrap();
        db.with(|c| save(c, &[])).unwrap();
        assert!(db.with(load).unwrap().is_empty());
    }
}
