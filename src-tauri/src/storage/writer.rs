//! Escritor em segundo plano: junta visitas, títulos, favicons e o instantâneo da sessão e grava
//! em lote, para a navegação nunca esperar o disco.
//!
//! As mensagens esperam até 1 s (ou 50 itens) e vão numa só transação. A sessão é "última vence":
//! só o instantâneo mais recente de cada lote é gravado. Na saída do app, [`Writer::flush`]
//! esvazia a fila antes de o processo terminar.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use rusqlite::Connection;

use super::session::SessionTab;
use super::{Db, Result, favicons, history, now_ms, session};

/// Tempo máximo que uma escrita espera para ser agrupada.
const BATCH_WINDOW: Duration = Duration::from_secs(1);
/// Tamanho do lote que força a gravação antes do prazo.
const MAX_BATCH: usize = 50;
/// Quanto tempo a saída do app espera o escritor terminar.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug)]
pub enum Msg {
    Visit {
        url: String,
        title: String,
        at_ms: i64,
    },
    Title {
        url: String,
        title: String,
    },
    Favicon {
        host: String,
        mime: String,
        data: Vec<u8>,
    },
    Session(Vec<SessionTab>),
    /// Grava tudo o que está pendente e avisa por `ack`.
    Flush(Sender<()>),
}

/// Ponta de envio do escritor; barata de clonar e de usar de qualquer thread.
#[derive(Clone)]
pub struct Writer(Sender<Msg>);

impl Writer {
    /// Inicia a thread de escrita sobre `db`.
    pub fn spawn(db: Db) -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("kite-writer".into())
            .spawn(move || run(&db, &rx))
            .expect("não consegui iniciar a thread de escrita");
        Self(tx)
    }

    fn send(&self, msg: Msg) {
        // Falha só se a thread morreu (app encerrando); não há o que fazer.
        let _ = self.0.send(msg);
    }

    pub fn visit(&self, url: &str, title: &str) {
        if history::is_recordable(url) {
            self.send(Msg::Visit {
                url: url.to_owned(),
                title: title.to_owned(),
                at_ms: now_ms(),
            });
        }
    }

    pub fn title(&self, url: &str, title: &str) {
        if history::is_recordable(url) && !title.is_empty() {
            self.send(Msg::Title {
                url: url.to_owned(),
                title: title.to_owned(),
            });
        }
    }

    pub fn favicon(&self, host: String, mime: String, data: Vec<u8>) {
        self.send(Msg::Favicon { host, mime, data });
    }

    pub fn session(&self, tabs: Vec<SessionTab>) {
        self.send(Msg::Session(tabs));
    }

    /// Bloqueia (até [`FLUSH_TIMEOUT`]) até tudo o que foi enviado estar gravado.
    pub fn flush(&self) {
        let (ack, done) = mpsc::channel();
        self.send(Msg::Flush(ack));
        let _ = done.recv_timeout(FLUSH_TIMEOUT);
    }
}

fn run(db: &Db, rx: &Receiver<Msg>) {
    let mut pending: Vec<Msg> = Vec::new();
    let mut deadline: Option<Instant> = None;
    loop {
        let wait = deadline.map_or(Duration::from_secs(3600), |d| {
            d.saturating_duration_since(Instant::now())
        });
        match rx.recv_timeout(wait) {
            Ok(Msg::Flush(ack)) => {
                write_batch(db, std::mem::take(&mut pending));
                deadline = None;
                let _ = ack.send(());
            }
            Ok(msg) => {
                pending.push(msg);
                deadline.get_or_insert_with(|| Instant::now() + BATCH_WINDOW);
                if pending.len() >= MAX_BATCH {
                    write_batch(db, std::mem::take(&mut pending));
                    deadline = None;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                write_batch(db, std::mem::take(&mut pending));
                deadline = None;
            }
            Err(RecvTimeoutError::Disconnected) => {
                write_batch(db, std::mem::take(&mut pending));
                return;
            }
        }
    }
}

fn write_batch(db: &Db, batch: Vec<Msg>) {
    if batch.is_empty() {
        return;
    }
    if let Err(error) = db.with(|conn| apply(conn, batch)) {
        eprintln!("não consegui gravar no banco: {error}");
    }
}

/// Grava o lote: visitas/títulos/favicons numa transação e, depois, a sessão mais recente.
fn apply(conn: &Connection, batch: Vec<Msg>) -> Result<()> {
    let mut latest_session = None;
    let tx = conn.unchecked_transaction()?;
    for msg in batch {
        match msg {
            Msg::Visit { url, title, at_ms } => history::record_visit(&tx, &url, &title, at_ms)?,
            Msg::Title { url, title } => history::update_title(&tx, &url, &title)?,
            Msg::Favicon { host, mime, data } => {
                favicons::put(&tx, &host, &mime, &data, now_ms())?;
            }
            Msg::Session(tabs) => latest_session = Some(tabs),
            Msg::Flush(_) => {}
        }
    }
    tx.commit()?;
    if let Some(tabs) = latest_session {
        session::save(conn, &tabs)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visit(url: &str, at_ms: i64) -> Msg {
        Msg::Visit {
            url: url.to_owned(),
            title: String::new(),
            at_ms,
        }
    }

    fn tab(url: &str) -> SessionTab {
        SessionTab {
            url: url.to_owned(),
            title: String::new(),
            active: true,
        }
    }

    #[test]
    fn a_batch_is_written_in_order() {
        let db = Db::open_in_memory().unwrap();
        let batch = vec![
            visit("https://a.com/", 1),
            Msg::Title {
                url: "https://a.com/".into(),
                title: "A".into(),
            },
            visit("https://a.com/", 2),
        ];
        db.with(|c| apply(c, batch)).unwrap();
        let rows = db.with(|c| history::recent(c, 10, 0)).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].visit_count, 2);
        assert_eq!(rows[0].title, "A");
    }

    #[test]
    fn only_the_latest_session_snapshot_is_kept() {
        let db = Db::open_in_memory().unwrap();
        let batch = vec![
            Msg::Session(vec![tab("https://old.com/")]),
            Msg::Session(vec![tab("https://new.com/")]),
        ];
        db.with(|c| apply(c, batch)).unwrap();
        let saved = db.with(session::load).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].url, "https://new.com/");
    }

    #[test]
    fn favicons_are_stored() {
        let db = Db::open_in_memory().unwrap();
        let batch = vec![Msg::Favicon {
            host: "a.com".into(),
            mime: "image/png".into(),
            data: vec![1, 2, 3],
        }];
        db.with(|c| apply(c, batch)).unwrap();
        assert!(db.with(|c| favicons::get(c, "a.com", 1)).unwrap().is_some());
    }

    #[test]
    fn flush_waits_for_the_write() {
        let db = Db::open_in_memory().unwrap();
        let writer = Writer::spawn(db.clone());
        writer.visit("https://a.com/", "A");
        writer.session(vec![tab("https://a.com/")]);
        writer.flush();
        assert_eq!(db.with(|c| history::recent(c, 10, 0)).unwrap().len(), 1);
        assert_eq!(db.with(session::load).unwrap().len(), 1);
    }

    #[test]
    fn unrecordable_urls_never_reach_the_queue() {
        let db = Db::open_in_memory().unwrap();
        let writer = Writer::spawn(db.clone());
        writer.visit("about:blank", "");
        writer.visit("http://kite.localhost/newtab", "");
        writer.flush();
        assert!(db.with(|c| history::recent(c, 10, 0)).unwrap().is_empty());
    }

    #[test]
    fn a_full_batch_is_written_without_waiting_for_the_deadline() {
        let db = Db::open_in_memory().unwrap();
        let writer = Writer::spawn(db.clone());
        for i in 0..MAX_BATCH {
            writer.visit(&format!("https://s{i}.com/"), "");
        }
        // Sem flush: o lote cheio dispara a gravação sozinho (bem antes de 1 s).
        let start = Instant::now();
        loop {
            let n = db.with(|c| history::recent(c, 100, 0)).unwrap().len();
            if n == MAX_BATCH {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_millis(900),
                "só {n} gravadas"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
