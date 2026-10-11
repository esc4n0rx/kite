//! Navegação da webview de conteúdo: comandos (ir, voltar, recarregar...) e eventos para a UI.
//!
//! A webview `content` carrega páginas remotas e **não tem acesso à IPC do Tauri** (a capability
//! só vale para `shell`). Tudo que a UI precisa saber da página chega por [`NAV_EVENT`].

mod error_page;
#[cfg(windows)]
mod webview2;

use std::sync::Mutex;

use serde::Serialize;
use tauri::webview::{NewWindowResponse, PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Emitter, Manager, Runtime, State, Url, WebviewUrl, Window};

use crate::omnibox;
use crate::window::layout::Rect;

/// Label da webview com a UI do Kite.
pub const SHELL_LABEL: &str = "shell";
/// Label da webview que mostra as páginas.
pub const CONTENT_LABEL: &str = "content";
/// Evento enviado à UI sempre que algo da navegação muda.
pub const NAV_EVENT: &str = "nav-changed";
/// Página inicial provisória (a T03 traz a página de nova aba).
const HOME_URL: &str = "https://duckduckgo.com/";

/// Estado de navegação visível para a UI.
#[derive(Debug, Clone, Default, Serialize)]
pub struct NavSnapshot {
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// Título do erro quando a página falhou (o Kite mostra a própria página de erro).
    pub error: Option<String>,
}

/// Último estado conhecido; guardado para a UI consultar ao abrir.
#[derive(Default)]
pub struct NavState(pub Mutex<NavSnapshot>);

#[derive(Debug, thiserror::Error)]
pub enum NavError {
    #[error("não há webview de conteúdo")]
    NoContent,
    #[error("endereço inválido")]
    BadAddress,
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
    matches!(url.scheme(), "http" | "https" | "about" | "blob" | "data")
}

/// Aplica a mudança, avisa a UI e devolve o estado resultante.
fn update<R: Runtime>(app: &AppHandle<R>, change: impl FnOnce(&mut NavSnapshot)) -> NavSnapshot {
    let state = app.state::<NavState>();
    let snapshot = {
        let mut guard = state.0.lock().unwrap_or_else(|e| e.into_inner());
        change(&mut guard);
        guard.clone()
    };
    let _ = app.emit_to(SHELL_LABEL, NAV_EVENT, snapshot.clone());
    snapshot
}

/// Página inicial. Em builds de debug, `KITE_START_URL` troca o destino (útil para testes).
fn start_url() -> Url {
    #[cfg(debug_assertions)]
    if let Some(url) = std::env::var("KITE_START_URL")
        .ok()
        .and_then(|value| value.parse::<Url>().ok())
    {
        return url;
    }
    HOME_URL.parse().expect("HOME_URL é uma URL válida")
}

/// Páginas internas do Kite (a de erro chega como `about:blank` ou `data:`): não mudam a URL
/// mostrada na barra nem apagam o estado de erro.
fn is_internal(url: &str) -> bool {
    url == "about:blank" || url.starts_with("data:")
}

/// Cria a webview de conteúdo dentro de `window`, no retângulo `rect`.
pub fn attach_content<R: Runtime>(window: &Window<R>, rect: Rect) -> tauri::Result<()> {
    let app = window.app_handle().clone();
    app.manage(NavState::default());

    let home = start_url();
    let (nav_app, load_app, title_app, window_app) =
        (app.clone(), app.clone(), app.clone(), app.clone());

    let builder = WebviewBuilder::new(CONTENT_LABEL, WebviewUrl::External(home))
        .on_navigation(move |url| {
            if !is_allowed(url) {
                return false;
            }
            if !is_internal(url.as_str()) {
                update(&nav_app, |s| {
                    s.url = url.to_string();
                    s.error = None;
                });
            }
            true
        })
        .on_page_load(move |_, payload| {
            let loading = matches!(payload.event(), PageLoadEvent::Started);
            let url = payload.url().to_string();
            update(&load_app, |s| {
                s.loading = loading;
                // Páginas internas do Kite (erro) chegam como `about:blank`: com erro conhecido a
                // barra mantém o endereço que falhou; sem ele, fica vazia.
                if !is_internal(&url) {
                    s.url = url;
                } else if s.error.is_none() {
                    s.url.clear();
                }
            });
        })
        .on_document_title_changed(move |_, title| {
            update(&title_app, |s| s.title = title);
        })
        // `target=_blank` / `window.open`: por enquanto abre na mesma webview (abas na T03).
        .on_new_window(move |url, _| {
            if is_allowed(&url)
                && let Some(content) = window_app.get_webview(CONTENT_LABEL)
            {
                let _ = content.navigate(url);
            }
            NewWindowResponse::Deny
        });

    let webview = window.add_child(
        builder,
        tauri::LogicalPosition::new(rect.x, rect.y),
        tauri::LogicalSize::new(rect.width, rect.height),
    )?;
    #[cfg(windows)]
    webview2::attach(&webview, app);
    #[cfg(not(windows))]
    let _ = webview;
    Ok(())
}

fn content<R: Runtime>(app: &AppHandle<R>) -> Result<tauri::Webview<R>, NavError> {
    app.get_webview(CONTENT_LABEL).ok_or(NavError::NoContent)
}

/// Navega para o que foi digitado no omnibox (endereço ou busca).
#[tauri::command]
pub fn navigate<R: Runtime>(app: AppHandle<R>, input: String) -> Result<(), NavError> {
    let url = omnibox::resolve(&input).ok_or(NavError::BadAddress)?;
    content(&app)?.navigate(url)?;
    Ok(())
}

#[tauri::command]
pub fn go_back<R: Runtime>(app: AppHandle<R>) -> Result<(), NavError> {
    content(&app)?.eval("history.back()")?;
    Ok(())
}

#[tauri::command]
pub fn go_forward<R: Runtime>(app: AppHandle<R>) -> Result<(), NavError> {
    content(&app)?.eval("history.forward()")?;
    Ok(())
}

#[tauri::command]
pub fn reload<R: Runtime>(app: AppHandle<R>) -> Result<(), NavError> {
    let webview = content(&app)?;
    // Na página de erro (`about:blank`) recarregar é tentar o endereço que falhou de novo.
    let failed = {
        let state = app.state::<NavState>();
        let guard = state.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.error.is_some().then(|| guard.url.clone())
    };
    match failed.and_then(|url| url.parse::<Url>().ok()) {
        Some(url) => webview.navigate(url)?,
        None => webview.reload()?,
    }
    Ok(())
}

#[tauri::command]
pub fn stop<R: Runtime>(app: AppHandle<R>) -> Result<(), NavError> {
    content(&app)?.eval("window.stop()")?;
    Ok(())
}

/// Último estado de navegação (a UI chama ao montar, antes de ouvir os eventos).
#[tauri::command]
pub fn nav_state(state: State<'_, NavState>) -> NavSnapshot {
    state.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_and_safe_internal_schemes_are_allowed() {
        for ok in ["https://a.com", "http://a.com", "about:blank"] {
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
}
