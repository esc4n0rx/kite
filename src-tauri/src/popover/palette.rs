//! Paleta de comandos (`Ctrl+K`): ações do catálogo de atalhos, abas, favoritos e histórico,
//! num campo próprio no overlay (que fica com o foco enquanto ela está aberta).

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::nav::NavError;
use crate::omnibox::popup::{self, OVERLAY_LABEL};
use crate::omnibox::{SearchEngine, SearchEngineState};
use crate::shortcuts::{self, CATALOG, KeymapState, ShortcutInfo};
use crate::storage::{Db, bookmarks, history};
use crate::tabs::{self, model::Tab, model::TabId};
use crate::window::MAIN_LABEL;

/// Evento para o overlay mostrar a paleta (limpa).
pub const PALETTE_EVENT: &str = "popup-palette";

const WIDTH: f64 = 560.0;
const HEIGHT: f64 = 420.0;
const TOP: f64 = 80.0;
const MAX_ITEMS: usize = 40;
/// Quantos favoritos e itens do histórico entram.
const FETCH: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Action,
    Tab,
    Bookmark,
    History,
    Search,
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub kind: Kind,
    pub title: String,
    pub detail: String,
    /// Atalho da ação (para mostrar ao lado).
    pub combo: String,
    /// Ação: id do catálogo; aba: número; o resto: URL.
    pub target: String,
}

/// Minúsculas e sem os acentos do português, para "historico" achar "histórico".
fn fold(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

/// Todas as palavras digitadas aparecem no texto?
fn matches(query: &str, text: &str) -> bool {
    let text = fold(text);
    fold(query)
        .split_whitespace()
        .all(|word| text.contains(word))
}

/// Monta a lista. Sem consulta: abas abertas e depois as ações.
fn build(
    query: &str,
    actions: &[ShortcutInfo],
    tabs: &[Tab],
    bookmarks: &[(String, String)],
    history: &[(String, String)],
) -> Vec<Item> {
    let tab_items = tabs
        .iter()
        .filter(|t| matches(query, &format!("{} {}", t.title, t.url)))
        .map(|t| Item {
            kind: Kind::Tab,
            title: if t.title.is_empty() {
                "Nova aba".to_owned()
            } else {
                t.title.clone()
            },
            detail: t.url.clone(),
            combo: String::new(),
            target: t.id.to_string(),
        });
    let action_items = actions
        .iter()
        .filter(|a| a.id != "palette" && matches(query, a.label))
        .map(|a| Item {
            kind: Kind::Action,
            title: a.label.to_owned(),
            detail: String::new(),
            combo: a.combo.clone(),
            target: a.id.to_owned(),
        });
    let pages = |kind: Kind, list: &[(String, String)]| -> Vec<Item> {
        if query.trim().is_empty() {
            return Vec::new();
        }
        list.iter()
            .map(|(url, title)| Item {
                kind,
                title: if title.is_empty() {
                    url.clone()
                } else {
                    title.clone()
                },
                detail: url.clone(),
                combo: String::new(),
                target: url.clone(),
            })
            .collect()
    };
    let mut out: Vec<Item> = if query.trim().is_empty() {
        tab_items.chain(action_items).collect()
    } else {
        action_items.chain(tab_items).collect()
    };
    out.extend(pages(Kind::Bookmark, bookmarks));
    let known: Vec<String> = out.iter().map(|i| i.detail.clone()).collect();
    out.extend(
        pages(Kind::History, history)
            .into_iter()
            .filter(|i| !known.contains(&i.detail)),
    );
    out.truncate(MAX_ITEMS);
    out
}

fn search<R: Runtime>(app: &AppHandle<R>, query: &str) -> Vec<Item> {
    let query = query.trim();
    let (saved, visited) = if query.is_empty() {
        Default::default()
    } else {
        app.state::<Db>()
            .with(|c| {
                Ok((
                    bookmarks::search(c, query, FETCH)?
                        .into_iter()
                        .map(|b| (b.url, b.title))
                        .collect::<Vec<_>>(),
                    history::search(c, query, FETCH)?
                        .into_iter()
                        .map(|h| (h.url, h.title))
                        .collect::<Vec<_>>(),
                ))
            })
            .unwrap_or_else(|error| {
                eprintln!("paleta sem histórico/favoritos: {error}");
                Default::default()
            })
    };
    let actions = app.state::<KeymapState>().infos();
    let mut items = build(query, &actions, &tabs::list(app), &saved, &visited);
    add_web_search(&mut items, query, app.state::<SearchEngineState>().get());
    items
}

/// "Pesquisar na web": depois das ações e abas que combinam (primeiro, se nenhuma combinar).
fn add_web_search(items: &mut Vec<Item>, query: &str, engine: SearchEngine) {
    if query.is_empty() {
        return;
    }
    let at = items
        .iter()
        .position(|i| !matches!(i.kind, Kind::Action | Kind::Tab))
        .unwrap_or(items.len());
    items.insert(
        at,
        Item {
            kind: Kind::Search,
            title: format!("Pesquisar “{query}”"),
            detail: engine.name().to_owned(),
            combo: String::new(),
            target: engine.search_url(query).to_string(),
        },
    );
}

/// Abre a paleta, centrada no topo da janela, com o foco.
pub fn open<R: Runtime>(app: &AppHandle<R>) -> Result<(), NavError> {
    let window = app.get_window(MAIN_LABEL).ok_or(NavError::NoContent)?;
    let size = window
        .inner_size()?
        .to_logical::<f64>(window.scale_factor()?);
    let width = WIDTH.min(size.width - 32.0);
    let height = HEIGHT.min(size.height - TOP - 16.0);
    popup::take_over(app, popup::MODE_PALETTE);
    popup::place(
        app,
        &window,
        ((size.width - width) / 2.0, TOP, width, height),
    )?;
    if let Some(overlay) = app.get_webview(OVERLAY_LABEL) {
        let _ = overlay.set_focus();
    }
    let _ = app.emit_to(OVERLAY_LABEL, PALETTE_EVENT, ());
    Ok(())
}

#[tauri::command]
pub fn palette_search<R: Runtime>(app: AppHandle<R>, query: String) -> Vec<Item> {
    search(&app, &query)
}

/// Executa o item escolhido.
#[tauri::command]
pub async fn palette_run<R: Runtime>(
    app: AppHandle<R>,
    kind: String,
    target: String,
) -> Result<(), NavError> {
    popup::hide(&app);
    match kind.as_str() {
        "action" => {
            if let Some(entry) = CATALOG.iter().find(|e| e.id == target) {
                shortcuts::run(&app, entry.action);
            }
        }
        "tab" => {
            if let Ok(id) = target.parse::<TabId>() {
                tabs::activate(&app, id);
            }
        }
        _ => {
            let url = target.parse().map_err(|_| NavError::BadAddress)?;
            tabs::active_webview(&app)?.1.navigate(url)?;
            tabs::focus_active(&app);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actions() -> Vec<ShortcutInfo> {
        KeymapState::default().infos()
    }

    #[test]
    fn matching_ignores_case_accents_and_word_order() {
        assert!(matches("HISTORICO abrir", "Abrir histórico"));
        assert!(!matches("favorito", "Abrir histórico"));
    }

    #[test]
    fn web_search_comes_first_only_when_nothing_else_matches() {
        let mut items = build("zzz", &actions(), &[], &[], &[]);
        add_web_search(&mut items, "zzz", SearchEngine::Google);
        assert_eq!(items[0].kind, Kind::Search);
        assert!(items[0].target.contains("google.com/search?q=zzz"));
        let mut items = build("config", &actions(), &[], &[], &[]);
        add_web_search(&mut items, "config", SearchEngine::Google);
        assert_eq!(items[0].kind, Kind::Action);
        assert_eq!(items.last().unwrap().kind, Kind::Search);
    }

    #[test]
    fn the_palette_does_not_list_itself() {
        let items = build("", &actions(), &[], &[], &[]);
        assert!(items.iter().all(|i| i.target != "palette"));
        assert!(items.iter().any(|i| i.target == "settings"));
    }

    #[test]
    fn pages_only_appear_with_a_query_and_history_does_not_repeat_bookmarks() {
        let saved = [("https://a.com".to_owned(), "A".to_owned())];
        let none = build("", &actions(), &[], &saved, &saved);
        assert!(none.iter().all(|i| i.kind == Kind::Action));
        let some = build("zzz", &actions(), &[], &saved, &saved);
        assert_eq!(some.len(), 1);
        assert_eq!(some[0].kind, Kind::Bookmark);
    }
}
