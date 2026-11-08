//! Navegação das webviews de aba: construção (eventos de página) e comandos (ir, voltar,
//! recarregar...) sobre a aba ativa.
//!
//! As webviews `tab-{id}` carregam páginas remotas e **não têm acesso à IPC do Tauri** (a
//! capability só vale para `shell`). Tudo que a UI precisa saber da página chega por
//! [`crate::tabs::TABS_EVENT`].

mod error_page;
#[cfg(windows)]
pub(crate) mod webview2;

use serde::Serialize;
use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Manager, Runtime, Url, WebviewUrl, Window};

use crate::omnibox;
use crate::privacy::Privacy;
use crate::storage::Writer;
use crate::tabs::{self, INTERNAL_SCHEME, model::TabId};
use crate::window::layout::Rect;

/// Label da webview com a UI do Kite.
pub const SHELL_LABEL: &str = "shell";

#[derive(Debug, thiserror::Error)]
pub enum NavError {
    #[error("não há webview de conteúdo")]
    NoContent,
    #[error("endereço inválido")]
    BadAddress,
    #[error("armazenamento: {0}")]
    Storage(String),
    #[error(transparent)]
    Tauri(#[from] tauri::Error),
}

impl Serialize for NavError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

/// Só `http`, `https` e algumas internas passam; o resto (ex.: `tauri:`, `ipc:`) é bloqueado.
fn is_allowed(url: &Url) -> bool {
    matches!(
        url.scheme(),
        "http" | "https" | "about" | "blob" | "data" | INTERNAL_SCHEME
    )
}

/// Página inicial da primeira aba. Em builds de debug, `KITE_START_URL` troca o destino (útil
/// para testes). Vazio = página de nova aba.
pub fn start_url() -> String {
    #[cfg(any(debug_assertions, feature = "bench"))]
    if let Some(url) = std::env::var("KITE_START_URL")
        .ok()
        .and_then(|value| value.parse::<Url>().ok())
    {
        return url.to_string();
    }
    String::new()
}

/// Páginas internas do Kite (erro chega como `about:blank`/`data:`; nova aba pelo esquema
/// `kite`, que no Windows vira `http://kite.localhost`): não mudam a URL mostrada na barra nem
/// apagam o estado de erro.
fn is_internal(url: &str) -> bool {
    url == "about:blank"
        || url.starts_with("data:")
        || url.starts_with(&format!("{INTERNAL_SCHEME}:"))
        || url.starts_with("http://kite.localhost")
}

/// Cria a webview da aba `id` dentro de `window`, no retângulo `rect`.
pub fn build_tab_webview<R: Runtime>(
    window: &Window<R>,
    id: TabId,
    url: WebviewUrl,
    rect: Rect,
    private: bool,
) -> tauri::Result<()> {
    let app = window.app_handle().clone();
    let (nav_app, load_app, title_app, window_app) =
        (app.clone(), app.clone(), app.clone(), app.clone());

    let builder = crate::with_webview_args(WebviewBuilder::new(tabs::label(id), url))
        .incognito(private)
        .on_navigation(move |url| {
            if !is_allowed(url) {
                return false;
            }
            let url = url.to_string();
            if !is_internal(&url) {
                // HTTP → HTTPS: cancela esta navegação e abre a versão segura (com volta para
                // HTTP se o site não falar HTTPS; ver `show_error`).
                if let Some(https) = nav_app.state::<Privacy>().upgrade_target(id, &url)
                    && let Ok(https) = https.parse::<Url>()
                {
                    let app = nav_app.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Some(webview) = app.get_webview(&tabs::label(id)) {
                            let _ = webview.navigate(https);
                        }
                    });
                    return false;
                }
                tabs::update_tab(&nav_app, id, |t| {
                    t.navigate_to(url);
                    t.error = None;
                    t.blocked = 0;
                });
            } else if let Some(shown) = tabs::internal_display_url(&url) {
                tabs::update_tab(&nav_app, id, |t| {
                    t.navigate_to(shown);
                    t.error = None;
                });
            }
            true
        })
        .on_page_load(move |_, payload| {
            let loading = matches!(payload.event(), PageLoadEvent::Started);
            let url = payload.url().to_string();
            if !loading && !is_internal(&url) && !private {
                let title = tabs::read_tab(&load_app, id, |t| t.title.clone()).unwrap_or_default();
                load_app.state::<Writer>().visit(&url, &title);
            }
            tabs::update_tab(&load_app, id, |t| {
                t.loading = loading;
                // Páginas internas do Kite (erro) chegam como `about:blank`: com erro conhecido a
                // barra mantém o endereço que falhou; sem ele, fica vazia.
                if !is_internal(&url) {
                    t.url = url;
                } else if let Some(shown) = tabs::internal_display_url(&url) {
                    t.url = shown;
                } else if t.error.is_none() {
                    t.url.clear();
                }
            });
        })
        .on_document_title_changed(move |_, title| {
            // Aba privada não grava nada; e o título da página de erro do Kite (que aparece com o
            // endereço do site que falhou) não pode virar o título desse site no histórico.
            let recordable = tabs::read_tab(&title_app, id, |t| {
                (!private && t.error.is_none()).then(|| t.url.clone())
            })
            .flatten();
            if let Some(url) = recordable {
                title_app.state::<Writer>().title(&url, &title);
            }
            tabs::update_tab(&title_app, id, |t| t.title = title);
        })
        // `target=_blank` / `window.open` abre uma nova aba. Criar webview na thread principal
        // trava no Windows, então vai para a thread do runtime assíncrono.
        .on_new_window(move |url, _| {
            if is_allowed(&url) {
                let app = window_app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = tabs::open_tab(&app, url.to_string()) {
                        eprintln!("não consegui abrir a nova aba: {error}");
                    }
                });
            }
            NewWindowResponse::Deny
        });

    let webview = window.add_child(
        builder,
        tauri::LogicalPosition::new(rect.x, rect.y),
        tauri::LogicalSize::new(rect.width, rect.height),
    )?;
    #[cfg(windows)]
    webview2::attach(&webview, app, id);
    #[cfg(not(windows))]
    let _ = webview;
    Ok(())
}

/// Navega a aba ativa para o que foi digitado no omnibox (endereço ou busca).
#[tauri::command]
pub fn navigate<R: Runtime>(app: AppHandle<R>, input: String) -> Result<(), NavError> {
    let engine = app.state::<omnibox::SearchEngineState>().get();
    let url = omnibox::resolve_with(&input, engine)
        .ok_or(NavError::BadAddress)?
        .url;
    tabs::active_webview(&app)?.1.navigate(url)?;
    Ok(())
}

#[tauri::command]
pub fn go_back<R: Runtime>(app: AppHandle<R>) -> Result<(), NavError> {
    tabs::active_webview(&app)?.1.eval("history.back()")?;
    Ok(())
}

#[tauri::command]
pub fn go_forward<R: Runtime>(app: AppHandle<R>) -> Result<(), NavError> {
    tabs::active_webview(&app)?.1.eval("history.forward()")?;
    Ok(())
}

#[tauri::command]
pub fn reload<R: Runtime>(app: AppHandle<R>) -> Result<(), NavError> {
    let (id, webview) = tabs::active_webview(&app)?;
    // Na página de erro (`about:blank`) recarregar é tentar o endereço que falhou de novo.
    let failed = tabs::read_tab(&app, id, |t| t.error.is_some().then(|| t.url.clone())).flatten();
    match failed.and_then(|url| url.parse::<Url>().ok()) {
        Some(url) => webview.navigate(url)?,
        None => webview.reload()?,
    }
    Ok(())
}

#[tauri::command]
pub fn stop<R: Runtime>(app: AppHandle<R>) -> Result<(), NavError> {
    tabs::active_webview(&app)?.1.eval("window.stop()")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_and_safe_internal_schemes_are_allowed() {
        for ok in [
            "https://a.com",
            "http://a.com",
            "about:blank",
            "kite://localhost/newtab",
        ] {
            assert!(is_allowed(&ok.parse().unwrap()), "{ok}");
        }
        for bad in [
            "tauri://localhost",
            "ipc://localhost/x",
            "file:///c:/x",
            "ftp://a.com",
        ] {
            assert!(!is_allowed(&bad.parse().unwrap()), "{bad}");
        }
    }

    #[test]
    fn new_tab_page_is_internal_on_every_platform() {
        for internal in [
            "kite://localhost/newtab",
            "http://kite.localhost/newtab",
            "about:blank",
            "data:text/html,x",
        ] {
            assert!(is_internal(internal), "{internal}");
        }
        assert!(!is_internal("https://example.com/"));
    }
}
