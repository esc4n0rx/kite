//! Sugestões do omnibox: o que foi digitado (endereço ou busca), abas abertas que combinam e,
//! com a T05, histórico e favoritos. Nada sai da máquina.

use serde::Serialize;

use super::{SearchEngine, resolve_with};
use crate::tabs::model::{Tab, TabId};

/// Máximo de abas abertas sugeridas.
const MAX_TABS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Ir direto para o endereço digitado.
    Navigate,
    Search,
    /// Mudar para uma aba já aberta.
    Tab,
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

/// Sugestões para `query`, na ordem de exibição. Vazio se não há o que sugerir.
pub fn build(query: &str, engine: SearchEngine, tabs: &[Tab]) -> Vec<Suggestion> {
    let Some(primary) = resolve_with(query, engine) else {
        return Vec::new();
    };
    let query = query.trim();
    let mut out = Vec::new();

    if primary.is_search {
        out.push(search(query, engine));
    } else {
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
    out.extend(
        tabs.iter()
            .filter(|t| !t.url.is_empty())
            .filter(|t| {
                t.title.to_lowercase().contains(&needle) || t.url.to_lowercase().contains(&needle)
            })
            .take(MAX_TABS)
            .map(|t| Suggestion {
                kind: Kind::Tab,
                title: if t.title.is_empty() {
                    t.url.clone()
                } else {
                    t.title.clone()
                },
                detail: format!("Mudar para a aba · {}", t.url),
                url: String::new(),
                tab_id: Some(t.id),
            }),
    );
    out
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

    #[test]
    fn empty_query_has_no_suggestions() {
        assert!(build("  ", SearchEngine::default(), &[]).is_empty());
    }

    #[test]
    fn plain_text_offers_only_a_search() {
        let items = build("gatos", SearchEngine::default(), &[]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, Kind::Search);
        assert_eq!(items[0].url, "https://duckduckgo.com/?q=gatos");
    }

    #[test]
    fn address_offers_navigate_first_then_search() {
        let items = build("example.com", SearchEngine::default(), &[]);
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
        let items = build("git", SearchEngine::default(), &tabs);
        let tab_items: Vec<_> = items.iter().filter(|s| s.kind == Kind::Tab).collect();
        assert_eq!(tab_items.len(), 1);
        assert_eq!(tab_items[0].title, "GitHub");
        assert_eq!(tab_items[0].tab_id, Some(tabs[0].id));
    }

    #[test]
    fn blank_new_tabs_are_not_suggested() {
        let tabs = tabs_with(&[("", "")]);
        let items = build("x", SearchEngine::default(), &tabs);
        assert!(items.iter().all(|s| s.kind != Kind::Tab));
    }

    #[test]
    fn tab_suggestions_are_capped() {
        let entries: Vec<_> = (0..10)
            .map(|i| (format!("https://site{i}.com/"), "Site".to_owned()))
            .collect();
        let refs: Vec<_> = entries
            .iter()
            .map(|(u, t)| (u.as_str(), t.as_str()))
            .collect();
        let items = build("site", SearchEngine::default(), &tabs_with(&refs));
        assert_eq!(
            items.iter().filter(|s| s.kind == Kind::Tab).count(),
            MAX_TABS
        );
    }

    #[test]
    fn matching_ignores_case() {
        let tabs = tabs_with(&[("https://github.com/", "GitHub")]);
        let items = build("GITHUB", SearchEngine::default(), &tabs);
        assert!(items.iter().any(|s| s.kind == Kind::Tab));
    }
}
