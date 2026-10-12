//! Favoritos na UI: a barra da sidebar (até 10 entradas, com pastas), a estrela do omnibox e
//! `Ctrl+D`. A persistência está em [`crate::storage::bookmarks`]; o gerenciamento completo
//! (criar pastas, mover, reordenar) é a página `kite://bookmarks`.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::nav::{NavError, SHELL_LABEL};
use crate::storage::bookmarks::{self, BAR_LIMIT, Bookmark, FolderNode, Placement};
use crate::storage::{Db, favicons, history, now_ms};
use crate::tabs;

/// Evento com o estado novo da barra, enviado ao shell a cada mudança.
pub const CHANGED_EVENT: &str = "bookmarks-changed";
/// Evento com um aviso curto para o shell mostrar (ex.: "Adicionado aos favoritos").
pub const TOAST_EVENT: &str = "bookmark-toast";

/// Uma entrada da barra: favorito ou pasta (com tudo dentro, em qualquer profundidade).
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum BarEntry {
    Bookmark {
        id: i64,
        url: String,
        title: String,
        /// Ícone em cache (`data:` URI), se houver.
        favicon: Option<String>,
    },
    Folder {
        id: i64,
        name: String,
        entries: Vec<BarEntry>,
    },
}

/// O que a sidebar precisa: a barra, quantas entradas ficaram de fora e todas as URLs
/// favoritas (para a estrela do omnibox saber se a página atual é favorita).
#[derive(Debug, Clone, Serialize)]
pub struct BarState {
    pub entries: Vec<BarEntry>,
    pub hidden: usize,
    pub urls: Vec<String>,
}

fn bookmark_entry(conn: &rusqlite::Connection, b: Bookmark) -> crate::storage::Result<BarEntry> {
    let favicon = match history::host_key(&b.url) {
        Some(host) => favicons::get(conn, &host, now_ms())?.map(|f| f.data_uri()),
        None => None,
    };
    Ok(BarEntry::Bookmark {
        id: b.id,
        title: if b.title.is_empty() {
            b.url.clone()
        } else {
            b.title
        },
        url: b.url,
        favicon,
    })
}

fn folder_entry(conn: &rusqlite::Connection, f: FolderNode) -> crate::storage::Result<BarEntry> {
    let entries = f
        .folders
        .into_iter()
        .map(|sub| folder_entry(conn, sub))
        .chain(f.bookmarks.into_iter().map(|b| bookmark_entry(conn, b)))
        .collect::<crate::storage::Result<_>>()?;
    Ok(BarEntry::Folder {
        id: f.id,
        name: f.name,
        entries,
    })
}

/// Todas as URLs favoritas da árvore.
fn collect_urls(folders: &[FolderNode], bookmarks: &[Bookmark], out: &mut Vec<String>) {
    out.extend(bookmarks.iter().map(|b| b.url.clone()));
    for folder in folders {
        collect_urls(&folder.folders, &folder.bookmarks, out);
    }
}

fn bar_state<R: Runtime>(app: &AppHandle<R>) -> BarState {
    let result = app.state::<Db>().with(|conn| {
        let tree = bookmarks::tree(conn)?;
        let mut urls = Vec::new();
        collect_urls(&tree.folders, &tree.bookmarks, &mut urls);
        let total = tree.folders.len() + tree.bookmarks.len();
        let entries = tree
            .folders
            .into_iter()
            .map(|f| folder_entry(conn, f))
            .chain(tree.bookmarks.into_iter().map(|b| bookmark_entry(conn, b)))
            .take(BAR_LIMIT)
            .collect::<crate::storage::Result<Vec<_>>>()?;
        Ok(BarState {
            entries,
            hidden: total.saturating_sub(BAR_LIMIT),
            urls,
        })
    });
    result.unwrap_or_else(|error| {
        eprintln!("não consegui listar os favoritos: {error}");
        BarState {
            entries: Vec::new(),
            hidden: 0,
            urls: Vec::new(),
        }
    })
}

/// Manda o estado novo da barra ao shell (depois de qualquer mudança nos favoritos).
pub fn notify<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.emit_to(SHELL_LABEL, CHANGED_EVENT, bar_state(app));
}

fn toast<R: Runtime>(app: &AppHandle<R>, message: &str) {
    let _ = app.emit_to(SHELL_LABEL, TOAST_EVENT, message);
}

/// Só páginas web viram favorito (não a nova aba, o histórico ou páginas de erro).
pub fn bookmarkable(url: &str) -> bool {
    history::is_recordable(url)
}

/// Alterna o favorito da aba ativa (`Ctrl+D` e estrela) e avisa o que aconteceu.
/// Devolve se agora é favorito.
pub fn toggle_active<R: Runtime>(app: &AppHandle<R>) -> Result<bool, NavError> {
    let (id, _) = tabs::active_webview(app).map_err(|_| NavError::NoContent)?;
    let Some((url, title)) = tabs::read_tab(app, id, |t| (t.url.clone(), t.title.clone())) else {
        return Ok(false);
    };
    if !bookmarkable(&url) {
        toast(app, "Esta página não pode ser favoritada");
        return Ok(false);
    }
    let placement = app
        .state::<Db>()
        .with(|c| bookmarks::toggle(c, &url, &title, now_ms()))
        .map_err(|e| NavError::Storage(e.to_string()))?;
    notify(app);
    toast(
        app,
        match placement {
            None => "Removido dos favoritos",
            Some(Placement::Bar) => "Adicionado aos favoritos",
            Some(Placement::Other) => "Barra cheia: salvo em “Outros favoritos”",
        },
    );
    Ok(placement.is_some())
}

#[tauri::command]
pub fn bookmarks_bar<R: Runtime>(app: AppHandle<R>) -> BarState {
    bar_state(&app)
}

#[tauri::command]
pub fn bookmark_toggle<R: Runtime>(app: AppHandle<R>) -> Result<bool, NavError> {
    toggle_active(&app)
}

#[tauri::command]
pub fn bookmark_remove<R: Runtime>(
    app: AppHandle<R>,
    db: State<'_, Db>,
    id: i64,
) -> Result<(), NavError> {
    db.with(|c| bookmarks::remove(c, id))
        .map_err(|e| NavError::Storage(e.to_string()))?;
    notify(&app);
    Ok(())
}

/// Abre o favorito na aba ativa.
#[tauri::command]
pub fn bookmark_open<R: Runtime>(
    app: AppHandle<R>,
    db: State<'_, Db>,
    id: i64,
) -> Result<(), NavError> {
    let url = db
        .with(|c| bookmarks::by_id(c, id))
        .map_err(|e| NavError::Storage(e.to_string()))?
        .and_then(|b| b.url.parse().ok())
        .ok_or(NavError::BadAddress)?;
    tabs::active_webview(&app)?.1.navigate(url)?;
    tabs::focus_active(&app);
    Ok(())
}
