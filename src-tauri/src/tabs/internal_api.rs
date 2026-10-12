//! Base das APIs das páginas internas (`kite://history`, `kite://bookmarks`).
//!
//! A webview de conteúdo não tem IPC, então essas páginas falam com o Rust por `fetch` na própria
//! origem, pelo protocolo interno. Leitura (`GET`) é aberta: um site qualquer não consegue ler a
//! resposta (origem diferente, sem CORS). **Escrita** (`POST`) exige:
//! - o cabeçalho `x-kite-token` com o token sorteado a cada execução (só as páginas internas o
//!   recebem, embutido no HTML, que um site não consegue ler);
//! - `Origin`, se presente, igual a uma origem interna.
//!
//! Um `<form>` malicioso não consegue pôr o cabeçalho, então não consegue alterar nada.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

use tauri::Url;
use tauri::http::{Request, Response, header::CONTENT_TYPE};

const TOKEN_HEADER: &str = "x-kite-token";
/// Origens que uma página interna pode ter (Windows usa `http://kite.localhost`).
const ORIGINS: [&str; 2] = ["http://kite.localhost", "kite://localhost"];

/// Token de escrita, sorteado a cada execução e gerenciado pelo Tauri.
pub struct InternalToken(String);

impl InternalToken {
    pub fn generate() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        // `RandomState` é semeado pelo sistema a cada instância: 4 x 64 bits imprevisíveis.
        let token = (0..4)
            .map(|i| {
                let mut hasher = RandomState::new().build_hasher();
                hasher.write_u64(nanos ^ i);
                format!("{:016x}", hasher.finish())
            })
            .collect();
        Self(token)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

pub fn json(status: u16, body: &serde_json::Value) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "application/json; charset=utf-8")
        .header("Cache-Control", "no-store")
        .body(body.to_string().into_bytes())
        .expect("resposta válida")
}

pub fn error(status: u16, message: &str) -> Response<Vec<u8>> {
    json(status, &serde_json::json!({ "error": message }))
}

/// Cabeçalho com o token certo e, se houver `Origin`, vinda de uma origem interna.
pub fn authorized(request: &Request<Vec<u8>>, token: &str) -> bool {
    let headers = request.headers();
    let token_ok = headers
        .get(TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| !token.is_empty() && v == token);
    let origin_ok = headers
        .get("origin")
        .and_then(|v| v.to_str().ok())
        .is_none_or(|origin| ORIGINS.contains(&origin));
    token_ok && origin_ok
}

/// Parâmetros da query string, já decodificados.
pub fn params(request: &Request<Vec<u8>>) -> Vec<(String, String)> {
    Url::parse(&format!(
        "http://x/?{}",
        request.uri().query().unwrap_or("")
    ))
    .map(|u| u.query_pairs().into_owned().collect())
    .unwrap_or_default()
}

/// Valor não vazio de um parâmetro.
pub fn param<'a>(params: &'a [(String, String)], key: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(token: Option<&str>, origin: Option<&str>) -> Request<Vec<u8>> {
        let mut builder = Request::builder()
            .method("POST")
            .uri("http://kite.localhost/x");
        if let Some(t) = token {
            builder = builder.header(TOKEN_HEADER, t);
        }
        if let Some(o) = origin {
            builder = builder.header("origin", o);
        }
        builder.body(Vec::new()).unwrap()
    }

    #[test]
    fn authorization_needs_the_token_and_a_clean_origin() {
        assert!(authorized(&request(Some("t"), None), "t"));
        assert!(authorized(
            &request(Some("t"), Some("http://kite.localhost")),
            "t"
        ));
        assert!(!authorized(&request(None, None), "t"));
        assert!(!authorized(&request(Some("outro"), None), "t"));
        assert!(!authorized(
            &request(Some("t"), Some("https://evil.example")),
            "t"
        ));
        assert!(
            !authorized(&request(Some(""), None), ""),
            "token vazio nunca autoriza"
        );
    }

    #[test]
    fn tokens_are_long_and_differ_between_runs() {
        let (a, b) = (InternalToken::generate(), InternalToken::generate());
        assert_eq!(a.as_str().len(), 64);
        assert_ne!(a.as_str(), b.as_str());
    }

    #[test]
    fn query_params_are_decoded_and_empty_ones_ignored() {
        let request = Request::builder()
            .uri("http://kite.localhost/x?q=gatos+fofos&host=&n=1")
            .body(Vec::new())
            .unwrap();
        let p = params(&request);
        assert_eq!(param(&p, "q"), Some("gatos fofos"));
        assert_eq!(param(&p, "host"), None);
        assert_eq!(param(&p, "n"), Some("1"));
        assert_eq!(param(&p, "x"), None);
    }
}
