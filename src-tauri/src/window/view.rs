//! Modos de tela: modo foco, tela cheia (F11) e tela cheia pedida pela página (vídeos). Nos três
//! o chrome (barra de título, lateral e de favoritos) some e a página ocupa a janela inteira.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use super::MAIN_LABEL;
use crate::nav::SHELL_LABEL;
use crate::tabs::{self, TabManager, model::TabId};

/// Evento para o shell esconder ou mostrar o chrome.
pub const VIEW_EVENT: &str = "view-changed";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct View {
    pub focus_mode: bool,
    pub fullscreen: bool,
    /// Aba cuja página pediu tela cheia.
    pub page: Option<TabId>,
}

impl View {
    pub fn chrome_hidden(&self, active: Option<TabId>) -> bool {
        self.focus_mode || self.window_fullscreen(active)
    }

    /// A tela cheia pedida por uma página só vale enquanto a aba dela está ativa.
    pub fn window_fullscreen(&self, active: Option<TabId>) -> bool {
        self.fullscreen || (self.page.is_some() && self.page == active)
    }
}

#[derive(Default)]
pub struct ViewState(Mutex<View>);

impl ViewState {
    pub fn get(&self) -> View {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn change(&self, change: impl FnOnce(&mut View)) {
        change(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()));
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ViewInfo {
    pub chrome_hidden: bool,
}

pub fn chrome_hidden<R: Runtime>(app: &AppHandle<R>) -> bool {
    let Some(view) = app.try_state::<ViewState>() else {
        return false;
    };
    let active = app.state::<tabs::TabManager>().active_tab();
    view.get().chrome_hidden(active)
}

/// Reposiciona as webviews.
pub fn relayout<R: Runtime>(app: &AppHandle<R>) {
    let Some(window) = app.get_window(MAIN_LABEL) else {
        return;
    };
    if let Err(error) = super::relayout(&window) {
        eprintln!("relayout falhou: {error}");
    }
}

/// Aplica o estado à janela e avisa o shell. Não chamar da thread da UI.
pub fn apply<R: Runtime>(app: &AppHandle<R>) {
    let Some(window) = app.get_window(MAIN_LABEL) else {
        return;
    };
    let active = app.state::<TabManager>().active_tab();
    let view = app.state::<ViewState>().get();
    let wanted = view.window_fullscreen(active);
    if window.is_fullscreen().unwrap_or(false) != wanted
        && let Err(error) = window.set_fullscreen(wanted)
    {
        eprintln!("não consegui alternar a tela cheia: {error}");
    }
    relayout(app);
    let info = ViewInfo {
        chrome_hidden: view.chrome_hidden(active),
    };
    let _ = app.emit_to(SHELL_LABEL, VIEW_EVENT, info);
}

pub fn toggle_focus_mode<R: Runtime>(app: &AppHandle<R>) {
    app.state::<ViewState>()
        .change(|v| v.focus_mode = !v.focus_mode);
    apply(app);
    tabs::focus_active(app);
}

pub fn toggle_fullscreen<R: Runtime>(app: &AppHandle<R>) {
    app.state::<ViewState>()
        .change(|v| v.fullscreen = !v.fullscreen);
    apply(app);
    tabs::focus_active(app);
}

/// Sai do modo foco e da tela cheia (para mostrar o omnibox).
pub fn show_chrome<R: Runtime>(app: &AppHandle<R>) {
    if chrome_hidden(app) {
        app.state::<ViewState>().change(|v| *v = View::default());
        apply(app);
    }
}

/// A página da aba `id` entrou ou saiu da tela cheia.
pub fn page_fullscreen<R: Runtime>(app: &AppHandle<R>, id: TabId, on: bool) {
    let app = app.clone();
    // Chega num callback da thread da UI; mexer na janela fica para fora dele.
    tauri::async_runtime::spawn(async move {
        app.state::<ViewState>().change(|v| {
            if on {
                v.page = Some(id);
            } else if v.page == Some(id) {
                v.page = None;
            }
        });
        apply(&app);
    });
}

#[tauri::command]
pub fn view_state<R: Runtime>(app: AppHandle<R>) -> ViewInfo {
    ViewInfo {
        chrome_hidden: chrome_hidden(&app),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_fullscreen_only_counts_for_the_active_tab() {
        let view = View {
            page: Some(2),
            ..View::default()
        };
        assert!(view.chrome_hidden(Some(2)) && view.window_fullscreen(Some(2)));
        assert!(!view.chrome_hidden(Some(1)) && !view.window_fullscreen(Some(1)));
    }

    #[test]
    fn focus_mode_hides_chrome_without_fullscreen() {
        let view = View {
            focus_mode: true,
            ..View::default()
        };
        assert!(view.chrome_hidden(None));
        assert!(!view.window_fullscreen(None));
    }
}
