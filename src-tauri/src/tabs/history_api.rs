//! API da página de histórico (`kite://history`), servida pelo protocolo interno.
//! A autenticação e o formato das respostas estão em [`super::internal_api`].

use serde::Deserialize;
use tauri::http::{Request, Response};

use super::internal_api::{authorized, error, json, param, params};
use crate::storage::history::{self, Filter, Sort};
use crate::storage::{Db, now_ms};

pub const API_PREFIX: &str = "/history/api/";
/// Itens por página (teto, mesmo que o pedido peça mais).
pub const MAX_LIMIT: usize = 200;
const DEFAULT_LIMIT: usize = 100;

fn list(db: &Db, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let p = params(request);
    let filter = Filter {
        q: param(&p, "q").unwrap_or_default().to_owned(),
        host: param(&p, "host").map(str::to_owned),
        since: param(&p, "since").and_then(|v| v.parse().ok()),
        until: param(&p, "until").and_then(|v| v.parse().ok()),
        sort: match param(&p, "sort") {
            Some("visits") => Sort::Visits,
            _ => Sort::Recent,
        },
    };
    let limit = param(&p, "limit")
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_LIMIT)
        .clamp(1, MAX_LIMIT);
    let offset = param(&p, "offset")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    match db.with(|c| history::query(c, &filter, limit, offset)) {
        Ok((items, total)) => json(
            200,
            &serde_json::json!({ "items": items, "total": total, "now": now_ms() }),
        ),
        Err(e) => error(500, &e.to_string()),
    }
}

#[derive(Deserialize)]
struct DeleteBody {
    urls: Vec<String>,
}

#[derive(Deserialize)]
struct ClearBody {
    since: Option<i64>,
    until: Option<i64>,
    /// Apagar tudo exige dizer isso: um corpo vazio nunca apaga o histórico inteiro.
    #[serde(default)]
    all: bool,
}

fn delete(db: &Db, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let Ok(body) = serde_json::from_slice::<DeleteBody>(request.body()) else {
        return error(400, "corpo inválido");
    };
    match db.with(|c| history::delete_urls(c, &body.urls)) {
        Ok(removed) => json(200, &serde_json::json!({ "removed": removed })),
        Err(e) => error(500, &e.to_string()),
    }
}

fn clear(db: &Db, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let Ok(body) = serde_json::from_slice::<ClearBody>(request.body()) else {
        return error(400, "corpo inválido");
    };
    if !body.all && body.since.is_none() && body.until.is_none() {
        return error(400, "informe um período ou all=true");
    }
    match db.with(|c| history::clear_range(c, body.since, body.until)) {
        Ok(removed) => json(200, &serde_json::json!({ "removed": removed })),
        Err(e) => error(500, &e.to_string()),
    }
}

/// Atende `/history/api/*`; `None` se o caminho não é da API.
pub fn handle(db: &Db, token: &str, request: &Request<Vec<u8>>) -> Option<Response<Vec<u8>>> {
    let action = request.uri().path().strip_prefix(API_PREFIX)?;
    let method = request.method().as_str();
    Some(match (method, action) {
        ("GET", "list") => list(db, request),
        ("POST", "delete" | "clear") if !authorized(request, token) => error(403, "não autorizado"),
        ("POST", "delete") => delete(db, request),
        ("POST", "clear") => clear(db, request),
        _ => error(404, "não encontrado"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::history::record_visit;

    const TOKEN: &str = "segredo";

    fn db() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            record_visit(c, "https://a.com/1", "Alpha", 1_000)?;
            record_visit(c, "https://a.com/2", "Beta", 2_000)?;
            record_visit(c, "https://b.com/", "Gama", 3_000)?;
            Ok(())
        })
        .unwrap();
        db
    }

    fn get(uri: &str) -> Request<Vec<u8>> {
        Request::builder()
            .method("GET")
            .uri(format!("http://kite.localhost{uri}"))
            .body(Vec::new())
            .unwrap()
    }

    fn post(path: &str, body: &str, token: Option<&str>, origin: Option<&str>) -> Request<Vec<u8>> {
        let mut builder = Request::builder()
            .method("POST")
            .uri(format!("http://kite.localhost{path}"));
        if let Some(t) = token {
            builder = builder.header("x-kite-token", t);
        }
        if let Some(o) = origin {
            builder = builder.header("origin", o);
        }
        builder.body(body.as_bytes().to_vec()).unwrap()
    }

    fn body(response: &Response<Vec<u8>>) -> serde_json::Value {
        serde_json::from_slice(response.body()).unwrap()
    }

    fn total(db: &Db) -> usize {
        db.with(|c| history::query(c, &Filter::default(), 1, 0))
            .unwrap()
            .1
    }

    #[test]
    fn list_returns_items_total_and_applies_filters() {
        let db = db();
        let all = handle(&db, TOKEN, &get("/history/api/list")).unwrap();
        assert_eq!(all.status(), 200);
        assert_eq!(body(&all)["total"], 3);
        assert_eq!(body(&all)["items"][0]["url"], "https://b.com/");

        let by_host = handle(&db, TOKEN, &get("/history/api/list?host=a.com")).unwrap();
        assert_eq!(body(&by_host)["total"], 2);

        let by_text = handle(&db, TOKEN, &get("/history/api/list?q=gama&sort=visits")).unwrap();
        assert_eq!(body(&by_text)["total"], 1);

        let by_period =
            handle(&db, TOKEN, &get("/history/api/list?since=1500&until=2500")).unwrap();
        assert_eq!(body(&by_period)["items"][0]["title"], "Beta");
    }

    #[test]
    fn list_paginates_and_caps_the_limit() {
        let db = db();
        let page = handle(&db, TOKEN, &get("/history/api/list?limit=1&offset=1")).unwrap();
        assert_eq!(body(&page)["items"].as_array().unwrap().len(), 1);
        assert_eq!(body(&page)["total"], 3);
        let huge = handle(&db, TOKEN, &get("/history/api/list?limit=999999")).unwrap();
        assert!(body(&huge)["items"].as_array().unwrap().len() <= MAX_LIMIT);
    }

    #[test]
    fn writes_without_the_token_are_refused_and_change_nothing() {
        let db = db();
        for (path, payload) in [
            ("/history/api/delete", r#"{"urls":["https://a.com/1"]}"#),
            ("/history/api/clear", r#"{"all":true}"#),
        ] {
            let none = handle(&db, TOKEN, &post(path, payload, None, None)).unwrap();
            assert_eq!(none.status(), 403, "{path} sem token");
            let wrong = handle(&db, TOKEN, &post(path, payload, Some("outro"), None)).unwrap();
            assert_eq!(wrong.status(), 403, "{path} token errado");
        }
        assert_eq!(total(&db), 3);
    }

    #[test]
    fn writes_from_a_foreign_origin_are_refused_even_with_the_token() {
        let db = db();
        let request = post(
            "/history/api/clear",
            r#"{"all":true}"#,
            Some(TOKEN),
            Some("https://evil.example"),
        );
        assert_eq!(handle(&db, TOKEN, &request).unwrap().status(), 403);
        assert_eq!(total(&db), 3);
    }

    #[test]
    fn an_empty_token_never_authorises() {
        let db = db();
        let request = post("/history/api/clear", r#"{"all":true}"#, Some(""), None);
        assert_eq!(handle(&db, "", &request).unwrap().status(), 403);
        assert_eq!(total(&db), 3);
    }

    #[test]
    fn delete_removes_the_given_urls() {
        let db = db();
        let request = post(
            "/history/api/delete",
            r#"{"urls":["https://a.com/1","https://nao-existe/"]}"#,
            Some(TOKEN),
            Some("http://kite.localhost"),
        );
        let response = handle(&db, TOKEN, &request).unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(body(&response)["removed"], 1);
        assert_eq!(total(&db), 2);
    }

    #[test]
    fn clear_needs_an_explicit_scope() {
        let db = db();
        for payload in ["{}", "", "lixo", r#"{"since":null}"#] {
            let request = post("/history/api/clear", payload, Some(TOKEN), None);
            assert_eq!(
                handle(&db, TOKEN, &request).unwrap().status(),
                400,
                "{payload:?}"
            );
        }
        assert_eq!(total(&db), 3, "corpo vazio nunca apaga tudo");
    }

    #[test]
    fn clear_by_period_and_clear_all() {
        let db = db();
        let period = post("/history/api/clear", r#"{"since":2500}"#, Some(TOKEN), None);
        assert_eq!(body(&handle(&db, TOKEN, &period).unwrap())["removed"], 1);
        assert_eq!(total(&db), 2);
        let all = post("/history/api/clear", r#"{"all":true}"#, Some(TOKEN), None);
        assert_eq!(body(&handle(&db, TOKEN, &all).unwrap())["removed"], 2);
        assert_eq!(total(&db), 0);
    }

    #[test]
    fn unknown_paths_and_methods_are_not_found() {
        let db = db();
        assert!(handle(&db, TOKEN, &get("/newtab")).is_none());
        assert_eq!(
            handle(&db, TOKEN, &get("/history/api/nada"))
                .unwrap()
                .status(),
            404
        );
        // `delete` por GET não existe: nada de efeito colateral em GET.
        let by_get = handle(&db, TOKEN, &get("/history/api/delete?urls=x")).unwrap();
        assert_eq!(by_get.status(), 404);
    }
}
