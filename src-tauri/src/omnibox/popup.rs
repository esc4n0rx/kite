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

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, Ordering};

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
/// Evento para o overlay passar a mostrar o popover de downloads.
pub const DOWNLOADS_VIEW_EVENT: &str = "popup-downloads";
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

/// O que o overlay mostra agora, e o suficiente para o botão que abre o popover de downloads
/// também fechá-lo: clicar fora tira o foco do overlay (que o esconde) um instante antes de o
/// clique chegar ao botão, que então não pode reabri-lo.
#[derive(Default)]
pub struct PopupMeta {
    /// O que o overlay mostra (um dos `MODE_*`).
    mode: AtomicU8,
    downloads_open: AtomicBool,
    downloads_closed_at: AtomicI64,
    /// Canto de ancoragem do popover: (x, borda de baixo) em px lógicos.
    anchor: Mutex<(f64, f64)>,
    /// Só no harness de medição: impede fechar o overlay (para capturar a tela com a janela
    /// fora de foco, onde o "clicar fora" o esconderia na hora).
    #[cfg(any(debug_assertions, feature = "bench"))]
    pub keep_open: AtomicBool,
}

const MODE_NONE: u8 = 0;
const MODE_OMNIBOX: u8 = 1;
const MODE_DOWNLOADS: u8 = 2;
pub const MODE_MENU: u8 = 3;
pub const MODE_PALETTE: u8 = 4;

/// Passa o overlay para outro conteúdo, encerrando o que estava aberto.
pub fn take_over<R: Runtime>(app: &AppHandle<R>, mode: u8) {
    crate::popover::menu::cancel(app);
    let meta = app.state::<PopupMeta>();
    meta.downloads_open.store(false, Ordering::SeqCst);
    meta.mode.store(mode, Ordering::SeqCst);
}

/// Quanto tempo depois de fechado por perda de foco o botão ainda conta como "o clique que fechou".
const REOPEN_GUARD_MS: i64 = 400;
const DOWNLOADS_WIDTH: f64 = 380.0;
const DOWNLOADS_MIN_HEIGHT: f64 = 120.0;
const DOWNLOADS_MAX_HEIGHT: f64 = 480.0;
/// Altura estimada até o conteúdo medir a sua (`downloads_popover_fit`).
const DOWNLOADS_GUESS_HEIGHT: f64 = 200.0;

pub fn hide<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(any(debug_assertions, feature = "bench"))]
    if app.state::<PopupMeta>().keep_open.load(Ordering::SeqCst) {
        return;
    }
    if let Some(overlay) = overlay(app) {
        let _ = overlay.hide();
    }
    crate::popover::menu::cancel(app);
    let meta = app.state::<PopupMeta>();
    meta.mode.store(MODE_NONE, Ordering::SeqCst);
    if meta.downloads_open.swap(false, Ordering::SeqCst) {
        meta.downloads_closed_at
            .store(crate::storage::now_ms(), Ordering::SeqCst);
    }
}

/// Posiciona, arredonda, traz para a frente e mostra o overlay.
pub fn place<R: Runtime>(
    app: &AppHandle<R>,
    window: &Window<R>,
    rect: (f64, f64, f64, f64),
) -> Result<(), NavError> {
    let Some(overlay) = overlay(app) else {
        return Ok(());
    };
    let (x, y, width, height) = rect;
    overlay.set_position(LogicalPosition::new(x, y))?;
    overlay.set_size(LogicalSize::new(width, height))?;
    raise_and_round(&overlay, width, height, window.scale_factor()?);
    overlay.show()?;
    Ok(())
}

/// Abre (ou fecha, se já aberto) o popover de downloads, com a borda de baixo em `bottom` e a
/// esquerda em `x`. O conteúdo mede a própria altura e pede o ajuste por [`downloads_popover_fit`].
#[tauri::command]
pub fn downloads_popover<R: Runtime>(
    app: AppHandle<R>,
    window: Window<R>,
    x: f64,
    bottom: f64,
) -> Result<(), NavError> {
    let meta = app.state::<PopupMeta>();
    if meta.downloads_open.load(Ordering::SeqCst) {
        hide(&app);
        return Ok(());
    }
    let closed_ago = crate::storage::now_ms() - meta.downloads_closed_at.load(Ordering::SeqCst);
    if closed_ago < REOPEN_GUARD_MS {
        return Ok(()); // o clique que fechou foi este
    }
    *meta.anchor.lock().unwrap_or_else(|e| e.into_inner()) = (x, bottom);
    let y = (bottom - DOWNLOADS_GUESS_HEIGHT).max(crate::window::layout::TITLE_BAR_HEIGHT);
    place(
        &app,
        &window,
        (x, y, DOWNLOADS_WIDTH, DOWNLOADS_GUESS_HEIGHT),
    )?;
    take_over(&app, MODE_DOWNLOADS);
    meta.downloads_open.store(true, Ordering::SeqCst);
    let _ = app.emit_to(OVERLAY_LABEL, DOWNLOADS_VIEW_EVENT, ());
    crate::downloads::publish(&app);
    // Com o foco no overlay, clicar em qualquer outro lugar o esconde (blur).
    if let Some(overlay) = overlay(&app) {
        let _ = overlay.set_focus();
    }
    Ok(())
}

/// O conteúdo do popover mediu `height`: ajusta o overlay (a borda de baixo fica no lugar).
#[tauri::command]
pub fn downloads_popover_fit<R: Runtime>(
    app: AppHandle<R>,
    window: Window<R>,
    height: f64,
) -> Result<(), NavError> {
    let meta = app.state::<PopupMeta>();
    if !meta.downloads_open.load(Ordering::SeqCst) {
        return Ok(());
    }
    let (x, bottom) = *meta.anchor.lock().unwrap_or_else(|e| e.into_inner());
    let height = height.clamp(DOWNLOADS_MIN_HEIGHT, DOWNLOADS_MAX_HEIGHT);
    let y = (bottom - height).max(crate::window::layout::TITLE_BAR_HEIGHT);
    let height = height.min(bottom - y);
    place(&app, &window, (x, y, DOWNLOADS_WIDTH, height))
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
    if overlay(&app).is_none() {
        return Ok(count);
    }
    if items.is_empty() {
        hide(&app);
        return Ok(0);
    }
    let height = items.len() as f64 * ITEM_HEIGHT + PADDING * 2.0;
    take_over(&app, MODE_OMNIBOX);
    place(&app, &window, (anchor.x, anchor.y, anchor.width, height))?;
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

/// O campo do omnibox desistiu (Esc, perda de foco, texto vazio): some só com as sugestões. A
/// paleta e os menus tiram o foco do campo ao abrir e não podem ser fechados por isso.
#[tauri::command]
pub fn omnibox_dismiss<R: Runtime>(app: AppHandle<R>) {
    if app.state::<PopupMeta>().mode.load(Ordering::SeqCst) == MODE_OMNIBOX {
        hide(&app);
    }
}

/// O próprio overlay pede para fechar (Esc ou clique fora).
#[tauri::command]
pub fn overlay_dismiss<R: Runtime>(app: AppHandle<R>) {
    hide(&app);
}
