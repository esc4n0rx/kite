//! Atalhos de teclado das abas. A UI (`shell`) e o WebView2 (quando a página tem o foco) chegam
//! aqui com a mesma descrição da tecla; [`resolve`] decide a ação e [`run`] a executa.

use tauri::{AppHandle, Emitter, Runtime};

use crate::favorites;
use crate::nav::SHELL_LABEL;
use crate::tabs;

/// Evento para a UI focar o omnibox.
pub const FOCUS_OMNIBOX_EVENT: &str = "focus-omnibox";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    NewTab,
    NewPrivateTab,
    CloseTab,
    ReopenTab,
    NextTab,
    PreviousTab,
    /// `1..=9` (9 = última aba).
    GoToTab(usize),
    FocusOmnibox,
    ToggleBookmark,
    OpenHistory,
    OpenBookmarks,
    OpenDownloads,
    OpenPrivacy,
}

/// `key` em minúsculas: letra, dígito ou `tab`.
pub fn resolve(ctrl: bool, shift: bool, alt: bool, key: &str) -> Option<Action> {
    if !ctrl || alt {
        return None;
    }
    match (key, shift) {
        ("t", false) => Some(Action::NewTab),
        ("t", true) => Some(Action::ReopenTab),
        ("n", true) => Some(Action::NewPrivateTab),
        ("w", false) => Some(Action::CloseTab),
        ("tab", false) => Some(Action::NextTab),
        ("tab", true) => Some(Action::PreviousTab),
        ("l" | "k", false) => Some(Action::FocusOmnibox),
        ("d", false) => Some(Action::ToggleBookmark),
        ("h", false) => Some(Action::OpenHistory),
        ("o", true) => Some(Action::OpenBookmarks),
        ("j", false) => Some(Action::OpenDownloads),
        ("p", true) => Some(Action::OpenPrivacy),
        (digit, false) => digit
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=9).contains(n))
            .map(Action::GoToTab),
        _ => None,
    }
}

/// Executa fora da thread atual: criar webview na thread principal trava no Windows.
pub fn run<R: Runtime>(app: &AppHandle<R>, action: Action) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move { perform(&app, action) });
}

fn perform<R: Runtime>(app: &AppHandle<R>, action: Action) {
    let result = match action {
        Action::NewTab => tabs::open_blank(app).map(|_| ()),
        Action::NewPrivateTab => tabs::open_private_tab(app, String::new()).map(|_| ()),
        Action::ReopenTab => tabs::reopen(app),
        Action::CloseTab => {
            tabs::close_active(app);
            Ok(())
        }
        Action::NextTab => {
            tabs::cycle(app, 1);
            Ok(())
        }
        Action::PreviousTab => {
            tabs::cycle(app, -1);
            Ok(())
        }
        Action::GoToTab(n) => {
            tabs::activate_nth(app, n);
            Ok(())
        }
        Action::ToggleBookmark => favorites::toggle_active(app).map(|_| ()),
        Action::OpenHistory => tabs::open_or_focus(app, "kite://history"),
        Action::OpenBookmarks => tabs::open_or_focus(app, "kite://bookmarks"),
        Action::OpenDownloads => tabs::open_or_focus(app, "kite://downloads"),
        Action::OpenPrivacy => tabs::open_or_focus(app, "kite://privacy"),
        Action::FocusOmnibox => {
            let _ = app.emit_to(SHELL_LABEL, FOCUS_OMNIBOX_EVENT, ());
            Ok(())
        }
    };
    if let Err(error) = result {
        eprintln!("atalho {action:?} falhou: {error}");
    }
}

/// A UI repassa as teclas que recebe quando é ela quem tem o foco.
#[tauri::command]
pub fn shortcut<R: Runtime>(app: AppHandle<R>, ctrl: bool, shift: bool, alt: bool, key: String) {
    if let Some(action) = resolve(ctrl, shift, alt, &key.to_lowercase()) {
        run(&app, action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_shortcuts() {
        assert_eq!(resolve(true, false, false, "t"), Some(Action::NewTab));
        assert_eq!(resolve(true, true, false, "t"), Some(Action::ReopenTab));
        assert_eq!(resolve(true, false, false, "w"), Some(Action::CloseTab));
        assert_eq!(resolve(true, false, false, "tab"), Some(Action::NextTab));
        assert_eq!(resolve(true, true, false, "tab"), Some(Action::PreviousTab));
        assert_eq!(resolve(true, false, false, "l"), Some(Action::FocusOmnibox));
        assert_eq!(resolve(true, false, false, "k"), Some(Action::FocusOmnibox));
    }

    #[test]
    fn bookmark_and_history_shortcuts() {
        assert_eq!(
            resolve(true, false, false, "d"),
            Some(Action::ToggleBookmark)
        );
        assert_eq!(resolve(true, false, false, "h"), Some(Action::OpenHistory));
        assert_eq!(resolve(true, true, false, "d"), None);
        assert_eq!(resolve(true, true, false, "o"), Some(Action::OpenBookmarks));
        assert_eq!(
            resolve(true, false, false, "j"),
            Some(Action::OpenDownloads)
        );
        assert_eq!(resolve(true, false, false, "o"), None);
    }

    #[test]
    fn digits_go_to_tabs() {
        assert_eq!(resolve(true, false, false, "1"), Some(Action::GoToTab(1)));
        assert_eq!(resolve(true, false, false, "9"), Some(Action::GoToTab(9)));
        assert_eq!(resolve(true, false, false, "0"), None);
    }

    #[test]
    fn needs_ctrl_and_no_alt() {
        assert_eq!(resolve(false, false, false, "t"), None);
        assert_eq!(resolve(true, false, true, "t"), None);
        assert_eq!(resolve(true, false, false, "x"), None);
    }
}
