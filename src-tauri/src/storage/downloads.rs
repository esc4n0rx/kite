//! Histórico de downloads. O progresso ao vivo fica em memória (`downloads::Downloads`); o banco
//! guarda o registro no início e o desfecho no fim (concluído, cancelado, falha).

use rusqlite::{Connection, params};

use super::Result;
use crate::downloads::model::{Download, DownloadId, DownloadState};

const COLUMNS: &str =
    "id, url, file_name, path, total, received, state, error, mime, started_at, finished_at";

/// Insere o download e devolve o `id` atribuído (o `id` de `download` é ignorado).
pub fn insert(conn: &Connection, download: &Download) -> Result<DownloadId> {
    conn.execute(
        "INSERT INTO downloads (url, file_name, path, total, received, state, error, mime,
                                started_at, finished_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            download.url,
            download.file_name,
            download.path,
            download.total.map(|t| t as i64),
            download.received as i64,
            download.state.as_str(),
            download.error,
            download.mime,
            download.started_at,
            download.finished_at,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Grava o estado atual (caminho, tamanhos, estado, erro, fim).
pub fn update(conn: &Connection, download: &Download) -> Result<()> {
    conn.execute(
        "UPDATE downloads SET path = ?2, file_name = ?3, total = ?4, received = ?5, state = ?6,
                              error = ?7, finished_at = ?8
         WHERE id = ?1",
        params![
            download.id,
            download.path,
            download.file_name,
            download.total.map(|t| t as i64),
            download.received as i64,
            download.state.as_str(),
            download.error,
            download.finished_at,
        ],
    )?;
    Ok(())
}

/// Mais recentes primeiro.
pub fn list(conn: &Connection, limit: usize) -> Result<Vec<Download>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM downloads ORDER BY started_at DESC, id DESC LIMIT ?1"
    ))?;
    let rows = stmt.query_map([limit as i64], |r| {
        let state: String = r.get(6)?;
        Ok(Download {
            id: r.get(0)?,
            url: r.get(1)?,
            file_name: r.get(2)?,
            path: r.get(3)?,
            total: r.get::<_, Option<i64>>(4)?.map(|t| t as u64),
            received: r.get::<_, i64>(5)? as u64,
            state: DownloadState::parse(&state).unwrap_or(DownloadState::Failed),
            error: r.get(7)?,
            mime: r.get(8)?,
            started_at: r.get(9)?,
            finished_at: r.get(10)?,
            speed: 0,
            eta_secs: None,
            tab: None,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn delete(conn: &Connection, id: DownloadId) -> Result<bool> {
    Ok(conn.execute("DELETE FROM downloads WHERE id = ?1", [id])? > 0)
}

/// Remove da lista os que já terminaram (não mexe nos arquivos nem nos que ainda baixam).
pub fn delete_finished(conn: &Connection) -> Result<usize> {
    Ok(conn.execute(
        "DELETE FROM downloads WHERE state IN ('completed', 'cancelled', 'failed')",
        [],
    )?)
}

/// No início do app nada está baixando: o que ficou "em andamento" foi interrompido pelo
/// fechamento. Devolve quantos.
pub fn interrupt_unfinished(conn: &Connection, now_ms: i64) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE downloads SET state = 'failed', error = 'Interrompido ao fechar o Kite',
                              finished_at = ?1
         WHERE state IN ('in_progress', 'paused')",
        [now_ms],
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Db;

    fn download(name: &str, started_at: i64) -> Download {
        Download {
            id: 0,
            url: format!("https://a.com/{name}"),
            file_name: name.to_owned(),
            path: format!("C:\\Downloads\\{name}"),
            total: Some(1000),
            received: 0,
            state: DownloadState::InProgress,
            error: None,
            mime: "application/zip".to_owned(),
            started_at,
            finished_at: None,
            speed: 0,
            eta_secs: None,
            tab: None,
        }
    }

    #[test]
    fn insert_assigns_ids_and_list_is_most_recent_first() {
        let db = Db::open_in_memory().unwrap();
        let a = db.with(|c| insert(c, &download("a.zip", 100))).unwrap();
        let b = db.with(|c| insert(c, &download("b.zip", 200))).unwrap();
        assert_ne!(a, b);
        let all = db.with(|c| list(c, 10)).unwrap();
        assert_eq!(
            all.iter().map(|d| d.file_name.as_str()).collect::<Vec<_>>(),
            ["b.zip", "a.zip"]
        );
        assert_eq!(all[0].id, b);
    }

    #[test]
    fn update_persists_the_outcome() {
        let db = Db::open_in_memory().unwrap();
        let id = db.with(|c| insert(c, &download("a.zip", 1))).unwrap();
        let mut d = db.with(|c| list(c, 1)).unwrap().remove(0);
        assert_eq!(d.id, id);
        d.apply_progress(1000, Some(1000));
        d.finish(DownloadState::Completed, None, 50);
        d.path = "C:\\Downloads\\a (1).zip".into();
        db.with(|c| update(c, &d)).unwrap();
        let back = db.with(|c| list(c, 1)).unwrap().remove(0);
        assert_eq!(back.state, DownloadState::Completed);
        assert_eq!(
            (back.received, back.total, back.finished_at),
            (1000, Some(1000), Some(50))
        );
        assert_eq!(back.path, "C:\\Downloads\\a (1).zip");
    }

    #[test]
    fn unknown_size_round_trips_as_none() {
        let db = Db::open_in_memory().unwrap();
        let mut d = download("x.bin", 1);
        d.total = None;
        db.with(|c| insert(c, &d)).unwrap();
        assert_eq!(db.with(|c| list(c, 1)).unwrap()[0].total, None);
    }

    #[test]
    fn list_respects_the_limit() {
        let db = Db::open_in_memory().unwrap();
        for i in 0..5 {
            db.with(|c| insert(c, &download(&format!("f{i}"), i)))
                .unwrap();
        }
        assert_eq!(db.with(|c| list(c, 3)).unwrap().len(), 3);
    }

    #[test]
    fn delete_one_and_delete_finished() {
        let db = Db::open_in_memory().unwrap();
        let running = db.with(|c| insert(c, &download("run", 1))).unwrap();
        let mut done = download("done", 2);
        done.state = DownloadState::Completed;
        db.with(|c| insert(c, &done)).unwrap();
        let mut cancelled = download("cancel", 3);
        cancelled.state = DownloadState::Cancelled;
        let cancelled_id = db.with(|c| insert(c, &cancelled)).unwrap();
        assert_eq!(db.with(delete_finished).unwrap(), 2);
        let left = db.with(|c| list(c, 10)).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, running, "o que ainda baixa fica");
        assert!(
            !db.with(|c| delete(c, cancelled_id)).unwrap(),
            "já tinha saído"
        );
        assert!(db.with(|c| delete(c, running)).unwrap());
    }

    #[test]
    fn leftovers_from_a_previous_run_become_failed() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| insert(c, &download("a", 1))).unwrap();
        let mut paused = download("b", 2);
        paused.state = DownloadState::Paused;
        db.with(|c| insert(c, &paused)).unwrap();
        let mut done = download("c", 3);
        done.state = DownloadState::Completed;
        db.with(|c| insert(c, &done)).unwrap();
        assert_eq!(db.with(|c| interrupt_unfinished(c, 99)).unwrap(), 2);
        let all = db.with(|c| list(c, 10)).unwrap();
        let by_name = |n: &str| all.iter().find(|d| d.file_name == n).unwrap();
        assert_eq!(by_name("a").state, DownloadState::Failed);
        assert_eq!(by_name("a").finished_at, Some(99));
        assert!(
            by_name("a")
                .error
                .as_deref()
                .unwrap()
                .contains("Interrompido")
        );
        assert_eq!(by_name("b").state, DownloadState::Failed);
        assert_eq!(
            by_name("c").state,
            DownloadState::Completed,
            "concluído não muda"
        );
    }

    #[test]
    fn a_garbled_state_in_the_database_reads_as_failed() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| insert(c, &download("a", 1))).unwrap();
        db.with(|c| Ok(c.execute("UPDATE downloads SET state = 'lixo'", [])?))
            .unwrap();
        assert_eq!(
            db.with(|c| list(c, 1)).unwrap()[0].state,
            DownloadState::Failed
        );
    }
}
