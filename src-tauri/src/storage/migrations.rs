//! Migrations: cada item é uma versão; `PRAGMA user_version` guarda quantas já foram aplicadas.
//! **Nunca edite uma migration publicada**: acrescente uma nova ao fim da lista.

use rusqlite::Connection;

use super::Result;

const MIGRATIONS: &[&str] = &[
    // 1: estado inicial.
    "
    CREATE TABLE settings (
        key   TEXT PRIMARY KEY NOT NULL,
        value TEXT NOT NULL
    );

    CREATE TABLE history (
        url         TEXT PRIMARY KEY NOT NULL,
        host        TEXT NOT NULL,
        title       TEXT NOT NULL DEFAULT '',
        visit_count INTEGER NOT NULL DEFAULT 1,
        last_visit  INTEGER NOT NULL
    );
    CREATE INDEX history_last_visit ON history (last_visit DESC);
    CREATE INDEX history_host ON history (host);

    CREATE TABLE bookmark_folders (
        id        INTEGER PRIMARY KEY,
        parent_id INTEGER REFERENCES bookmark_folders (id) ON DELETE CASCADE,
        name      TEXT NOT NULL,
        position  INTEGER NOT NULL DEFAULT 0
    );

    CREATE TABLE bookmarks (
        id         INTEGER PRIMARY KEY,
        folder_id  INTEGER REFERENCES bookmark_folders (id) ON DELETE CASCADE,
        url        TEXT NOT NULL UNIQUE,
        title      TEXT NOT NULL DEFAULT '',
        position   INTEGER NOT NULL DEFAULT 0,
        created_at INTEGER NOT NULL
    );
    CREATE INDEX bookmarks_folder ON bookmarks (folder_id, position);

    CREATE TABLE session_tabs (
        position INTEGER PRIMARY KEY NOT NULL,
        url      TEXT NOT NULL,
        title    TEXT NOT NULL DEFAULT '',
        active   INTEGER NOT NULL DEFAULT 0
    );

    CREATE TABLE favicons (
        host      TEXT PRIMARY KEY NOT NULL,
        data      BLOB NOT NULL,
        mime      TEXT NOT NULL,
        size      INTEGER NOT NULL,
        last_used INTEGER NOT NULL
    );
    CREATE INDEX favicons_last_used ON favicons (last_used);
    ",
    // 2: downloads.
    "
    CREATE TABLE downloads (
        id          INTEGER PRIMARY KEY,
        url         TEXT NOT NULL,
        file_name   TEXT NOT NULL,
        path        TEXT NOT NULL,
        total       INTEGER,
        received    INTEGER NOT NULL DEFAULT 0,
        state       TEXT NOT NULL,
        error       TEXT,
        mime        TEXT NOT NULL DEFAULT '',
        started_at  INTEGER NOT NULL,
        finished_at INTEGER
    );
    CREATE INDEX downloads_started ON downloads (started_at DESC);
    ",
    // 3: permissões por site (câmera, microfone, localização, notificações...).
    "
    CREATE TABLE site_permissions (
        host       TEXT NOT NULL,
        kind       TEXT NOT NULL,
        allowed    INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        PRIMARY KEY (host, kind)
    );
    ",
];

/// Aplica as migrations pendentes, cada uma numa transação junto com a nova `user_version`.
pub fn apply(conn: &mut Connection) -> Result<()> {
    let current: usize = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", index + 1)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(conn: &Connection) -> usize {
        conn.pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn fresh_database_gets_every_migration() {
        let mut conn = Connection::open_in_memory().unwrap();
        apply(&mut conn).unwrap();
        assert_eq!(version(&conn), MIGRATIONS.len());
        for table in [
            "settings",
            "history",
            "bookmark_folders",
            "bookmarks",
            "session_tabs",
            "favicons",
            "site_permissions",
            "downloads",
        ] {
            let found: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    [table],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(found, 1, "tabela {table}");
        }
    }

    #[test]
    fn applying_twice_changes_nothing() {
        let mut conn = Connection::open_in_memory().unwrap();
        apply(&mut conn).unwrap();
        conn.execute("INSERT INTO settings VALUES ('k', 'v')", [])
            .unwrap();
        apply(&mut conn).unwrap();
        let value: String = conn
            .query_row("SELECT value FROM settings WHERE key = 'k'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(value, "v");
    }

    #[test]
    fn a_failing_migration_rolls_back_and_keeps_the_version() {
        let mut conn = Connection::open_in_memory().unwrap();
        apply(&mut conn).unwrap();
        let before = version(&conn);
        let tx = conn.transaction().unwrap();
        let broken = tx.execute_batch("CREATE TABLE ok (x); CREATE TABLE ok (x);");
        assert!(broken.is_err());
        drop(tx); // sem commit: desfaz
        assert_eq!(version(&conn), before);
        let leaked: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'ok'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(leaked, 0);
    }

    #[test]
    fn upgrades_from_an_older_version() {
        // Banco "antigo": só a versão atual menos zero migrations aplicadas = vazio.
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "user_version", 0).unwrap();
        apply(&mut conn).unwrap();
        assert_eq!(version(&conn), MIGRATIONS.len());
    }
}
