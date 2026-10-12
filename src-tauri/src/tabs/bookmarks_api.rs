//! API da página de gerenciamento de favoritos (`kite://bookmarks`).
//! A autenticação e o formato das respostas estão em [`super::internal_api`]; toda escrita exige
//! o token e avisa o shell (`notify`) para a barra da sidebar se atualizar.

use serde::Deserialize;
use tauri::http::{Request, Response};

use super::internal_api::{authorized, error, json};
use crate::favorites::bookmarkable;
use crate::storage::bookmarks::{self, BAR_LIMIT};
use crate::storage::{Db, now_ms};

pub const API_PREFIX: &str = "/bookmarks/api/";
const MAX_NAME: usize = 100;
const MAX_TITLE: usize = 300;
const MAX_URL: usize = 2048;

#[derive(Deserialize)]
struct NewFolder {
    name: String,
    parent_id: Option<i64>,
}

#[derive(Deserialize)]
struct RenameFolder {
    id: i64,
    name: String,
}

#[derive(Deserialize)]
struct RenameBookmark {
    id: i64,
    title: String,
}

#[derive(Deserialize)]
struct ById {
    id: i64,
}

#[derive(Deserialize)]
struct NewBookmark {
    url: String,
    #[serde(default)]
    title: String,
    folder_id: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Bookmark,
    Folder,
}

#[derive(Deserialize)]
struct Move {
    kind: Kind,
    id: i64,
    parent_id: Option<i64>,
    index: usize,
}

/// Nome de pasta/título válidos: sem espaços nas pontas, não vazios (quando exigido) e curtos.
fn clean(text: &str, max: usize) -> Option<String> {
    let text = text.trim();
    (text.chars().count() <= max).then(|| text.to_owned())
}

fn ok(extra: serde_json::Value) -> Response<Vec<u8>> {
    let mut body = serde_json::json!({ "ok": true });
    if let (Some(base), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        base.extend(extra.clone());
    }
    json(200, &body)
}

fn storage_error(e: &crate::storage::StorageError) -> Response<Vec<u8>> {
    error(500, &e.to_string())
}

fn parse<T: for<'de> Deserialize<'de>>(request: &Request<Vec<u8>>) -> Option<T> {
    serde_json::from_slice(request.body()).ok()
}

/// Atende `/bookmarks/api/*`; `None` se o caminho não é da API. `notify` roda depois de cada
/// escrita bem-sucedida.
pub fn handle(
    db: &Db,
    token: &str,
    request: &Request<Vec<u8>>,
    notify: &dyn Fn(),
) -> Option<Response<Vec<u8>>> {
    let action = request.uri().path().strip_prefix(API_PREFIX)?;
    let method = request.method().as_str();
    if method == "GET" && action == "tree" {
        return Some(match db.with(bookmarks::tree) {
            Ok(tree) => json(
                200,
                &serde_json::json!({ "tree": tree, "bar_limit": BAR_LIMIT }),
            ),
            Err(e) => storage_error(&e),
        });
    }
    if method != "POST" {
        return Some(error(404, "não encontrado"));
    }
    if !authorized(request, token) {
        return Some(error(403, "não autorizado"));
    }
    let response = write(db, action, request);
    if response.status() == 200 {
        notify();
    }
    Some(response)
}

fn write(db: &Db, action: &str, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    match action {
        "create_folder" => {
            let Some(body) = parse::<NewFolder>(request) else {
                return error(400, "corpo inválido");
            };
            let Some(name) = clean(&body.name, MAX_NAME).filter(|n| !n.is_empty()) else {
                return error(400, "nome inválido");
            };
            match db.with(|c| bookmarks::create_folder(c, &name, body.parent_id)) {
                Ok(folder) => ok(serde_json::json!({ "id": folder.id })),
                Err(_) => error(400, "pasta de destino inválida"),
            }
        }
        "rename_folder" => {
            let Some(body) = parse::<RenameFolder>(request) else {
                return error(400, "corpo inválido");
            };
            let Some(name) = clean(&body.name, MAX_NAME).filter(|n| !n.is_empty()) else {
                return error(400, "nome inválido");
            };
            match db.with(|c| bookmarks::rename_folder(c, body.id, &name)) {
                Ok(()) => ok(serde_json::json!({})),
                Err(e) => storage_error(&e),
            }
        }
        "delete_folder" => {
            let Some(body) = parse::<ById>(request) else {
                return error(400, "corpo inválido");
            };
            match db.with(|c| bookmarks::delete_folder(c, body.id)) {
                Ok(true) => ok(serde_json::json!({})),
                Ok(false) => error(404, "pasta não encontrada"),
                Err(e) => storage_error(&e),
            }
        }
        "rename" => {
            let Some(body) = parse::<RenameBookmark>(request) else {
                return error(400, "corpo inválido");
            };
            let Some(title) = clean(&body.title, MAX_TITLE) else {
                return error(400, "título inválido");
            };
            match db.with(|c| bookmarks::rename(c, body.id, &title)) {
                Ok(()) => ok(serde_json::json!({})),
                Err(e) => storage_error(&e),
            }
        }
        "delete" => {
            let Some(body) = parse::<ById>(request) else {
                return error(400, "corpo inválido");
            };
            match db.with(|c| bookmarks::remove(c, body.id)) {
                Ok(true) => ok(serde_json::json!({})),
                Ok(false) => error(404, "favorito não encontrado"),
                Err(e) => storage_error(&e),
            }
        }
        "add" => {
            let Some(body) = parse::<NewBookmark>(request) else {
                return error(400, "corpo inválido");
            };
            let url = body.url.trim();
            if url.len() > MAX_URL || !bookmarkable(url) {
                return error(400, "só endereços http(s) viram favorito");
            }
            let Some(title) = clean(&body.title, MAX_TITLE) else {
                return error(400, "título inválido");
            };
            match db.with(|c| bookmarks::add(c, url, &title, body.folder_id, now_ms())) {
                Ok(b) => ok(serde_json::json!({ "id": b.id })),
                Err(_) => error(400, "pasta de destino inválida"),
            }
        }
        "move" => {
            let Some(body) = parse::<Move>(request) else {
                return error(400, "corpo inválido");
            };
            let moved = db.with(|c| match body.kind {
                Kind::Bookmark => bookmarks::move_bookmark(c, body.id, body.parent_id, body.index),
                Kind::Folder => bookmarks::move_folder(c, body.id, body.parent_id, body.index),
            });
            match moved {
                Ok(true) => ok(serde_json::json!({})),
                Ok(false) => error(409, "movimento inválido"),
                Err(e) => storage_error(&e),
            }
        }
        _ => error(404, "não encontrado"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const TOKEN: &str = "segredo";

    fn db() -> Db {
        Db::open_in_memory().unwrap()
    }

    fn get(path: &str) -> Request<Vec<u8>> {
        Request::builder()
            .method("GET")
            .uri(format!("http://kite.localhost{path}"))
            .body(Vec::new())
            .unwrap()
    }

    fn post(action: &str, body: &str) -> Request<Vec<u8>> {
        Request::builder()
            .method("POST")
            .uri(format!("http://kite.localhost{API_PREFIX}{action}"))
            .header("x-kite-token", TOKEN)
            .body(body.as_bytes().to_vec())
            .unwrap()
    }

    /// Responde e conta quantas vezes o shell foi avisado.
    fn call(db: &Db, request: &Request<Vec<u8>>) -> (Response<Vec<u8>>, usize) {
        let notified = Cell::new(0);
        let response = handle(db, TOKEN, request, &|| notified.set(notified.get() + 1)).unwrap();
        (response, notified.get())
    }

    fn body(response: &Response<Vec<u8>>) -> serde_json::Value {
        serde_json::from_slice(response.body()).unwrap()
    }

    fn tree(db: &Db) -> bookmarks::Tree {
        db.with(bookmarks::tree).unwrap()
    }

    #[test]
    fn reading_the_tree_needs_no_token() {
        let db = db();
        let (response, notified) = call(&db, &get("/bookmarks/api/tree"));
        assert_eq!(response.status(), 200);
        assert_eq!(body(&response)["bar_limit"], BAR_LIMIT);
        assert_eq!(notified, 0);
    }

    #[test]
    fn writes_without_the_token_change_nothing_and_do_not_notify() {
        let db = db();
        let mut request = post("create_folder", r#"{"name":"X"}"#);
        request.headers_mut().remove("x-kite-token");
        let (response, notified) = call(&db, &request);
        assert_eq!(response.status(), 403);
        assert_eq!(notified, 0);
        assert!(tree(&db).folders.is_empty());
    }

    #[test]
    fn writes_from_a_foreign_origin_are_refused() {
        let db = db();
        let mut request = post("create_folder", r#"{"name":"X"}"#);
        request
            .headers_mut()
            .insert("origin", "https://evil.example".parse().unwrap());
        assert_eq!(call(&db, &request).0.status(), 403);
        assert!(tree(&db).folders.is_empty());
    }

    #[test]
    fn folders_can_be_created_renamed_and_deleted_with_notifications() {
        let db = db();
        let (created, n1) = call(&db, &post("create_folder", r#"{"name":"  Trabalho  "}"#));
        assert_eq!(created.status(), 200);
        assert_eq!(n1, 1);
        let id = body(&created)["id"].as_i64().unwrap();
        assert_eq!(
            tree(&db).folders[0].name,
            "Trabalho",
            "espaços nas pontas saem"
        );

        let (_, n2) = call(
            &db,
            &post(
                "rename_folder",
                &format!(r#"{{"id":{id},"name":"Estudos"}}"#),
            ),
        );
        assert_eq!(n2, 1);
        assert_eq!(tree(&db).folders[0].name, "Estudos");

        let (gone, _) = call(&db, &post("delete_folder", &format!(r#"{{"id":{id}}}"#)));
        assert_eq!(gone.status(), 200);
        assert!(tree(&db).folders.is_empty());
        assert_eq!(
            call(&db, &post("delete_folder", &format!(r#"{{"id":{id}}}"#)))
                .0
                .status(),
            404
        );
    }

    #[test]
    fn invalid_names_and_bodies_are_rejected_without_notifying() {
        let db = db();
        let too_long = "x".repeat(MAX_NAME + 1);
        for payload in [
            r#"{"name":""}"#.to_owned(),
            r#"{"name":"   "}"#.to_owned(),
            format!(r#"{{"name":"{too_long}"}}"#),
            "lixo".to_owned(),
            "{}".to_owned(),
        ] {
            let (response, notified) = call(&db, &post("create_folder", &payload));
            assert_eq!(response.status(), 400, "{payload}");
            assert_eq!(notified, 0);
        }
        assert!(tree(&db).folders.is_empty());
    }

    #[test]
    fn a_folder_inside_a_missing_parent_is_rejected() {
        let db = db();
        let (response, _) = call(
            &db,
            &post("create_folder", r#"{"name":"X","parent_id":999}"#),
        );
        assert_eq!(response.status(), 400);
    }

    #[test]
    fn only_web_addresses_can_be_added() {
        let db = db();
        for url in [
            "javascript:alert(1)",
            "file:///c:/x",
            "kite://history",
            "lixo",
            "",
        ] {
            let payload = serde_json::json!({ "url": url, "title": "x" }).to_string();
            assert_eq!(call(&db, &post("add", &payload)).0.status(), 400, "{url}");
        }
        let ok = serde_json::json!({ "url": "https://example.com/", "title": "Ex" }).to_string();
        assert_eq!(call(&db, &post("add", &ok)).0.status(), 200);
        assert_eq!(tree(&db).bookmarks.len(), 1);
    }

    #[test]
    fn bookmarks_can_be_renamed_and_deleted() {
        let db = db();
        let created = call(&db, &post("add", r#"{"url":"https://a.com/","title":"A"}"#)).0;
        let id = body(&created)["id"].as_i64().unwrap();
        call(
            &db,
            &post("rename", &format!(r#"{{"id":{id},"title":"Novo"}}"#)),
        );
        assert_eq!(tree(&db).bookmarks[0].title, "Novo");
        assert_eq!(
            call(&db, &post("delete", &format!(r#"{{"id":{id}}}"#)))
                .0
                .status(),
            200
        );
        assert!(tree(&db).bookmarks.is_empty());
        assert_eq!(
            call(&db, &post("delete", &format!(r#"{{"id":{id}}}"#)))
                .0
                .status(),
            404
        );
    }

    #[test]
    fn move_organises_items_and_refuses_cycles() {
        let db = db();
        let parent = body(&call(&db, &post("create_folder", r#"{"name":"P"}"#)).0)["id"]
            .as_i64()
            .unwrap();
        let child = body(
            &call(
                &db,
                &post(
                    "create_folder",
                    &format!(r#"{{"name":"C","parent_id":{parent}}}"#),
                ),
            )
            .0,
        )["id"]
            .as_i64()
            .unwrap();
        let bm = body(&call(&db, &post("add", r#"{"url":"https://a.com/","title":"A"}"#)).0)["id"]
            .as_i64()
            .unwrap();

        let into_child =
            format!(r#"{{"kind":"bookmark","id":{bm},"parent_id":{child},"index":0}}"#);
        assert_eq!(call(&db, &post("move", &into_child)).0.status(), 200);
        assert_eq!(tree(&db).folders[0].folders[0].bookmarks.len(), 1);

        let cycle = format!(r#"{{"kind":"folder","id":{parent},"parent_id":{child},"index":0}}"#);
        let (refused, notified) = call(&db, &post("move", &cycle));
        assert_eq!(refused.status(), 409);
        assert_eq!(notified, 0);
        assert_eq!(tree(&db).folders[0].name, "P", "nada mudou");
    }

    #[test]
    fn unknown_actions_and_get_writes_are_not_found() {
        let db = db();
        assert_eq!(call(&db, &post("explode", "{}")).0.status(), 404);
        assert_eq!(
            call(&db, &get("/bookmarks/api/create_folder?name=x"))
                .0
                .status(),
            404
        );
        assert!(handle(&db, TOKEN, &get("/history/api/list"), &|| {}).is_none());
    }
}
