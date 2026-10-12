//! API da página de downloads (`kite://downloads`). Autenticação e formato das respostas em
//! [`super::internal_api`]; leitura (`GET list`) é aberta, qualquer ação (`POST`) exige o token.
//!
//! O roteamento é puro ([`route`]) e testável sem app; [`handle`] executa a ação escolhida.

use serde::Deserialize;
use tauri::http::{Request, Response};
use tauri::{AppHandle, Manager, Runtime};

use super::internal_api::{authorized, error, json};
use crate::downloads::model::DownloadId;
use crate::downloads::{self, DownloadError, Downloads};

pub const API_PREFIX: &str = "/downloads/api/";

/// O que uma requisição `POST` autorizada pede.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Pause(DownloadId),
    Resume(DownloadId),
    Cancel(DownloadId),
    Open(DownloadId),
    Reveal(DownloadId),
    Remove(DownloadId),
    ClearFinished,
    SetSettings { dir: Option<String>, ask: bool },
    ChooseFolder,
}

/// Resultado do roteamento de uma requisição.
pub enum Route {
    List,
    Do(Command),
    /// Resposta pronta (erro de autorização, corpo inválido, rota desconhecida).
    Reply(Response<Vec<u8>>),
}

#[derive(Deserialize)]
struct ById {
    id: DownloadId,
}

#[derive(Deserialize)]
struct Settings {
    dir: Option<String>,
    ask: bool,
}

/// Decide o que fazer com a requisição; `None` se o caminho não é desta API.
pub fn route(token: &str, request: &Request<Vec<u8>>) -> Option<Route> {
    let action = request.uri().path().strip_prefix(API_PREFIX)?;
    let method = request.method().as_str();
    if method == "GET" && action == "list" {
        return Some(Route::List);
    }
    if method != "POST" {
        return Some(Route::Reply(error(404, "não encontrado")));
    }
    if !authorized(request, token) {
        return Some(Route::Reply(error(403, "não autorizado")));
    }
    let id = || {
        serde_json::from_slice::<ById>(request.body())
            .ok()
            .map(|b| b.id)
    };
    let command = match action {
        "pause" => id().map(Command::Pause),
        "resume" => id().map(Command::Resume),
        "cancel" => id().map(Command::Cancel),
        "open" => id().map(Command::Open),
        "reveal" => id().map(Command::Reveal),
        "remove" => id().map(Command::Remove),
        "clear_finished" => Some(Command::ClearFinished),
        "choose_folder" => Some(Command::ChooseFolder),
        "set_settings" => serde_json::from_slice::<Settings>(request.body())
            .ok()
            .map(|s| Command::SetSettings {
                dir: s.dir,
                ask: s.ask,
            }),
        _ => return Some(Route::Reply(error(404, "não encontrado"))),
    };
    Some(match command {
        Some(command) => Route::Do(command),
        None => Route::Reply(error(400, "corpo inválido")),
    })
}

fn settings_json<R: Runtime>(app: &AppHandle<R>) -> serde_json::Value {
    serde_json::to_value(downloads::settings_view(app)).unwrap_or_default()
}

fn execute<R: Runtime>(
    app: &AppHandle<R>,
    command: Command,
) -> Result<serde_json::Value, DownloadError> {
    let done = || Ok(serde_json::json!({ "ok": true }));
    match command {
        Command::Pause(id) => {
            downloads::pause(app, id);
            done()
        }
        Command::Resume(id) => {
            downloads::resume(app, id);
            done()
        }
        Command::Cancel(id) => {
            downloads::cancel(app, id);
            done()
        }
        Command::Open(id) => downloads::open_file(app, id).and_then(|()| done()),
        Command::Reveal(id) => downloads::reveal_file(app, id).and_then(|()| done()),
        Command::Remove(id) => downloads::remove(app, id).and_then(|()| done()),
        Command::ClearFinished => {
            downloads::clear_finished(app);
            done()
        }
        Command::SetSettings { dir, ask } => {
            downloads::apply_settings(app, dir.as_deref(), ask)?;
            Ok(settings_json(app))
        }
        Command::ChooseFolder => {
            // Diálogo nativo (bloqueia esta thread, que não é a da UI: o protocolo é assíncrono).
            let picked = rfd::FileDialog::new()
                .set_title("Pasta de downloads")
                .pick_folder();
            if let Some(dir) = picked {
                let ask = downloads::settings_view(app).ask;
                downloads::apply_settings(app, Some(&dir.to_string_lossy()), ask)?;
            }
            Ok(settings_json(app))
        }
    }
}

/// Atende `/downloads/api/*`; `None` se o caminho não é da API.
pub fn handle<R: Runtime>(
    app: &AppHandle<R>,
    token: &str,
    request: &Request<Vec<u8>>,
) -> Option<Response<Vec<u8>>> {
    Some(match route(token, request)? {
        Route::Reply(response) => response,
        Route::List => json(
            200,
            &serde_json::json!({
                "items": app.state::<Downloads>().snapshot(),
                "settings": settings_json(app),
            }),
        ),
        Route::Do(command) => match execute(app, command) {
            Ok(body) => json(200, &body),
            Err(DownloadError::NotFound | DownloadError::FileMissing) => {
                error(404, "arquivo não encontrado")
            }
            Err(e @ DownloadError::StillRunning) => error(409, &e.to_string()),
            Err(DownloadError::Other(message)) => error(400, &message),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "segredo";

    fn get(path: &str) -> Request<Vec<u8>> {
        Request::builder()
            .method("GET")
            .uri(format!("http://kite.localhost{path}"))
            .body(Vec::new())
            .unwrap()
    }

    fn post(action: &str, body: &str, token: Option<&str>) -> Request<Vec<u8>> {
        let mut builder = Request::builder()
            .method("POST")
            .uri(format!("http://kite.localhost{API_PREFIX}{action}"));
        if let Some(t) = token {
            builder = builder.header("x-kite-token", t);
        }
        builder.body(body.as_bytes().to_vec()).unwrap()
    }

    fn status(route: Option<Route>) -> u16 {
        match route {
            Some(Route::Reply(r)) => r.status().as_u16(),
            Some(Route::List) => 200,
            Some(Route::Do(_)) => 201,
            None => 0,
        }
    }

    fn command(route: Option<Route>) -> Option<Command> {
        match route {
            Some(Route::Do(c)) => Some(c),
            _ => None,
        }
    }

    #[test]
    fn listing_needs_no_token() {
        assert_eq!(status(route(TOKEN, &get("/downloads/api/list"))), 200);
    }

    #[test]
    fn every_action_is_refused_without_the_token() {
        for action in [
            "pause",
            "resume",
            "cancel",
            "open",
            "reveal",
            "remove",
            "clear_finished",
            "choose_folder",
            "set_settings",
        ] {
            let body = if action == "set_settings" {
                r#"{"dir":null,"ask":true}"#
            } else {
                r#"{"id":1}"#
            };
            assert_eq!(
                status(route(TOKEN, &post(action, body, None))),
                403,
                "{action}"
            );
            assert_eq!(
                status(route(TOKEN, &post(action, body, Some("outro")))),
                403,
                "{action} com token errado"
            );
        }
    }

    #[test]
    fn authorized_actions_map_to_commands() {
        let ok = |action: &str, body: &str| command(route(TOKEN, &post(action, body, Some(TOKEN))));
        assert_eq!(ok("pause", r#"{"id":7}"#), Some(Command::Pause(7)));
        assert_eq!(ok("resume", r#"{"id":7}"#), Some(Command::Resume(7)));
        assert_eq!(ok("cancel", r#"{"id":7}"#), Some(Command::Cancel(7)));
        assert_eq!(ok("open", r#"{"id":7}"#), Some(Command::Open(7)));
        assert_eq!(ok("reveal", r#"{"id":7}"#), Some(Command::Reveal(7)));
        assert_eq!(ok("remove", r#"{"id":7}"#), Some(Command::Remove(7)));
        assert_eq!(ok("clear_finished", "{}"), Some(Command::ClearFinished));
        assert_eq!(ok("choose_folder", ""), Some(Command::ChooseFolder));
        assert_eq!(
            ok("set_settings", r#"{"dir":"E:\\Baixados","ask":true}"#),
            Some(Command::SetSettings {
                dir: Some("E:\\Baixados".into()),
                ask: true
            })
        );
        assert_eq!(
            ok("set_settings", r#"{"dir":null,"ask":false}"#),
            Some(Command::SetSettings {
                dir: None,
                ask: false
            })
        );
    }

    #[test]
    fn bad_bodies_are_400_and_unknown_routes_404() {
        for (action, body) in [
            ("pause", "lixo"),
            ("remove", "{}"),
            ("set_settings", r#"{"dir":1}"#),
            ("cancel", ""),
        ] {
            assert_eq!(
                status(route(TOKEN, &post(action, body, Some(TOKEN)))),
                400,
                "{action} {body:?}"
            );
        }
        assert_eq!(
            status(route(TOKEN, &post("explode", "{}", Some(TOKEN)))),
            404
        );
        assert_eq!(
            status(route(TOKEN, &get("/downloads/api/pause?id=1"))),
            404,
            "ação por GET não existe"
        );
        assert!(route(TOKEN, &get("/history/api/list")).is_none());
    }
}
