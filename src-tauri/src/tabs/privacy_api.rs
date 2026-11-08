//! API da página de privacidade (`kite://privacy`). Autenticação e formato das respostas em
//! [`super::internal_api`]: leitura (`GET state`) é aberta, qualquer ação (`POST`) exige o token.

use serde::Deserialize;
use tauri::http::{Request, Response};
use tauri::{AppHandle, Manager, Runtime};

use super::internal_api::{authorized, error, json};
use crate::privacy::{self, Privacy, PrivacySettings, lists};
use crate::storage::{Db, permissions};

pub const API_PREFIX: &str = "/privacy/api/";

#[derive(Debug, PartialEq)]
pub enum Command {
    SetSettings(SettingsBody),
    ForgetPermission { host: String, kind: Option<String> },
    ClearPermissions,
    UpdateLists,
}

#[derive(Debug, PartialEq, Deserialize)]
pub struct SettingsBody {
    pub adblock: bool,
    pub https_upgrade: bool,
    pub gpc: bool,
    pub clear_on_exit: bool,
}

#[derive(Deserialize)]
struct ForgetBody {
    host: String,
    kind: Option<String>,
}

pub enum Route {
    State,
    Do(Command),
    Reply(Response<Vec<u8>>),
}

/// Decide o que fazer com a requisição; `None` se o caminho não é desta API.
pub fn route(token: &str, request: &Request<Vec<u8>>) -> Option<Route> {
    let action = request.uri().path().strip_prefix(API_PREFIX)?;
    let method = request.method().as_str();
    if method == "GET" && action == "state" {
        return Some(Route::State);
    }
    if method != "POST" {
        return Some(Route::Reply(error(404, "não encontrado")));
    }
    if !authorized(request, token) {
        return Some(Route::Reply(error(403, "não autorizado")));
    }
    let command = match action {
        "set_settings" => serde_json::from_slice(request.body())
            .ok()
            .map(Command::SetSettings),
        "forget_permission" => serde_json::from_slice::<ForgetBody>(request.body())
            .ok()
            .map(|b| Command::ForgetPermission {
                host: b.host,
                kind: b.kind,
            }),
        "clear_permissions" => Some(Command::ClearPermissions),
        "update_lists" => Some(Command::UpdateLists),
        _ => return Some(Route::Reply(error(404, "não encontrado"))),
    };
    Some(match command {
        Some(command) => Route::Do(command),
        None => Route::Reply(error(400, "corpo inválido")),
    })
}

fn state<R: Runtime>(app: &AppHandle<R>) -> serde_json::Value {
    let privacy = app.state::<Privacy>();
    let cache = crate::storage::data_dir(app).map(|dir| lists::cache_dir(&dir));
    let list = app
        .state::<Db>()
        .with(permissions::list)
        .unwrap_or_default();
    let labels: serde_json::Map<String, serde_json::Value> = [
        "microphone",
        "camera",
        "geolocation",
        "notifications",
        "clipboard",
    ]
    .iter()
    .map(|k| ((*k).to_owned(), privacy::permission_label(k).into()))
    .collect();
    serde_json::json!({
        "settings": privacy.settings(),
        "engine_ready": privacy.engine_ready(),
        "lists_updated_at": cache.as_deref().and_then(lists::updated_at_ms),
        "permissions": list,
        "permission_labels": labels,
    })
}

fn execute<R: Runtime>(app: &AppHandle<R>, command: Command) -> Result<(), String> {
    let privacy = app.state::<Privacy>();
    let db = app.state::<Db>();
    match command {
        Command::SetSettings(s) => privacy.apply_settings(
            &db,
            PrivacySettings {
                adblock: s.adblock,
                https_upgrade: s.https_upgrade,
                gpc: s.gpc,
                clear_on_exit: s.clear_on_exit,
            },
        ),
        Command::ForgetPermission { host, kind } => db
            .with(|c| permissions::forget(c, &host, kind.as_deref()))
            .map_err(|e| e.to_string()),
        Command::ClearPermissions => db.with(permissions::clear).map_err(|e| e.to_string()),
        Command::UpdateLists => {
            let dir = crate::storage::data_dir(app).ok_or("sem diretório de dados")?;
            privacy.update_lists(&lists::cache_dir(&dir))
        }
    }
}

/// Atende `/privacy/api/*`; `None` se o caminho não é da API.
pub fn handle<R: Runtime>(
    app: &AppHandle<R>,
    token: &str,
    request: &Request<Vec<u8>>,
) -> Option<Response<Vec<u8>>> {
    Some(match route(token, request)? {
        Route::Reply(response) => response,
        Route::State => json(200, &state(app)),
        Route::Do(command) => match execute(app, command) {
            Ok(()) => json(200, &state(app)),
            Err(message) => error(400, &message),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "segredo";

    fn request(method: &str, action: &str, body: &str, token: Option<&str>) -> Request<Vec<u8>> {
        let mut builder = Request::builder()
            .method(method)
            .uri(format!("http://kite.localhost{API_PREFIX}{action}"));
        if let Some(t) = token {
            builder = builder.header("x-kite-token", t);
        }
        builder.body(body.as_bytes().to_vec()).unwrap()
    }

    fn status(route: Option<Route>) -> u16 {
        match route {
            Some(Route::Reply(r)) => r.status().as_u16(),
            Some(Route::State) => 200,
            Some(Route::Do(_)) => 201,
            None => 0,
        }
    }

    #[test]
    fn reading_needs_no_token_but_every_action_does() {
        assert_eq!(
            status(route(TOKEN, &request("GET", "state", "", None))),
            200
        );
        for action in [
            "set_settings",
            "forget_permission",
            "clear_permissions",
            "update_lists",
        ] {
            assert_eq!(
                status(route(TOKEN, &request("POST", action, "{}", None))),
                403,
                "{action}"
            );
            assert_eq!(
                status(route(TOKEN, &request("POST", action, "{}", Some("errado")))),
                403,
                "{action}"
            );
        }
    }

    #[test]
    fn valid_actions_become_commands_and_bad_bodies_are_rejected() {
        let ok = request(
            "POST",
            "set_settings",
            r#"{"adblock":false,"https_upgrade":true,"gpc":true,"clear_on_exit":true}"#,
            Some(TOKEN),
        );
        assert!(matches!(
            route(TOKEN, &ok),
            Some(Route::Do(Command::SetSettings(SettingsBody {
                adblock: false,
                clear_on_exit: true,
                ..
            })))
        ));
        let forget = request(
            "POST",
            "forget_permission",
            r#"{"host":"a.com","kind":"camera"}"#,
            Some(TOKEN),
        );
        assert!(matches!(
            route(TOKEN, &forget),
            Some(Route::Do(Command::ForgetPermission { .. }))
        ));
        let bad = request("POST", "set_settings", "nada", Some(TOKEN));
        assert_eq!(status(route(TOKEN, &bad)), 400);
        let unknown = request("POST", "apagar_tudo", "{}", Some(TOKEN));
        assert_eq!(status(route(TOKEN, &unknown)), 404);
        assert!(route(TOKEN, &request("GET", "state", "", None)).is_some());
    }
}
