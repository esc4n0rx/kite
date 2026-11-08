//! Permissões que o usuário concedeu ou negou a cada site. Só decisões explícitas ficam aqui;
//! sem registro, o Kite pergunta.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::Result;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SitePermission {
    pub host: String,
    pub kind: String,
    pub allowed: bool,
    pub updated_at: i64,
}

/// `Some(true)` = permitido, `Some(false)` = negado, `None` = nunca decidido.
pub fn get(conn: &Connection, host: &str, kind: &str) -> Result<Option<bool>> {
    Ok(conn
        .query_row(
            "SELECT allowed FROM site_permissions WHERE host = ?1 AND kind = ?2",
            params![host, kind],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .map(|v| v != 0))
}

pub fn set(conn: &Connection, host: &str, kind: &str, allowed: bool, now: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO site_permissions (host, kind, allowed, updated_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (host, kind) DO UPDATE SET allowed = excluded.allowed,
                                               updated_at = excluded.updated_at",
        params![host, kind, allowed, now],
    )?;
    Ok(())
}

/// Esquece a decisão (o site volta a perguntar). `None` em `kind` esquece todas do site.
pub fn forget(conn: &Connection, host: &str, kind: Option<&str>) -> Result<()> {
    match kind {
        Some(kind) => conn.execute(
            "DELETE FROM site_permissions WHERE host = ?1 AND kind = ?2",
            params![host, kind],
        )?,
        None => conn.execute("DELETE FROM site_permissions WHERE host = ?1", [host])?,
    };
    Ok(())
}

pub fn clear(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM site_permissions", [])?;
    Ok(())
}

pub fn list(conn: &Connection) -> Result<Vec<SitePermission>> {
    let mut stmt = conn.prepare(
        "SELECT host, kind, allowed, updated_at FROM site_permissions ORDER BY host, kind",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(SitePermission {
            host: r.get(0)?,
            kind: r.get(1)?,
            allowed: r.get::<_, i64>(2)? != 0,
            updated_at: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Db;

    #[test]
    fn undecided_is_none_and_decisions_overwrite() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(db.with(|c| get(c, "a.com", "camera")).unwrap(), None);
        db.with(|c| set(c, "a.com", "camera", true, 1)).unwrap();
        assert_eq!(db.with(|c| get(c, "a.com", "camera")).unwrap(), Some(true));
        db.with(|c| set(c, "a.com", "camera", false, 2)).unwrap();
        assert_eq!(db.with(|c| get(c, "a.com", "camera")).unwrap(), Some(false));
        assert_eq!(db.with(|c| get(c, "b.com", "camera")).unwrap(), None);
    }

    #[test]
    fn forget_one_kind_or_the_whole_site() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            set(c, "a.com", "camera", true, 1)?;
            set(c, "a.com", "microphone", true, 1)?;
            set(c, "b.com", "camera", false, 1)
        })
        .unwrap();
        db.with(|c| forget(c, "a.com", Some("camera"))).unwrap();
        assert_eq!(db.with(list).unwrap().len(), 2);
        db.with(|c| forget(c, "a.com", None)).unwrap();
        let left = db.with(list).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].host, "b.com");
        db.with(clear).unwrap();
        assert!(db.with(list).unwrap().is_empty());
    }
}
