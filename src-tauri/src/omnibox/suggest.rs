//! Sugestões do omnibox: o que foi digitado (endereço ou busca), favoritos, abas abertas e
//! histórico que combinam. Tudo local: nada sai da máquina.

use std::collections::HashSet;

use serde::Serialize;

use super::{SearchEngine, resolve_with};
use crate::storage::bookmarks::Bookmark;
use crate::storage::history::HistoryEntry;
use crate::tabs::model::{Tab, TabId};

const MAX_BOOKMARKS: usize = 3;
const MAX_TABS: usize = 3;
const MAX_HISTORY: usize = 4;
/// Teto da lista inteira (cabe no overlay sem rolagem).
pub const MAX_TOTAL: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Ir direto para o endereço digitado.
    Navigate,
    Search,
    /// Mudar para uma aba já aberta.
    Tab,
    Bookmark,
    History,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    pub kind: Kind,
    pub title: String,
    pub detail: String,
    /// Para onde ir (vazio em sugestões de aba: vale o `tab_id`).
    pub url: String,
    pub tab_id: Option<TabId>,
}

/// De onde vêm as sugestões além do texto digitado.
#[derive(Default)]
pub struct Sources<'a> {
    pub tabs: &'a [Tab],
    pub history: &'a [HistoryEntry],
    pub bookmarks: &'a [Bookmark],
}

/// Sugestões para `query`, na ordem de exibição. Vazio se não há o que sugerir.
pub fn build(query: &str, engine: SearchEngine, sources: &Sources<'_>) -> Vec<Suggestion> {
    let Some(primary) = resolve_with(query, engine) else {
        return Vec::new();
    };
    let query = query.trim();
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    if primary.is_search {
        out.push(search(query, engine));
    } else {
        seen.insert(primary.url.to_string());
        out.push(Suggestion {
            kind: Kind::Navigate,
            title: query.to_owned(),
            detail: "Ir para o endereço".to_owned(),
            url: primary.url.to_string(),
            tab_id: None,
        });
        out.push(search(query, engine));
    }

    let needle = query.to_lowercase();
    let matches = |title: &str, url: &str| {
        title.to_lowercase().contains(&needle) || url.to_lowercase().contains(&needle)
    };

    for b in sources
        .bookmarks
        .iter()
        .filter(|b| matches(&b.title, &b.url))
        .filter(|b| seen.insert(b.url.clone()))
        .take(MAX_BOOKMARKS)
    {
        out.push(Suggestion {
            kind: Kind::Bookmark,
            title: label(&b.title, &b.url),
            detail: b.url.clone(),
            url: b.url.clone(),
            tab_id: None,
        });
    }

    for t in sources
        .tabs
        .iter()
        .filter(|t| !t.url.is_empty() && matches(&t.title, &t.url))
        .take(MAX_TABS)
    {
        out.push(Suggestion {
            kind: Kind::Tab,
            title: label(&t.title, &t.url),
            detail: format!("Mudar para a aba · {}", t.url),
            url: String::new(),
            tab_id: Some(t.id),
        });
    }

    for h in sources
        .history
        .iter()
        .filter(|h| seen.insert(h.url.clone()))
        .take(MAX_HISTORY)
    {
        out.push(Suggestion {
            kind: Kind::History,
            title: label(&h.title, &h.url),
            detail: h.url.clone(),
            url: h.url.clone(),
            tab_id: None,
        });
    }

    out.truncate(MAX_TOTAL);
    out
}

fn label(title: &str, url: &str) -> String {
    if title.is_empty() { url } else { title }.to_owned()
}

fn search(query: &str, engine: SearchEngine) -> Suggestion {
    Suggestion {
        kind: Kind::Search,
        title: query.to_owned(),
        detail: format!("Buscar com {}", engine.name()),
        url: engine.search_url(query).to_string(),
        tab_id: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tabs::model::Tabs;

    fn tabs_with(entries: &[(&str, &str)]) -> Vec<Tab> {
        let mut tabs = Tabs::default();
        for (url, title) in entries {
            let id = tabs.open((*url).to_owned());
            tabs.update(id, |t| t.title = (*title).to_owned());
        }
        tabs.list().to_vec()
    }

    fn hist(url: &str, title: &str) -> HistoryEntry {
        HistoryEntry {
            url: url.to_owned(),
            host: String::new(),
            title: title.to_owned(),
            visit_count: 1,
            last_visit: 1,
        }
    }

    fn mark(url: &str, title: &str) -> Bookmark {
        Bookmark {
            id: 1,
            folder_id: None,
            url: url.to_owned(),
            title: title.to_owned(),
            position: 0,
            created_at: 1,
        }
    }

    fn kinds(items: &[Suggestion]) -> Vec<Kind> {
        items.iter().map(|s| s.kind).collect()
    }

    #[test]
    fn empty_query_has_no_suggestions() {
        assert!(build("  ", SearchEngine::default(), &Sources::default()).is_empty());
    }

    #[test]
    fn plain_text_offers_only_a_search() {
        let items = build("gatos", SearchEngine::default(), &Sources::default());
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, Kind::Search);
        assert_eq!(items[0].url, "https://duckduckgo.com/?q=gatos");
    }

    #[test]
    fn address_offers_navigate_first_then_search() {
        let items = build("example.com", SearchEngine::default(), &Sources::default());
        assert_eq!(items[0].kind, Kind::Navigate);
        assert_eq!(items[0].url, "https://example.com/");
        assert_eq!(items[1].kind, Kind::Search);
    }

    #[test]
    fn open_tabs_that_match_are_suggested() {
        let tabs = tabs_with(&[
            ("https://github.com/", "GitHub"),
            ("https://example.com/", "Example Domain"),
        ]);
        let sources = Sources {
            tabs: &tabs,
            ..Sources::default()
        };
        let items = build("git", SearchEngine::default(), &sources);
        let found: Vec<_> = items.iter().filter(|s| s.kind == Kind::Tab).collect();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "GitHub");
        assert_eq!(found[0].tab_id, Some(tabs[0].id));
    }

    #[test]
    fn blank_new_tabs_are_not_suggested() {
        let tabs = tabs_with(&[("", "")]);
        let sources = Sources {
            tabs: &tabs,
            ..Sources::default()
        };
        let items = build("x", SearchEngine::default(), &sources);
        assert!(items.iter().all(|s| s.kind != Kind::Tab));
    }

    #[test]
    fn order_is_bookmarks_then_tabs_then_history() {
        let tabs = tabs_with(&[("https://github.com/", "GitHub")]);
        let history = [hist("https://github.com/rust-lang", "rust")];
        let bookmarks = [mark("https://github.com/pinned", "Pinned GitHub")];
        let sources = Sources {
            tabs: &tabs,
            history: &history,
            bookmarks: &bookmarks,
        };
        let items = build("git", SearchEngine::default(), &sources);
        assert_eq!(
            kinds(&items),
            [Kind::Search, Kind::Bookmark, Kind::Tab, Kind::History]
        );
    }

    #[test]
    fn history_does_not_repeat_a_bookmark_or_the_typed_address() {
        // O banco já filtra o histórico pela consulta; aqui só a deduplicação.
        let typed = [hist("https://example.com/", "Example")];
        let items = build(
            "example.com",
            SearchEngine::default(),
            &Sources {
                history: &typed,
                ..Sources::default()
            },
        );
        assert!(items.iter().all(|s| s.kind != Kind::History), "{items:?}");

        let history = [hist("https://pinned.com/", "Pinned")];
        let bookmarks = [mark("https://pinned.com/", "Pinned")];
        let items = build(
            "pinned",
            SearchEngine::default(),
            &Sources {
                history: &history,
                bookmarks: &bookmarks,
                ..Sources::default()
            },
        );
        assert_eq!(
            items
                .iter()
                .filter(|s| s.url == "https://pinned.com/")
                .count(),
            1
        );
        assert_eq!(items.iter().filter(|s| s.kind == Kind::Bookmark).count(), 1);
    }

    #[test]
    fn each_source_is_capped_and_the_list_is_bounded() {
        let many_tabs = tabs_with(
            &(0..10)
                .map(|_| ("https://site.com/", "Site"))
                .collect::<Vec<_>>(),
        );
        let many_history: Vec<_> = (0..10)
            .map(|i| hist(&format!("https://site{i}.com/"), "Site"))
            .collect();
        let many_marks: Vec<_> = (0..10)
            .map(|i| mark(&format!("https://mark{i}.com/site"), "Site"))
            .collect();
        let sources = Sources {
            tabs: &many_tabs,
            history: &many_history,
            bookmarks: &many_marks,
        };
        let items = build("site", SearchEngine::default(), &sources);
        assert_eq!(
            items.iter().filter(|s| s.kind == Kind::Bookmark).count(),
            MAX_BOOKMARKS
        );
        assert_eq!(
            items.iter().filter(|s| s.kind == Kind::Tab).count(),
            MAX_TABS
        );
        assert!(items.len() <= MAX_TOTAL);
    }

    #[test]
    fn matching_ignores_case_and_untitled_entries_show_the_url() {
        let history = [hist("https://github.com/", "")];
        let sources = Sources {
            history: &history,
            ..Sources::default()
        };
        let items = build("GITHUB", SearchEngine::default(), &sources);
        let h = items.iter().find(|s| s.kind == Kind::History).unwrap();
        assert_eq!(h.title, "https://github.com/");
    }
}
