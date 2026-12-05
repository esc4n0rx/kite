//! Menu de contexto desenhado pelo Kite, no overlay. O Rust guarda os itens e o que fazer com a
//! escolha; o overlay só os mostra e devolve o identificador clicado.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, Window};

use crate::favorites::{self, BarEntry};
use crate::nav::NavError;
use crate::omnibox::popup::{self, OVERLAY_LABEL};
use crate::tabs::{self, model::TabId};
use crate::window::MAIN_LABEL;

/// Evento para o overlay mostrar o menu.
pub const MENU_EVENT: &str = "popup-menu";

/// Medidas (px lógicos) que o `Menu.svelte` espelha.
const WIDTH: f64 = 260.0;
const ITEM_HEIGHT: f64 = 30.0;
const SEPARATOR_HEIGHT: f64 = 9.0;
const PADDING: f64 = 6.0;
/// Itens demais viram rolagem.
const MAX_HEIGHT: f64 = 420.0;

#[derive(Debug, Clone, Default, Serialize)]
pub struct MenuItem {
    pub id: i32,
    pub label: String,
    pub shortcut: String,
    pub enabled: bool,
    pub checked: bool,
    pub separator: bool,
}

impl MenuItem {
    pub fn new(id: i32, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            enabled: true,
            ..Self::default()
        }
    }

    pub fn separator() -> Self {
        Self {
            separator: true,
            ..Self::default()
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// De quem é o menu aberto.
enum Target {
    Tab(TabId),
    /// Favoritos de uma pasta da barra: o identificador do item é o índice nesta lista.
    Folder(Vec<i64>),
    /// Menu do WebView2: o identificador é o comando nativo; os argumentos ficam na thread da UI.
    Page(TabId),
}

#[derive(Default)]
pub struct MenuState(Mutex<Option<(Target, Vec<MenuItem>)>>);

impl MenuState {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<(Target, Vec<MenuItem>)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn height(items: &[MenuItem]) -> f64 {
    let content: f64 = items
        .iter()
        .map(|item| {
            if item.separator {
                SEPARATOR_HEIGHT
            } else {
                ITEM_HEIGHT
            }
        })
        .sum();
    (content + PADDING * 2.0).min(MAX_HEIGHT)
}

/// Canto do menu: no ponteiro, sem sair da janela.
fn position(point: (f64, f64), size: (f64, f64), window: (f64, f64)) -> (f64, f64) {
    let clamp = |start: f64, length: f64, limit: f64| start.min(limit - length).max(0.0);
    (
        clamp(point.0, size.0, window.0),
        clamp(point.1, size.1, window.1),
    )
}

/// Ponteiro do mouse em coordenadas lógicas da janela.
fn cursor<R: Runtime>(window: &Window<R>) -> tauri::Result<(f64, f64)> {
    let cursor = window.cursor_position()?;
    let origin = window.inner_position()?;
    let scale = window.scale_factor()?;
    Ok((
        (cursor.x - f64::from(origin.x)) / scale,
        (cursor.y - f64::from(origin.y)) / scale,
    ))
}

/// Mostra o menu em `point` (`None` = no ponteiro).
fn show<R: Runtime>(
    app: &AppHandle<R>,
    target: Target,
    items: Vec<MenuItem>,
    point: Option<(f64, f64)>,
) -> Result<(), NavError> {
    let window = app.get_window(MAIN_LABEL).ok_or(NavError::NoContent)?;
    let size = window
        .inner_size()?
        .to_logical::<f64>(window.scale_factor()?);
    let point = match point {
        Some(point) => point,
        None => cursor(&window)?,
    };
    popup::take_over(app, popup::MODE_MENU);
    let dimensions = (WIDTH, height(&items).min(size.height));
    let (x, y) = position(point, dimensions, (size.width, size.height));
    *app.state::<MenuState>().lock() = Some((target, items.clone()));
    popup::place(app, &window, (x, y, dimensions.0, dimensions.1))?;
    let _ = app.emit_to(OVERLAY_LABEL, MENU_EVENT, items);
    if let Some(overlay) = app.get_webview(OVERLAY_LABEL) {
        let _ = overlay.set_focus();
    }
    Ok(())
}

/// Menu da página (itens vindos do WebView2).
pub fn show_page<R: Runtime>(app: &AppHandle<R>, id: TabId, items: Vec<MenuItem>) {
    if let Err(error) = show(app, Target::Page(id), items, None) {
        eprintln!("não consegui mostrar o menu da página: {error}");
        complete_page(app, id, None);
    }
}

fn complete_page<R: Runtime>(app: &AppHandle<R>, id: TabId, command: Option<i32>) {
    #[cfg(windows)]
    super::context_menu::complete(app, id, command);
    #[cfg(not(windows))]
    let _ = (app, id, command);
}

/// Fecha o menu sem escolha (o WebView2 precisa ser avisado do menu de página).
pub fn cancel<R: Runtime>(app: &AppHandle<R>) {
    let Some(state) = app.try_state::<MenuState>() else {
        return;
    };
    let open = state.lock().take();
    if let Some((Target::Page(id), _)) = open {
        complete_page(app, id, None);
    }
}

const TAB_RELOAD: i32 = 1;
const TAB_DUPLICATE: i32 = 2;
const TAB_BOOKMARK: i32 = 3;
const TAB_CLOSE: i32 = 4;
const TAB_CLOSE_OTHERS: i32 = 5;
const TAB_REOPEN: i32 = 6;
const TAB_NEW: i32 = 7;

fn tab_items(has_url: bool, bookmarkable: bool, others: bool) -> Vec<MenuItem> {
    vec![
        MenuItem::new(TAB_NEW, "Nova aba"),
        MenuItem::separator(),
        MenuItem::new(TAB_RELOAD, "Recarregar").enabled(has_url),
        MenuItem::new(TAB_DUPLICATE, "Duplicar aba"),
        MenuItem::new(TAB_BOOKMARK, "Adicionar ou remover favorito").enabled(bookmarkable),
        MenuItem::separator(),
        MenuItem::new(TAB_CLOSE, "Fechar aba"),
        MenuItem::new(TAB_CLOSE_OTHERS, "Fechar as outras abas").enabled(others),
        MenuItem::new(TAB_REOPEN, "Reabrir aba fechada"),
    ]
}

/// Botão direito (ou tecla de menu) numa aba da barra lateral.
#[tauri::command]
pub async fn tab_menu<R: Runtime>(
    app: AppHandle<R>,
    id: TabId,
    x: f64,
    y: f64,
) -> Result<(), NavError> {
    let Some(url) = tabs::read_tab(&app, id, |t| t.url.clone()) else {
        return Ok(());
    };
    let items = tab_items(
        !url.is_empty(),
        favorites::bookmarkable(&url),
        tabs::list(&app).len() > 1,
    );
    show(&app, Target::Tab(id), items, Some((x, y)))
}

/// Favoritos de uma pasta, com os das subpastas (nome como prefixo).
fn flatten(entries: &[BarEntry], prefix: &str, out: &mut Vec<(i64, String)>) {
    for entry in entries {
        match entry {
            BarEntry::Bookmark { id, title, .. } => out.push((*id, format!("{prefix}{title}"))),
            BarEntry::Folder { name, entries, .. } => {
                flatten(entries, &format!("{prefix}{name} / "), out);
            }
        }
    }
}

/// Pasta da barra de favoritos: lista o conteúdo num menu.
#[tauri::command]
pub async fn folder_menu<R: Runtime>(
    app: AppHandle<R>,
    id: i64,
    x: f64,
    y: f64,
) -> Result<(), NavError> {
    let state = favorites::bar_state(&app);
    let entries = state.entries.iter().find_map(|entry| match entry {
        BarEntry::Folder {
            id: folder,
            entries,
            ..
        } if *folder == id => Some(entries),
        _ => None,
    });
    let mut found = Vec::new();
    if let Some(entries) = entries {
        flatten(entries, "", &mut found);
    }
    let mut items: Vec<MenuItem> = found
        .iter()
        .enumerate()
        .map(|(index, (_, title))| MenuItem::new(index as i32, title.clone()))
        .collect();
    if items.is_empty() {
        items.push(MenuItem::new(-1, "Pasta vazia").enabled(false));
    }
    let ids = found.into_iter().map(|(id, _)| id).collect();
    show(&app, Target::Folder(ids), items, Some((x, y)))
}

async fn run_tab<R: Runtime>(app: AppHandle<R>, id: TabId, choice: i32) -> Result<(), NavError> {
    match choice {
        TAB_RELOAD => {
            tabs::activate(&app, id);
            crate::nav::reload(app)?;
        }
        TAB_DUPLICATE => tabs::duplicate_tab(app, id).await?,
        TAB_BOOKMARK => {
            tabs::activate(&app, id);
            favorites::toggle_active(&app)?;
        }
        TAB_CLOSE => tabs::close(&app, id),
        TAB_CLOSE_OTHERS => tabs::close_others(&app, id),
        TAB_REOPEN => tabs::reopen(&app)?,
        TAB_NEW => {
            tabs::open_blank(&app)?;
        }
        _ => {}
    }
    Ok(())
}

/// O overlay devolve o item clicado.
#[tauri::command]
pub async fn menu_pick<R: Runtime>(app: AppHandle<R>, id: i32) -> Result<(), NavError> {
    let Some((target, items)) = app.state::<MenuState>().lock().take() else {
        return Ok(());
    };
    popup::hide(&app);
    let valid = items
        .iter()
        .any(|item| !item.separator && item.enabled && item.id == id);
    match target {
        Target::Page(tab) => {
            complete_page(&app, tab, valid.then_some(id));
            tabs::focus_active(&app);
        }
        Target::Tab(tab) if valid => run_tab(app, tab, id).await?,
        Target::Folder(ids) if valid => {
            if let Some(bookmark) = ids.get(id as usize) {
                favorites::bookmark_open(app.clone(), app.state(), *bookmark)?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn height_counts_items_and_separators() {
        let items = [MenuItem::new(1, "a"), MenuItem::separator()];
        assert_eq!(
            height(&items),
            ITEM_HEIGHT + SEPARATOR_HEIGHT + PADDING * 2.0
        );
        let many: Vec<_> = (0..100).map(|i| MenuItem::new(i, "x")).collect();
        assert_eq!(height(&many), MAX_HEIGHT);
    }

    #[test]
    fn menu_stays_inside_the_window() {
        let window = (800.0, 600.0);
        assert_eq!(position((10.0, 20.0), (260.0, 200.0), window), (10.0, 20.0));
        assert_eq!(
            position((790.0, 590.0), (260.0, 200.0), window),
            (540.0, 400.0)
        );
        assert_eq!(position((-5.0, -5.0), (260.0, 200.0), window), (0.0, 0.0));
    }

    #[test]
    fn tab_menu_disables_what_does_not_apply() {
        let items = tab_items(false, false, false);
        let enabled = |id| items.iter().any(|i| i.id == id && i.enabled);
        assert!(!enabled(TAB_RELOAD) && !enabled(TAB_BOOKMARK) && !enabled(TAB_CLOSE_OTHERS));
        assert!(enabled(TAB_CLOSE) && enabled(TAB_DUPLICATE));
    }
}
