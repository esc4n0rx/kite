//! Histórico: uma linha por URL (contagem e última visita), com o host para o autocomplete.

use rusqlite::types::Value;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use tauri::Url;

use super::{Result, escape_like};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HistoryEntry {
    pub url: String,
    pub host: String,
    pub title: String,
    pub visit_count: i64,
    pub last_visit: i64,
}

/// Só páginas web entram no histórico (nada de `about:`, `data:` ou páginas internas).
pub fn is_recordable(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https")
            && u.host_str().is_some_and(|h| h != "kite.localhost")
    })
}

/// Host em minúsculas e sem `www.` (agrupa `www.site.com` com `site.com`).
pub fn host_key(url: &str) -> Option<String> {
    let host = Url::parse(url).ok()?.host_str()?.to_ascii_lowercase();
    Some(
        host.strip_prefix("www.")
            .map_or(host.clone(), str::to_owned),
    )
}

/// Registra uma visita: cria a linha ou soma 1 e atualiza data (e título, se vier um).
pub fn record_visit(conn: &Connection, url: &str, title: &str, at_ms: i64) -> Result<()> {
    let Some(host) = host_key(url).filter(|_| is_recordable(url)) else {
        return Ok(());
    };
    conn.execute(
        "INSERT INTO history (url, host, title, visit_count, last_visit)
         VALUES (?1, ?2, ?3, 1, ?4)
         ON CONFLICT (url) DO UPDATE SET
            visit_count = visit_count + 1,
            last_visit  = excluded.last_visit,
            title       = CASE WHEN excluded.title <> '' THEN excluded.title ELSE title END",
        params![url, host, title, at_ms],
    )?;
    Ok(())
}

/// Atualiza só o título (a página termina de carregar depois de registrada).
pub fn update_title(conn: &Connection, url: &str, title: &str) -> Result<()> {
    conn.execute(
        "UPDATE history SET title = ?2 WHERE url = ?1 AND ?2 <> ''",
        params![url, title],
    )?;
    Ok(())
}

fn entry(r: &rusqlite::Row<'_>) -> rusqlite::Result<HistoryEntry> {
    Ok(HistoryEntry {
        url: r.get(0)?,
        title: r.get(1)?,
        visit_count: r.get(2)?,
        last_visit: r.get(3)?,
        host: r.get(4)?,
    })
}

/// Busca por URL ou título; mais visitadas e mais recentes primeiro.
pub fn search(conn: &Connection, query: &str, limit: usize) -> Result<Vec<HistoryEntry>> {
    let mut stmt = conn.prepare_cached(
        r"SELECT url, title, visit_count, last_visit, host FROM history
          WHERE url LIKE ?1 ESCAPE '\' OR title LIKE ?1 ESCAPE '\'
          ORDER BY visit_count DESC, last_visit DESC
          LIMIT ?2",
    )?;
    let pattern = format!("%{}%", escape_like(query));
    let rows = stmt.query_map(params![pattern, limit as i64], entry)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Mais recentes primeiro (só os testes precisam; a página usa [`query`]).
#[cfg(test)]
pub fn recent(conn: &Connection, limit: usize, offset: usize) -> Result<Vec<HistoryEntry>> {
    let mut stmt = conn.prepare_cached(
        "SELECT url, title, visit_count, last_visit, host FROM history
         ORDER BY last_visit DESC LIMIT ?1 OFFSET ?2",
    )?;
    let rows = stmt.query_map(params![limit as i64, offset as i64], entry)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Os sites mais visitados, um por host (a página mais visitada de cada um), para a tela inicial.
pub fn top_sites(conn: &Connection, limit: usize) -> Result<Vec<HistoryEntry>> {
    let mut stmt = conn.prepare_cached(
        "SELECT url, title, visit_count, last_visit, host FROM (
             SELECT url, title, visit_count, last_visit, host,
                    ROW_NUMBER() OVER (PARTITION BY host ORDER BY visit_count DESC, last_visit DESC) AS rn,
                    SUM(visit_count) OVER (PARTITION BY host) AS total
             FROM history WHERE host != ''
         ) WHERE rn = 1 ORDER BY total DESC, last_visit DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![limit as i64], entry)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    /// Última visita primeiro.
    #[default]
    Recent,
    /// Mais visitadas primeiro.
    Visits,
}

/// Filtros da página de histórico. Todos opcionais e combináveis.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Filter {
    /// Texto contido na URL ou no título.
    #[serde(default)]
    pub q: String,
    /// Só deste site (sem `www.`).
    #[serde(default)]
    pub host: Option<String>,
    /// Última visita a partir daqui (inclusive), em ms.
    #[serde(default)]
    pub since: Option<i64>,
    /// Última visita antes daqui (exclusive), em ms.
    #[serde(default)]
    pub until: Option<i64>,
    #[serde(default)]
    pub sort: Sort,
}

impl Filter {
    /// `WHERE ...` e os valores, na ordem dos `?`.
    fn clause(&self) -> (String, Vec<Value>) {
        let mut conditions = Vec::new();
        let mut values = Vec::new();
        let q = self.q.trim();
        if !q.is_empty() {
            conditions.push(r"(url LIKE ? ESCAPE '\' OR title LIKE ? ESCAPE '\')");
            let pattern = format!("%{}%", escape_like(q));
            values.push(Value::from(pattern.clone()));
            values.push(Value::from(pattern));
        }
        if let Some(host) = self.host.as_deref().filter(|h| !h.is_empty()) {
            conditions.push("host = ?");
            values.push(Value::from(host.to_ascii_lowercase()));
        }
        if let Some(since) = self.since {
            conditions.push("last_visit >= ?");
            values.push(Value::from(since));
        }
        if let Some(until) = self.until {
            conditions.push("last_visit < ?");
            values.push(Value::from(until));
        }
        let clause = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conditions.join(" AND "))
        };
        (clause, values)
    }
}

/// Itens que casam com `filter`, na ordem pedida, e quantos casam no total (para paginar).
pub fn query(
    conn: &Connection,
    filter: &Filter,
    limit: usize,
    offset: usize,
) -> Result<(Vec<HistoryEntry>, usize)> {
    let (clause, mut values) = filter.clause();
    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM history {clause}"),
        rusqlite::params_from_iter(values.iter()),
        |r| r.get(0),
    )?;
    let order = match filter.sort {
        Sort::Recent => "last_visit DESC",
        Sort::Visits => "visit_count DESC, last_visit DESC",
    };
    values.push(Value::from(limit as i64));
    values.push(Value::from(offset as i64));
    let mut stmt = conn.prepare(&format!(
        "SELECT url, title, visit_count, last_visit, host FROM history {clause}
         ORDER BY {order} LIMIT ? OFFSET ?"
    ))?;
    let rows = stmt.query_map(rusqlite::params_from_iter(values.iter()), entry)?;
    Ok((rows.collect::<rusqlite::Result<_>>()?, total as usize))
}

/// Remove as URLs dadas. Devolve quantas existiam.
pub fn delete_urls(conn: &Connection, urls: &[String]) -> Result<usize> {
    let tx = conn.unchecked_transaction()?;
    let mut removed = 0;
    for url in urls {
        removed += tx.execute("DELETE FROM history WHERE url = ?1", [url])?;
    }
    tx.commit()?;
    Ok(removed)
}

/// Apaga o que teve a última visita em `[since, until)` (limites opcionais). Devolve quantas.
pub fn clear_range(conn: &Connection, since: Option<i64>, until: Option<i64>) -> Result<usize> {
    Ok(conn.execute(
        "DELETE FROM history WHERE last_visit >= ?1 AND last_visit < ?2",
        params![since.unwrap_or(i64::MIN), until.unwrap_or(i64::MAX)],
    )?)
}

/// Domínio mais visitado que começa com `prefix` (autocomplete inline), se houver.
pub fn complete_host(conn: &Connection, prefix: &str) -> Result<Option<String>> {
    let prefix = prefix.trim().to_ascii_lowercase();
    if prefix.is_empty() {
        return Ok(None);
    }
    let mut stmt = conn.prepare_cached(
        r"SELECT host FROM history WHERE host LIKE ?1 ESCAPE '\'
          GROUP BY host ORDER BY SUM(visit_count) DESC, MAX(last_visit) DESC LIMIT 1",
    )?;
    let mut rows = stmt.query(params![format!("{}%", escape_like(&prefix))])?;
    Ok(rows.next()?.map(|r| r.get(0)).transpose()?)
}

pub fn delete_url(conn: &Connection, url: &str) -> Result<()> {
    conn.execute("DELETE FROM history WHERE url = ?1", [url])?;
    Ok(())
}

/// Apaga o que foi visitado desde `since_ms` (`None` = tudo). Devolve quantas linhas.
pub fn clear_since(conn: &Connection, since_ms: Option<i64>) -> Result<usize> {
    Ok(conn.execute(
        "DELETE FROM history WHERE last_visit >= ?1",
        [since_ms.unwrap_or(i64::MIN)],
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Db;

    fn db() -> Db {
        Db::open_in_memory().unwrap()
    }

    fn visit(db: &Db, url: &str, title: &str, at: i64) {
        db.with(|c| record_visit(c, url, title, at)).unwrap();
    }

    fn recent_all(db: &Db) -> Vec<HistoryEntry> {
        db.with(|c| recent(c, 50, 0)).unwrap()
    }

    #[test]
    fn top_sites_groups_by_host_and_ranks_by_total_visits() {
        let db = Db::open_in_memory().unwrap();
        // a.com: 3 visitas no total (2 + 1); b.com: 2; c.com: 1.
        for (url, at) in [
            ("https://a.com/x", 1),
            ("https://a.com/x", 2),
            ("https://a.com/y", 3),
            ("https://www.b.com/", 4),
            ("https://b.com/", 5),
            ("https://c.com/", 6),
        ] {
            visit(&db, url, "", at);
        }
        let top = db.with(|c| top_sites(c, 2)).unwrap();
        let hosts: Vec<_> = top.iter().map(|e| e.host.as_str()).collect();
        assert_eq!(hosts, ["a.com", "b.com"]);
        assert_eq!(
            top[0].url, "https://a.com/x",
            "a página mais visitada do host"
        );
    }

    #[test]
    fn only_web_pages_are_recordable() {
        assert!(is_recordable("https://example.com/a"));
        assert!(is_recordable("http://localhost:3000/"));
        for no in [
            "about:blank",
            "data:text/html,x",
            "http://kite.localhost/newtab",
            "kite://localhost/newtab",
            "file:///c:/x",
            "lixo",
        ] {
            assert!(!is_recordable(no), "{no}");
        }
    }

    #[test]
    fn visits_accumulate_and_keep_the_latest_title() {
        let db = db();
        visit(&db, "https://a.com/", "A", 100);
        visit(&db, "https://a.com/", "", 200);
        let all = recent_all(&db);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].visit_count, 2);
        assert_eq!(all[0].last_visit, 200);
        assert_eq!(all[0].title, "A"); // título vazio não apaga o anterior
    }

    #[test]
    fn internal_pages_are_ignored() {
        let db = db();
        visit(&db, "about:blank", "", 1);
        visit(&db, "http://kite.localhost/newtab", "", 1);
        assert!(recent_all(&db).is_empty());
    }

    #[test]
    fn search_matches_url_and_title_case_insensitively() {
        let db = db();
        visit(&db, "https://github.com/rust-lang", "Rust Language", 1);
        visit(&db, "https://example.com/", "Example", 2);
        let by_title = db.with(|c| search(c, "rust language", 10)).unwrap();
        assert_eq!(by_title.len(), 1);
        let by_url = db.with(|c| search(c, "EXAMPLE", 10)).unwrap();
        assert_eq!(by_url[0].url, "https://example.com/");
    }

    #[test]
    fn search_treats_wildcards_literally() {
        let db = db();
        visit(&db, "https://a.com/100%25", "x", 1);
        visit(&db, "https://b.com/", "y", 1);
        assert_eq!(db.with(|c| search(c, "%", 10)).unwrap().len(), 1);
        assert!(db.with(|c| search(c, "_", 10)).unwrap().is_empty());
    }

    #[test]
    fn most_visited_comes_first() {
        let db = db();
        visit(&db, "https://rare.com/", "rare", 9);
        for t in 0..3 {
            visit(&db, "https://often.com/", "often", t);
        }
        let hits = db.with(|c| search(c, "com", 10)).unwrap();
        assert_eq!(hits[0].url, "https://often.com/");
    }

    #[test]
    fn autocomplete_picks_the_most_visited_host_without_www() {
        let db = db();
        visit(&db, "https://www.github.com/a", "", 1);
        visit(&db, "https://github.com/b", "", 2);
        visit(&db, "https://gitlab.com/", "", 3);
        let complete = |p: &str| db.with(|c| complete_host(c, p)).unwrap();
        assert_eq!(complete("git").as_deref(), Some("github.com"));
        assert_eq!(complete("gitl").as_deref(), Some("gitlab.com"));
        assert_eq!(complete("zzz"), None);
        assert_eq!(complete(""), None);
    }

    #[test]
    fn clear_by_period() {
        let db = db();
        visit(&db, "https://old.com/", "", 100);
        visit(&db, "https://new.com/", "", 900);
        assert_eq!(db.with(|c| clear_since(c, Some(500))).unwrap(), 1);
        let left = recent_all(&db);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].url, "https://old.com/");
        db.with(|c| clear_since(c, None)).unwrap();
        assert!(recent_all(&db).is_empty());
    }

    #[test]
    fn recent_pages_through_results() {
        let db = db();
        for i in 0..5 {
            visit(&db, &format!("https://s{i}.com/"), "", i);
        }
        let page = db.with(|c| recent(c, 2, 2)).unwrap();
        assert_eq!(page.len(), 2);
        assert_eq!(page[0].url, "https://s2.com/");
    }

    fn seed(db: &Db) {
        visit(db, "https://www.github.com/rust", "Rust no GitHub", 1_000);
        visit(db, "https://github.com/rust", "Rust no GitHub", 1_100);
        visit(db, "https://example.com/a", "Exemplo A", 2_000);
        visit(db, "https://example.com/b", "Exemplo B", 3_000);
        visit(db, "https://example.com/b", "", 3_500);
        visit(db, "https://rust-lang.org/", "Rust", 4_000);
    }

    fn urls(found: &(Vec<HistoryEntry>, usize)) -> Vec<&str> {
        found.0.iter().map(|e| e.url.as_str()).collect()
    }

    #[test]
    fn query_without_filters_lists_everything_most_recent_first() {
        let db = db();
        seed(&db);
        let found = db.with(|c| query(c, &Filter::default(), 50, 0)).unwrap();
        assert_eq!(found.1, 5);
        assert_eq!(urls(&found)[0], "https://rust-lang.org/");
        assert_eq!(urls(&found)[1], "https://example.com/b");
    }

    #[test]
    fn query_filters_combine() {
        let db = db();
        seed(&db);
        let filter = Filter {
            q: "exemplo".into(),
            since: Some(2_500),
            ..Filter::default()
        };
        let found = db.with(|c| query(c, &filter, 50, 0)).unwrap();
        assert_eq!(urls(&found), ["https://example.com/b"]);
        assert_eq!(found.1, 1);
    }

    #[test]
    fn query_by_host_ignores_www_and_case() {
        let db = db();
        seed(&db);
        let filter = Filter {
            host: Some("GitHub.com".into()),
            ..Filter::default()
        };
        let found = db.with(|c| query(c, &filter, 50, 0)).unwrap();
        assert_eq!(found.1, 2);
        assert!(found.0.iter().all(|e| e.host == "github.com"));
    }

    #[test]
    fn query_period_is_since_inclusive_until_exclusive() {
        let db = db();
        seed(&db);
        let filter = Filter {
            since: Some(2_000),
            until: Some(3_500),
            ..Filter::default()
        };
        let found = db.with(|c| query(c, &filter, 50, 0)).unwrap();
        // `b` foi visitada de novo às 3_500, então já está fora do período.
        assert_eq!(urls(&found), ["https://example.com/a"]);
    }

    #[test]
    fn query_sorts_by_visits_and_paginates_with_the_full_total() {
        let db = db();
        seed(&db);
        let by_visits = Filter {
            sort: Sort::Visits,
            ..Filter::default()
        };
        let page = db.with(|c| query(c, &by_visits, 2, 0)).unwrap();
        assert_eq!(urls(&page)[0], "https://example.com/b"); // 2 visitas
        assert_eq!(page.1, 5, "total não depende do limite");
        let next = db.with(|c| query(c, &by_visits, 2, 2)).unwrap();
        assert_eq!(next.0.len(), 2);
        assert_ne!(urls(&next), urls(&page));
    }

    #[test]
    fn query_treats_wildcards_in_text_literally() {
        let db = db();
        visit(&db, "https://a.com/100%25", "x", 1);
        visit(&db, "https://b.com/", "y", 2);
        let filter = Filter {
            q: "%".into(),
            ..Filter::default()
        };
        assert_eq!(db.with(|c| query(c, &filter, 10, 0)).unwrap().1, 1);
    }

    #[test]
    fn delete_urls_removes_only_the_given_ones() {
        let db = db();
        seed(&db);
        let gone = vec![
            "https://example.com/a".to_owned(),
            "https://nao-existe.com/".to_owned(),
        ];
        assert_eq!(db.with(|c| delete_urls(c, &gone)).unwrap(), 1);
        assert_eq!(
            db.with(|c| query(c, &Filter::default(), 50, 0)).unwrap().1,
            4
        );
    }

    #[test]
    fn clear_range_respects_both_limits() {
        let db = db();
        seed(&db);
        assert_eq!(
            db.with(|c| clear_range(c, Some(2_000), Some(3_500)))
                .unwrap(),
            1
        );
        assert_eq!(db.with(|c| clear_range(c, None, Some(1_500))).unwrap(), 2);
        assert_eq!(db.with(|c| clear_range(c, Some(3_500), None)).unwrap(), 2);
        assert_eq!(
            db.with(|c| query(c, &Filter::default(), 50, 0)).unwrap().1,
            0
        );
    }

    #[test]
    fn delete_one_url() {
        let db = db();
        visit(&db, "https://a.com/", "", 1);
        db.with(|c| delete_url(c, "https://a.com/")).unwrap();
        assert!(recent_all(&db).is_empty());
    }

    #[test]
    fn update_title_ignores_blank() {
        let db = db();
        visit(&db, "https://a.com/", "Velho", 1);
        db.with(|c| update_title(c, "https://a.com/", "")).unwrap();
        assert_eq!(recent_all(&db)[0].title, "Velho");
        db.with(|c| update_title(c, "https://a.com/", "Novo"))
            .unwrap();
        assert_eq!(recent_all(&db)[0].title, "Novo");
    }
}
