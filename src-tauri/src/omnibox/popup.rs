//! Dropdown de sugestões do omnibox, numa webview de overlay (`overlay`).
//!
//! As páginas (`tab-*`) ficam por cima da webview `shell`, então um dropdown desenhado pela UI
//! ficaria escondido atrás delas. O overlay é uma webview filha criada **depois** do shell e
//! trazida para a frente a cada exibição; só mostra a lista e recebe cliques. O foco e o teclado
//! ficam no campo do shell, que manda o estado (consulta, item selecionado) por comando.
//!
//! No Windows cada webview filha é uma janela (HWND) opaca: não há transparência sobre as
//! páginas, então o dropdown é opaco e os cantos arredondados vêm de `SetWindowRgn`.
//! A mesma peça serve de base aos menus e popovers da T09.

use serde::{Deserialize, Serialize};
use tauri::webview::WebviewBuilder;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Runtime, State, Webview, WebviewUrl,
    Window,
};

use super::SearchEngineState;
use super::suggest::{self, Kind, Sources, Suggestion};
use crate::nav::{NavError, SHELL_LABEL};
use crate::storage::{Db, bookmarks, history};
use crate::tabs;

/// Quantos itens buscar no banco (sobra para o que a deduplicação descartar).
const HISTORY_FETCH: usize = 8;
const BOOKMARKS_FETCH: usize = 8;

pub const OVERLAY_LABEL: &str = "overlay";
/// Evento para o overlay redesenhar a lista.
pub const POPUP_EVENT: &str = "popup-state";
/// Evento para o shell: o dropdown fechou (o campo deve sair do modo de edição).
pub const CLOSED_EVENT: &str = "omnibox-closed";

/// Altura de cada item e margem interna da lista (px lógicos; espelham `Overlay` na UI).
const ITEM_HEIGHT: f64 = 40.0;
const PADDING: f64 = 6.0;
/// Raio dos cantos (px lógicos).
const RADIUS: f64 = 12.0;

/// Onde o campo do omnibox está na janela (px lógicos, coordenadas do shell = da janela).
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Anchor {
    pub x: f64,
    pub y: f64,
    pub width: f64,
}

#[derive(Serialize, Clone)]
struct PopupState {
    /// O texto do campo: o overlay o devolve em `omnibox_accept` ao receber um clique.
    query: String,
    items: Vec<Suggestion>,
    selected: usize,
}

/// Cria o overlay (escondido). Deve rodar no `setup` (ver `tabs`: `add_child` trava fora dele).
pub fn attach<R: Runtime>(window: &Window<R>) -> tauri::Result<()> {
    let overlay = window.add_child(
        crate::with_webview_args(WebviewBuilder::new(
            OVERLAY_LABEL,
            WebviewUrl::App("overlay".into()),
        )),
        LogicalPosition::new(0.0, 0.0),
        LogicalSize::new(1.0, 1.0),
    )?;
    overlay.hide()
}

fn overlay<R: Runtime>(app: &AppHandle<R>) -> Option<Webview<R>> {
    app.get_webview(OVERLAY_LABEL)
}

fn hide<R: Runtime>(app: &AppHandle<R>) {
    if let Some(overlay) = overlay(app) {
        let _ = overlay.hide();
    }
}

fn suggestions<R: Runtime>(app: &AppHandle<R>, query: &str) -> Vec<Suggestion> {
    let engine = app.state::<SearchEngineState>().get();
    let query = query.trim();
    let (history, bookmarks) = app
        .state::<Db>()
        .with(|c| {
            Ok((
                history::search(c, query, HISTORY_FETCH)?,
                bookmarks::search(c, query, BOOKMARKS_FETCH)?,
            ))
        })
        .unwrap_or_else(|error| {
            eprintln!("sugestões sem histórico/favoritos: {error}");
            Default::default()
        });
    let tabs = tabs::list(app);
    suggest::build(
        query,
        engine,
        &Sources {
            tabs: &tabs,
            history: &history,
            bookmarks: &bookmarks,
        },
    )
}

/// Domínio mais visitado que completa o que está sendo digitado (autocomplete inline).
#[tauri::command]
pub fn omnibox_complete(db: State<'_, Db>, prefix: String) -> Option<String> {
    db.with(|c| history::complete_host(c, &prefix))
        .ok()
        .flatten()
}

/// Traz a janela do overlay para a frente e arredonda os cantos (Windows).
#[cfg(windows)]
fn raise_and_round<R: Runtime>(overlay: &Webview<R>, width: f64, height: f64, scale: f64) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    };

    let (w, h, r) = (
        (width * scale).round() as i32,
        (height * scale).round() as i32,
        (RADIUS * scale).round() as i32,
    );
    let result = overlay.with_webview(move |platform| {
        // SAFETY: roda na thread da UI; o controller e o HWND vivem enquanto a webview existe.
        // Depois de `SetWindowRgn` a região pertence ao sistema (não se libera).
        unsafe {
            let mut hwnd = HWND::default();
            if platform.controller().ParentWindow(&mut hwnd).is_err() {
                return;
            }
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            SetWindowRgn(
                hwnd,
                Some(CreateRoundRectRgn(0, 0, w + 1, h + 1, r * 2, r * 2)),
                true,
            );
        }
    });
    if let Err(error) = result {
        eprintln!("não consegui preparar o overlay: {error}");
    }
}

#[cfg(not(windows))]
fn raise_and_round<R: Runtime>(_overlay: &Webview<R>, _width: f64, _height: f64, _scale: f64) {}

/// O campo do omnibox mudou (texto ou item selecionado): recalcula, posiciona e mostra o
/// dropdown. Devolve quantos itens há (para o shell girar a seleção com as setas).
#[tauri::command]
pub fn omnibox_update<R: Runtime>(
    app: AppHandle<R>,
    window: Window<R>,
    query: String,
    selected: usize,
    anchor: Anchor,
) -> Result<usize, NavError> {
    let items = suggestions(&app, &query);
    let count = items.len();
    let Some(overlay) = overlay(&app) else {
        return Ok(count);
    };
    if items.is_empty() {
        hide(&app);
        return Ok(0);
    }
    let height = items.len() as f64 * ITEM_HEIGHT + PADDING * 2.0;
    overlay.set_position(LogicalPosition::new(anchor.x, anchor.y))?;
    overlay.set_size(LogicalSize::new(anchor.width, height))?;
    raise_and_round(&overlay, anchor.width, height, window.scale_factor()?);
    overlay.show()?;
    let state = PopupState {
        query,
        items,
        selected: selected.min(count - 1),
    };
    let _ = app.emit_to(OVERLAY_LABEL, POPUP_EVENT, state);
    Ok(count)
}

/// Executa o item `index` da lista de `query` (Enter no campo ou clique no overlay).
#[tauri::command]
pub async fn omnibox_accept<R: Runtime>(
    app: AppHandle<R>,
    query: String,
    index: usize,
) -> Result<(), NavError> {
    let items = suggestions(&app, &query);
    hide(&app);
    let _ = app.emit_to(SHELL_LABEL, CLOSED_EVENT, ());
    let Some(item) = items.get(index) else {
        return Ok(());
    };
    match (item.kind, item.tab_id) {
        (Kind::Tab, Some(id)) => tabs::activate(&app, id),
        _ => {
            let url = item.url.parse().map_err(|_| NavError::BadAddress)?;
            tabs::active_webview(&app)?.1.navigate(url)?;
            tabs::focus_active(&app);
        }
    }
    Ok(())
}

/// Esc, perda de foco ou texto vazio: some com o dropdown.
#[tauri::command]
pub fn omnibox_dismiss<R: Runtime>(app: AppHandle<R>) {
    hide(&app);
}
