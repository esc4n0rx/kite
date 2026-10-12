//! Mecanismo de busca padrão. Guardado em memória; a T05/T11 persistem a escolha.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{State, Url};

use crate::storage::{Db, settings};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchEngine {
    #[default]
    DuckDuckGo,
    Google,
    Brave,
    Bing,
}

impl SearchEngine {
    pub const ALL: [SearchEngine; 4] = [
        SearchEngine::DuckDuckGo,
        SearchEngine::Google,
        SearchEngine::Brave,
        SearchEngine::Bing,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "duckduckgo",
            Self::Google => "google",
            Self::Brave => "brave",
            Self::Bing => "bing",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Google => "Google",
            Self::Brave => "Brave Search",
            Self::Bing => "Bing",
        }
    }

    fn base(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "https://duckduckgo.com/",
            Self::Google => "https://www.google.com/search",
            Self::Brave => "https://search.brave.com/search",
            Self::Bing => "https://www.bing.com/search",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.id() == id)
    }

    /// URL de busca por `query` (codificada).
    pub fn search_url(self, query: &str) -> Url {
        let mut url = Url::parse(self.base()).expect("URL fixa válida");
        url.query_pairs_mut().append_pair("q", query);
        url
    }
}

#[derive(Default)]
pub struct SearchEngineState(Mutex<SearchEngine>);

impl SearchEngineState {
    pub fn new(engine: SearchEngine) -> Self {
        Self(Mutex::new(engine))
    }

    pub fn get(&self) -> SearchEngine {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Serialize)]
pub struct EngineInfo {
    id: &'static str,
    name: &'static str,
    selected: bool,
}

/// Lista de mecanismos e o escolhido (a tela de configurações da T11 usa).
#[tauri::command]
pub fn search_engines(state: State<'_, SearchEngineState>) -> Vec<EngineInfo> {
    let current = state.get();
    SearchEngine::ALL
        .into_iter()
        .map(|e| EngineInfo {
            id: e.id(),
            name: e.name(),
            selected: e == current,
        })
        .collect()
}

#[tauri::command]
pub fn set_search_engine(
    state: State<'_, SearchEngineState>,
    db: State<'_, Db>,
    id: String,
) -> Result<(), String> {
    let engine =
        SearchEngine::from_id(&id).ok_or_else(|| format!("mecanismo desconhecido: {id}"))?;
    *state.0.lock().unwrap_or_else(|e| e.into_inner()) = engine;
    db.with(|c| settings::set(c, settings::SEARCH_ENGINE, engine.id()))
        .map_err(|e| e.to_string())
}
