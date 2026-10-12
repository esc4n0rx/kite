//! Página de nova aba, servida pelo protocolo interno `kite://`. HTML estático e um relógio de
//! poucas linhas de JS: custo de RAM desprezível. A webview de conteúdo não tem IPC, então a
//! página não pode (nem precisa) falar com o Rust.

use tauri::Url;
use tauri::http::{Request, Response, header::CONTENT_TYPE};

use super::INTERNAL_SCHEME;

/// Endereço da página (o Tauri o traduz para `http://kite.localhost/newtab` no Windows).
pub fn url() -> Url {
    format!("{INTERNAL_SCHEME}://localhost/newtab")
        .parse()
        .expect("URL fixa válida")
}

/// Responde às requisições do esquema `kite`.
pub fn protocol(request: Request<Vec<u8>>) -> Response<Vec<u8>> {
    match request.uri().path() {
        "/newtab" | "/" => html_response(200, &super::internal_style::apply(PAGE)),
        _ => html_response(404, "Não encontrado"),
    }
}

/// CSP das páginas internas estáticas: sem rede, sem frames, só estilo e script inline.
pub(super) const STATIC_CSP: &str =
    "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; font-src 'self'";
/// CSP da página de histórico: igual, mais `fetch` à própria origem (a API do histórico).
pub const API_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; font-src 'self'; connect-src 'self'";

/// Resposta HTML de uma página interna estática.
pub fn html_response(status: u16, body: &str) -> Response<Vec<u8>> {
    html_response_csp(status, body, STATIC_CSP)
}

pub fn html_response_csp(status: u16, body: &str, csp: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "text/html; charset=utf-8")
        .header("Content-Security-Policy", csp)
        .header("Cache-Control", "no-store")
        .body(body.as_bytes().to_vec())
        .expect("resposta válida")
}

pub(super) const PAGE: &str = r#"<!doctype html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<title>Nova aba</title>
<style>
  /*__KITE_BASE_CSS__*/
  html, body { height: 100%; margin: 0; }
  body { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 6px;
    user-select: none; }
  #time { font-size: 72px; font-weight: 500; letter-spacing: -0.02em; font-variant-numeric: tabular-nums; }
  #date { font-size: 15px; color: var(--fg2); }
  #date::first-letter { text-transform: uppercase; }
  .keys { margin-top: 36px; display: flex; gap: 20px; color: var(--fg2); font-size: 12px; }
  kbd { font: inherit; padding: 1px 6px; border: 1px solid var(--line); border-radius: 5px; margin-right: 6px; color: var(--fg); }
</style>
</head>
<body>
  <div id="time"></div>
  <div id="date"></div>
  <div class="keys">
    <span><kbd>Ctrl L</kbd>endereço</span>
    <span><kbd>Ctrl T</kbd>nova aba</span>
    <span><kbd>Ctrl Shift T</kbd>reabrir</span>
  </div>
<script>
  const time = document.getElementById("time"), date = document.getElementById("date");
  function tick() {
    const now = new Date();
    time.textContent = now.toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
    date.textContent = now.toLocaleDateString("pt-BR", { weekday: "long", day: "numeric", month: "long" });
  }
  tick();
  setInterval(tick, 10000);
</script>
</body>
</html>
"#;
