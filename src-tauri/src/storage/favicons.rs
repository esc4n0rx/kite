//! Cache de favicons em disco, por host, com limite de tamanho (despeja os menos usados).
//!
//! Evita pedir o ícone de novo a cada visita e permite mostrá-lo em abas restauradas (que ainda
//! não carregaram) e nos favoritos.

use rusqlite::{Connection, OptionalExtension, params};

use super::Result;

/// Ícones maiores que isso são recusados (um favicon normal tem poucos KB).
pub const MAX_ENTRY_BYTES: usize = 64 * 1024;
/// Teto do cache inteiro.
pub const MAX_TOTAL_BYTES: i64 = 4 * 1024 * 1024;
/// Teto de entradas.
pub const MAX_ENTRIES: i64 = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Favicon {
    pub mime: String,
    pub data: Vec<u8>,
}

impl Favicon {
    /// Para usar direto em `<img src>` (a CSP do shell permite `data:`).
    pub fn data_uri(&self) -> String {
        use base64::Engine;
        format!(
            "data:{};base64,{}",
            self.mime,
            base64::engine::general_purpose::STANDARD.encode(&self.data)
        )
    }
}

/// Guarda o ícone de `host` e poda o cache. Devolve `false` se o ícone foi recusado.
pub fn put(conn: &Connection, host: &str, mime: &str, data: &[u8], now_ms: i64) -> Result<bool> {
    if data.is_empty() || data.len() > MAX_ENTRY_BYTES {
        return Ok(false);
    }
    conn.execute(
        "INSERT INTO favicons (host, data, mime, size, last_used) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (host) DO UPDATE SET
            data = excluded.data, mime = excluded.mime,
            size = excluded.size, last_used = excluded.last_used",
        params![host, data, mime, data.len() as i64, now_ms],
    )?;
    prune(conn)?;
    Ok(true)
}

/// Lê o ícone de `host` e marca como usado agora (para a poda saber o que manter).
pub fn get(conn: &Connection, host: &str, now_ms: i64) -> Result<Option<Favicon>> {
    let found = conn
        .query_row(
            "SELECT mime, data FROM favicons WHERE host = ?1",
            [host],
            |r| {
                Ok(Favicon {
                    mime: r.get(0)?,
                    data: r.get(1)?,
                })
            },
        )
        .optional()?;
    if found.is_some() {
        conn.execute(
            "UPDATE favicons SET last_used = ?2 WHERE host = ?1",
            params![host, now_ms],
        )?;
    }
    Ok(found)
}

/// Remove os menos usados até caber nos limites de bytes e de entradas.
fn prune(conn: &Connection) -> Result<()> {
    conn.execute(
        "DELETE FROM favicons WHERE host IN (
            SELECT host FROM favicons ORDER BY last_used DESC LIMIT -1 OFFSET ?1)",
        [MAX_ENTRIES],
    )?;
    loop {
        let total: i64 =
            conn.query_row("SELECT COALESCE(SUM(size), 0) FROM favicons", [], |r| {
                r.get(0)
            })?;
        if total <= MAX_TOTAL_BYTES {
            return Ok(());
        }
        conn.execute(
            "DELETE FROM favicons WHERE host = (
                SELECT host FROM favicons ORDER BY last_used ASC LIMIT 1)",
            [],
        )?;
    }
}

pub fn clear(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM favicons", [])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Db;

    fn count(db: &Db) -> i64 {
        db.with(|c| Ok(c.query_row("SELECT COUNT(*) FROM favicons", [], |r| r.get(0))?))
            .unwrap()
    }

    #[test]
    fn round_trip() {
        let db = Db::open_in_memory().unwrap();
        assert!(
            db.with(|c| put(c, "a.com", "image/png", &[1, 2, 3], 1))
                .unwrap()
        );
        let icon = db.with(|c| get(c, "a.com", 2)).unwrap().unwrap();
        assert_eq!(
            icon,
            Favicon {
                mime: "image/png".into(),
                data: vec![1, 2, 3]
            }
        );
        assert!(db.with(|c| get(c, "b.com", 2)).unwrap().is_none());
    }

    #[test]
    fn data_uri_is_base64_with_the_mime() {
        let icon = Favicon {
            mime: "image/png".into(),
            data: vec![0, 1, 2],
        };
        assert_eq!(icon.data_uri(), "data:image/png;base64,AAEC");
    }

    #[test]
    fn oversized_and_empty_icons_are_refused() {
        let db = Db::open_in_memory().unwrap();
        assert!(!db.with(|c| put(c, "a.com", "image/png", &[], 1)).unwrap());
        let big = vec![0u8; MAX_ENTRY_BYTES + 1];
        assert!(!db.with(|c| put(c, "a.com", "image/png", &big, 1)).unwrap());
        assert_eq!(count(&db), 0);
    }

    #[test]
    fn replacing_a_host_keeps_one_row() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| put(c, "a.com", "image/png", &[1], 1)).unwrap();
        db.with(|c| put(c, "a.com", "image/png", &[2, 2], 2))
            .unwrap();
        assert_eq!(count(&db), 1);
        assert_eq!(
            db.with(|c| get(c, "a.com", 3)).unwrap().unwrap().data,
            vec![2, 2]
        );
    }

    #[test]
    fn entry_limit_evicts_the_least_recently_used() {
        let db = Db::open_in_memory().unwrap();
        for i in 0..MAX_ENTRIES + 3 {
            db.with(|c| put(c, &format!("h{i}.com"), "image/png", &[1], i))
                .unwrap();
        }
        assert_eq!(count(&db), MAX_ENTRIES);
        assert!(
            db.with(|c| get(c, "h0.com", 9_999)).unwrap().is_none(),
            "o mais antigo saiu"
        );
        assert!(
            db.with(|c| get(c, &format!("h{}.com", MAX_ENTRIES + 2), 9_999))
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn reading_protects_an_icon_from_eviction() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| put(c, "keep.com", "image/png", &[1], 0))
            .unwrap();
        for i in 1..=MAX_ENTRIES {
            db.with(|c| put(c, &format!("h{i}.com"), "image/png", &[1], i))
                .unwrap();
            if i == MAX_ENTRIES - 1 {
                db.with(|c| get(c, "keep.com", i + 1)).unwrap(); // usado recentemente
            }
        }
        db.with(|c| put(c, "novo.com", "image/png", &[1], MAX_ENTRIES + 10))
            .unwrap();
        assert!(db.with(|c| get(c, "keep.com", 99_999)).unwrap().is_some());
    }

    #[test]
    fn byte_limit_evicts_until_it_fits() {
        let db = Db::open_in_memory().unwrap();
        let chunk = vec![7u8; MAX_ENTRY_BYTES];
        let needed = (MAX_TOTAL_BYTES as usize / MAX_ENTRY_BYTES) as i64 + 3;
        for i in 0..needed {
            db.with(|c| put(c, &format!("h{i}.com"), "image/png", &chunk, i))
                .unwrap();
        }
        let total: i64 = db
            .with(|c| {
                Ok(
                    c.query_row("SELECT COALESCE(SUM(size), 0) FROM favicons", [], |r| {
                        r.get(0)
                    })?,
                )
            })
            .unwrap();
        assert!(total <= MAX_TOTAL_BYTES, "total {total}");
        assert!(db.with(|c| get(c, "h0.com", 1)).unwrap().is_none());
    }

    #[test]
    fn clear_empties_the_cache() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| put(c, "a.com", "image/png", &[1], 1)).unwrap();
        db.with(clear).unwrap();
        assert_eq!(count(&db), 0);
    }
}
