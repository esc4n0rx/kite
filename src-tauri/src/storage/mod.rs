//! Persistência em SQLite (modo WAL): histórico, favoritos, configurações, sessão e favicons.
//!
//! Uma única conexão atrás de um `Mutex`: as escritas são pequenas e em lote (histórico) e o
//! SQLite serializa de qualquer forma. Cada repositório é um módulo de funções sobre
//! `&Connection`, o que permite testá-los com um banco em memória.

pub mod bookmarks;
pub mod downloads;
pub mod favicons;
pub mod history;
mod migrations;
pub mod permissions;
pub mod session;
pub mod settings;
mod writer;

pub use writer::Writer;

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::Connection;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("banco de dados: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("disco: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, StorageError>;

/// Escapa `%`, `_` e `\` para usar o texto num `LIKE ... ESCAPE '\'`.
pub(crate) fn escape_like(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// Período a apagar em "Limpar dados de navegação".
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClearPeriod {
    Hour,
    Day,
    Week,
    All,
}

impl ClearPeriod {
    /// Início do período em ms (`None` = desde sempre).
    pub fn since(self, now_ms: i64) -> Option<i64> {
        const HOUR: i64 = 3_600_000;
        match self {
            Self::Hour => Some(now_ms - HOUR),
            Self::Day => Some(now_ms - 24 * HOUR),
            Self::Week => Some(now_ms - 7 * 24 * HOUR),
            Self::All => None,
        }
    }
}

/// Apaga o histórico do período (e, ao apagar tudo, o cache de favicons). Favoritos e sessão
/// não são tocados. Devolve quantas entradas de histórico saíram.
#[tauri::command]
pub fn clear_browsing_data(
    db: tauri::State<'_, Db>,
    period: ClearPeriod,
) -> std::result::Result<usize, String> {
    db.with(|conn| {
        let removed = history::clear_since(conn, period.since(now_ms()))?;
        if period == ClearPeriod::All {
            favicons::clear(conn)?;
        }
        Ok(removed)
    })
    .map_err(|e| e.to_string())
}

/// Um atalho da tela inicial.
#[derive(serde::Serialize)]
pub struct TopSite {
    pub url: String,
    pub title: String,
    pub host: String,
    /// Ícone em cache, como `data:` URI.
    pub favicon: Option<String>,
}

/// Sites mais visitados para a tela inicial.
#[tauri::command]
pub fn top_sites(
    db: tauri::State<'_, Db>,
    limit: usize,
) -> std::result::Result<Vec<TopSite>, String> {
    db.with(|conn| {
        let now = now_ms();
        Ok(history::top_sites(conn, limit.min(24))?
            .into_iter()
            .map(|entry| TopSite {
                favicon: favicons::get(conn, &entry.host, now)
                    .ok()
                    .flatten()
                    .map(|icon| icon.data_uri()),
                url: entry.url,
                title: entry.title,
                host: entry.host,
            })
            .collect())
    })
    .map_err(|e| e.to_string())
}

/// Esquece uma página do histórico.
#[tauri::command]
pub fn forget_visit(db: tauri::State<'_, Db>, url: String) -> std::result::Result<(), String> {
    db.with(|conn| history::delete_url(conn, &url))
        .map_err(|e| e.to_string())
}

/// Milissegundos desde a época Unix.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Diretório de dados do Kite. Em builds de debug, `KITE_DATA_DIR` o troca (testes não mexem nos
/// dados reais).
pub fn data_dir<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Option<std::path::PathBuf> {
    use tauri::Manager;

    #[cfg(any(debug_assertions, feature = "bench"))]
    let custom = std::env::var_os("KITE_DATA_DIR").map(std::path::PathBuf::from);
    #[cfg(not(any(debug_assertions, feature = "bench")))]
    let custom: Option<std::path::PathBuf> = None;
    custom.or_else(|| app.path().app_data_dir().ok())
}

/// Abre o banco no diretório de dados do app e o registra no Tauri. Se não abrir, cai para um
/// banco em memória e avisa no stderr.
///
/// Em builds de debug, `KITE_DATA_DIR` troca o diretório (testes não mexem nos dados reais).
pub fn setup<R: tauri::Runtime>(app: &tauri::App<R>) {
    use tauri::Manager;

    let dir = data_dir(app.handle());
    let db = dir
        .map(|dir| Db::open(&dir.join("kite.db")))
        .unwrap_or_else(|| Err(std::io::Error::other("sem diretório de dados").into()))
        .unwrap_or_else(|error| {
            eprintln!("não consegui abrir o banco ({error}); usando memória");
            Db::open_in_memory().expect("SQLite em memória sempre abre")
        });
    app.manage(Writer::spawn(db.clone()));
    app.manage(db);
}

/// Banco do Kite, gerenciado pelo Tauri.
#[derive(Clone)]
pub struct Db(Arc<Mutex<Connection>>);

impl Db {
    /// Abre (criando, se preciso) o banco em `path` e aplica as migrations pendentes.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        // WAL: leituras não bloqueiam a escrita e o `fsync` fica por conta do checkpoint.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::prepare(conn)
    }

    /// Banco só em memória: serve aos testes e de reserva se o arquivo não abrir (o Kite segue
    /// funcionando, só não lembra nada depois de fechar).
    pub fn open_in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        migrations::apply(&mut conn)?;
        Ok(Self(Arc::new(Mutex::new(conn))))
    }

    /// Roda `f` com a conexão. Um lock envenenado (pânico em outra thread) não derruba o app:
    /// o SQLite mantém a consistência por transação.
    pub fn with<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        f(&self.lock())
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db_path(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("kite-test-{name}-{}", now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("kite.db")
    }

    #[test]
    fn data_survives_closing_and_reopening() {
        let path = temp_db_path("reopen");
        {
            let db = Db::open(&path).unwrap();
            db.with(|c| settings::set(c, "k", "v")).unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(
            db.with(|c| settings::get(c, "k")).unwrap().as_deref(),
            Some("v")
        );
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn file_databases_use_wal() {
        let path = temp_db_path("wal");
        let db = Db::open(&path).unwrap();
        let mode: String = db
            .with(|c| Ok(c.pragma_query_value(None, "journal_mode", |r| r.get(0))?))
            .unwrap();
        assert_eq!(mode.to_lowercase(), "wal");
        drop(db);
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn opening_creates_missing_directories() {
        let path = temp_db_path("nested").parent().unwrap().join("a/b/kite.db");
        assert!(Db::open(&path).is_ok());
        std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap().parent().unwrap()).ok();
    }

    /// Benchmark manual: `cargo test --release bench_large_history -- --ignored --nocapture`.
    #[test]
    #[ignore = "benchmark manual"]
    fn bench_large_history() {
        use std::time::Instant;
        let path = temp_db_path("bench");
        {
            let db = Db::open(&path).unwrap();
            db.with(|c| {
                let tx = c.unchecked_transaction()?;
                for i in 0..20_000 {
                    history::record_visit(
                        &tx,
                        &format!("https://site{}.example.com/pagina/{i}", i % 700),
                        &format!("Página {i} do site {}", i % 700),
                        i,
                    )?;
                }
                tx.commit()?;
                Ok(())
            })
            .unwrap();
        }
        let t = Instant::now();
        let db = Db::open(&path).unwrap();
        let open = t.elapsed();
        let t = Instant::now();
        let hits = db.with(|c| history::search(c, "site42", 8)).unwrap();
        let search = t.elapsed();
        let t = Instant::now();
        let host = db.with(|c| history::complete_host(c, "site4")).unwrap();
        let complete = t.elapsed();
        let t = Instant::now();
        let recent = db.with(|c| history::recent(c, 200, 0)).unwrap();
        let recent_t = t.elapsed();
        let t = Instant::now();
        db.with(session::load).unwrap();
        let load_session = t.elapsed();
        println!(
            "20k linhas: abrir={open:?} busca={search:?} ({} itens) autocomplete={complete:?} ({host:?}) recentes={recent_t:?} ({}) sessao={load_session:?}",
            hits.len(),
            recent.len()
        );
        assert!(open.as_millis() < 100, "abrir o banco levou {open:?}");
        assert!(search.as_millis() < 100, "busca levou {search:?}");
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn clear_periods_reach_back_the_right_amount() {
        let now = 10_000_000_000;
        assert_eq!(ClearPeriod::Hour.since(now), Some(now - 3_600_000));
        assert_eq!(ClearPeriod::Day.since(now), Some(now - 86_400_000));
        assert_eq!(ClearPeriod::Week.since(now), Some(now - 604_800_000));
        assert_eq!(ClearPeriod::All.since(now), None);
    }

    #[test]
    fn clearing_all_keeps_bookmarks_and_session() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            history::record_visit(c, "https://a.com/", "A", 1)?;
            bookmarks::add(c, "https://b.com/", "B", None, 1)?;
            favicons::put(c, "a.com", "image/png", &[1], 1)?;
            Ok(())
        })
        .unwrap();
        db.with(|c| {
            history::clear_since(c, ClearPeriod::All.since(now_ms()))?;
            favicons::clear(c)
        })
        .unwrap();
        assert!(db.with(|c| history::recent(c, 10, 0)).unwrap().is_empty());
        assert_eq!(db.with(|c| bookmarks::list(c, None)).unwrap().len(), 1);
        assert!(db.with(|c| favicons::get(c, "a.com", 1)).unwrap().is_none());
    }

    #[test]
    fn foreign_keys_are_enforced() {
        let db = Db::open_in_memory().unwrap();
        let orphan = db.with(|c| {
            Ok(c.execute(
                "INSERT INTO bookmarks (folder_id, url, created_at) VALUES (999, 'https://x.com/', 0)",
                [],
            ))
        });
        assert!(orphan.unwrap().is_err());
    }
}
