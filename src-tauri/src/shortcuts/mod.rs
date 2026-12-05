//! Sistema central de atalhos. A UI (`shell`) e o WebView2 (quando a página tem o foco) chegam
//! aqui com a mesma descrição da tecla; o [`Keymap`] (padrões + o que o usuário trocou) decide a
//! ação e [`run`] a executa. A command palette usa o mesmo catálogo de ações.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::favorites;
use crate::nav::{self, SHELL_LABEL};
use crate::storage::{Db, settings};
use crate::tabs;

/// Evento para a UI focar o omnibox.
pub const FOCUS_OMNIBOX_EVENT: &str = "focus-omnibox";
/// Evento para a UI recolher/expandir a barra lateral.
pub const TOGGLE_SIDEBAR_EVENT: &str = "toggle-sidebar";
/// Evento com a lista nova de atalhos.
pub const CHANGED_EVENT: &str = "shortcuts-changed";
/// Página de configurações (desenhada pelo shell).
pub const SETTINGS_URL: &str = "kite://settings";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    NewTab,
    NewPrivateTab,
    CloseTab,
    ReopenTab,
    NextTab,
    PreviousTab,
    /// `1..=9` (9 = última aba). Fixo: não entra no catálogo configurável.
    GoToTab(usize),
    FocusOmnibox,
    CommandPalette,
    Reload,
    GoBack,
    GoForward,
    ToggleBookmark,
    OpenHistory,
    OpenBookmarks,
    OpenDownloads,
    OpenPrivacy,
    OpenSettings,
    ToggleSidebar,
    ToggleBookmarksBar,
    FocusMode,
    Fullscreen,
}

/// Uma ação do catálogo: identificador estável (vai para o banco), nome e atalho padrão.
pub struct Entry {
    pub action: Action,
    pub id: &'static str,
    pub label: &'static str,
    pub default: &'static str,
}

const fn entry(
    action: Action,
    id: &'static str,
    label: &'static str,
    default: &'static str,
) -> Entry {
    Entry {
        action,
        id,
        label,
        default,
    }
}

#[rustfmt::skip]
pub const CATALOG: &[Entry] = &[
    entry(Action::CommandPalette, "palette", "Paleta de comandos", "ctrl+k"),
    entry(Action::NewTab, "new-tab", "Nova aba", "ctrl+t"),
    entry(Action::NewPrivateTab, "new-private-tab", "Nova aba privada", "ctrl+shift+n"),
    entry(Action::CloseTab, "close-tab", "Fechar aba", "ctrl+w"),
    entry(Action::ReopenTab, "reopen-tab", "Reabrir aba fechada", "ctrl+shift+t"),
    entry(Action::NextTab, "next-tab", "Próxima aba", "ctrl+tab"),
    entry(Action::PreviousTab, "previous-tab", "Aba anterior", "ctrl+shift+tab"),
    entry(Action::FocusOmnibox, "focus-omnibox", "Focar o endereço", "ctrl+l"),
    entry(Action::Reload, "reload", "Recarregar a página", "ctrl+r"),
    entry(Action::GoBack, "back", "Voltar", "alt+left"),
    entry(Action::GoForward, "forward", "Avançar", "alt+right"),
    entry(Action::ToggleBookmark, "toggle-bookmark", "Adicionar ou remover favorito", "ctrl+d"),
    entry(Action::OpenHistory, "history", "Abrir histórico", "ctrl+h"),
    entry(Action::OpenBookmarks, "bookmarks", "Gerenciar favoritos", "ctrl+shift+o"),
    entry(Action::OpenDownloads, "downloads", "Abrir downloads", "ctrl+j"),
    entry(Action::OpenPrivacy, "privacy", "Privacidade e segurança", "ctrl+shift+p"),
    entry(Action::OpenSettings, "settings", "Configurações", "ctrl+,"),
    entry(Action::ToggleSidebar, "sidebar", "Recolher ou fixar a barra lateral", "ctrl+shift+l"),
    entry(Action::ToggleBookmarksBar, "bookmarks-bar", "Mostrar ou esconder a barra de favoritos", "ctrl+shift+b"),
    entry(Action::FocusMode, "focus-mode", "Modo foco", "ctrl+shift+f"),
    entry(Action::Fullscreen, "fullscreen", "Tela cheia", "f11"),
];

/// Combinações da edição de texto, do sistema e as fixas das abas: não podem ser remapeadas.
const RESERVED: &[&str] = &[
    "ctrl+a", "ctrl+c", "ctrl+v", "ctrl+x", "ctrl+z", "ctrl+y", "alt+f4", "alt+tab", "ctrl+1",
    "ctrl+2", "ctrl+3", "ctrl+4", "ctrl+5", "ctrl+6", "ctrl+7", "ctrl+8", "ctrl+9",
];

/// Texto canônico de uma combinação, na ordem ctrl, alt, shift (`ctrl+shift+t`).
pub fn combo(ctrl: bool, shift: bool, alt: bool, key: &str) -> String {
    let mut out = String::new();
    for (on, name) in [(ctrl, "ctrl+"), (alt, "alt+"), (shift, "shift+")] {
        if on {
            out.push_str(name);
        }
    }
    out.push_str(&key.to_lowercase());
    out
}

fn is_function_key(key: &str) -> bool {
    key.strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=12).contains(&n))
}

/// A combinação serve como atalho? Precisa de Ctrl ou Alt (ou ser F1–F12) e não ser reservada.
pub fn validate(combo: &str) -> Result<(), String> {
    let key = combo.rsplit('+').next().unwrap_or_default();
    let has_modifier = combo.starts_with("ctrl+") || combo.starts_with("alt+");
    if key.is_empty() || (!has_modifier && !is_function_key(key)) {
        return Err("Use Ctrl ou Alt junto de uma tecla, ou uma tecla F1–F12".to_owned());
    }
    if RESERVED.contains(&combo) {
        return Err("Essa combinação é reservada pelo sistema ou pela edição de texto".to_owned());
    }
    Ok(())
}

/// Atalhos em vigor: os padrões, com o que o usuário trocou por cima.
#[derive(Debug, Default, Clone)]
pub struct Keymap {
    /// id → combinação (`""` = sem atalho).
    overrides: HashMap<String, String>,
}

impl Keymap {
    /// Lê o formato salvo no banco: uma linha `id=combinação` por troca.
    pub fn parse(saved: &str) -> Self {
        let overrides = saved
            .lines()
            .filter_map(|line| line.split_once('='))
            .filter(|(id, value)| {
                CATALOG.iter().any(|e| e.id == *id) && (value.is_empty() || validate(value).is_ok())
            })
            .map(|(id, value)| (id.to_owned(), value.to_owned()))
            .collect();
        Self { overrides }
    }

    pub fn serialize(&self) -> String {
        let mut lines: Vec<String> = self
            .overrides
            .iter()
            .map(|(id, value)| format!("{id}={value}"))
            .collect();
        lines.sort();
        lines.join("\n")
    }

    pub fn combo_of<'a>(&'a self, entry: &Entry) -> &'a str {
        self.overrides
            .get(entry.id)
            .map_or(entry.default, String::as_str)
    }

    /// Troca o atalho de `id` (`None` = deixar sem atalho). Recusa combinação já usada.
    pub fn set(&mut self, id: &str, value: Option<&str>) -> Result<(), String> {
        let target = CATALOG
            .iter()
            .find(|e| e.id == id)
            .ok_or("Ação desconhecida")?;
        let value = value.unwrap_or_default().to_lowercase();
        if !value.is_empty() {
            validate(&value)?;
            if let Some(other) = CATALOG
                .iter()
                .find(|e| e.id != id && self.combo_of(e) == value)
            {
                return Err(format!("Já usada em “{}”", other.label));
            }
        }
        if value == target.default {
            self.overrides.remove(id);
        } else {
            self.overrides.insert(id.to_owned(), value);
        }
        Ok(())
    }

    pub fn resolve(&self, ctrl: bool, shift: bool, alt: bool, key: &str) -> Option<Action> {
        if ctrl
            && !shift
            && !alt
            && let Some(n) = key.parse::<usize>().ok().filter(|n| (1..=9).contains(n))
        {
            return Some(Action::GoToTab(n));
        }
        let pressed = combo(ctrl, shift, alt, key);
        CATALOG
            .iter()
            .find(|e| self.combo_of(e) == pressed)
            .map(|e| e.action)
    }
}

/// Estado gerenciado: o mapa em vigor.
#[derive(Default)]
pub struct KeymapState(Mutex<Keymap>);

impl KeymapState {
    pub fn load(db: &Db) -> Self {
        let saved = db
            .with(|c| settings::get(c, settings::SHORTCUTS))
            .ok()
            .flatten()
            .unwrap_or_default();
        Self(Mutex::new(Keymap::parse(&saved)))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Keymap> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn resolve(&self, ctrl: bool, shift: bool, alt: bool, key: &str) -> Option<Action> {
        self.lock().resolve(ctrl, shift, alt, key)
    }

    pub fn infos(&self) -> Vec<ShortcutInfo> {
        let map = self.lock();
        CATALOG
            .iter()
            .map(|e| ShortcutInfo {
                id: e.id,
                label: e.label,
                combo: map.combo_of(e).to_owned(),
                default: e.default,
            })
            .collect()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ShortcutInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub combo: String,
    pub default: &'static str,
}

/// Executa fora da thread atual: criar webview na thread principal trava no Windows.
pub fn run<R: Runtime>(app: &AppHandle<R>, action: Action) {
    if crate::onboarding::active(app) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move { perform(&app, action) });
}

fn perform<R: Runtime>(app: &AppHandle<R>, action: Action) {
    let to_shell = |event: &str| {
        let _ = app.emit_to(SHELL_LABEL, event, ());
    };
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
        Action::Reload => nav::reload(app.clone()),
        Action::GoBack => nav::go_back(app.clone()),
        Action::GoForward => nav::go_forward(app.clone()),
        Action::ToggleBookmark => favorites::toggle_active(app).map(|_| ()),
        Action::OpenHistory => tabs::open_or_focus(app, "kite://history"),
        Action::OpenBookmarks => tabs::open_or_focus(app, "kite://bookmarks"),
        Action::OpenDownloads => tabs::open_or_focus(app, "kite://downloads"),
        Action::OpenPrivacy => tabs::open_or_focus(app, "kite://privacy"),
        Action::OpenSettings => tabs::open_or_focus(app, SETTINGS_URL),
        Action::CommandPalette => crate::popover::palette::open(app),
        Action::FocusOmnibox => {
            // Com o chrome escondido o campo não está na tela: sai do modo antes de focá-lo.
            crate::window::view::show_chrome(app);
            if let Some(shell) = app.get_webview(SHELL_LABEL) {
                let _ = shell.set_focus();
            }
            to_shell(FOCUS_OMNIBOX_EVENT);
            Ok(())
        }
        Action::ToggleSidebar => {
            to_shell(TOGGLE_SIDEBAR_EVENT);
            Ok(())
        }
        Action::ToggleBookmarksBar => {
            crate::settings::toggle_bookmarks_bar(app);
            Ok(())
        }
        Action::FocusMode => {
            crate::window::view::toggle_focus_mode(app);
            Ok(())
        }
        Action::Fullscreen => {
            crate::window::view::toggle_fullscreen(app);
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
    let action = app
        .state::<KeymapState>()
        .resolve(ctrl, shift, alt, &key.to_lowercase());
    if let Some(action) = action {
        run(&app, action);
    }
}

/// Executa uma ação do catálogo pelo identificador (botões da UI).
#[tauri::command]
pub fn run_action<R: Runtime>(app: AppHandle<R>, id: String) {
    if let Some(entry) = CATALOG.iter().find(|e| e.id == id) {
        run(&app, entry.action);
    }
}

#[tauri::command]
pub fn shortcuts_list(state: State<'_, KeymapState>) -> Vec<ShortcutInfo> {
    state.infos()
}

fn persist<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<KeymapState>();
    let saved = state.lock().serialize();
    if let Err(error) = app
        .state::<Db>()
        .with(|c| settings::set(c, settings::SHORTCUTS, &saved))
    {
        eprintln!("não consegui salvar os atalhos: {error}");
    }
    let _ = app.emit_to(SHELL_LABEL, CHANGED_EVENT, state.infos());
}

#[tauri::command]
pub fn set_shortcut<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    combo: Option<String>,
) -> Result<(), String> {
    app.state::<KeymapState>()
        .lock()
        .set(&id, combo.as_deref())?;
    persist(&app);
    Ok(())
}

#[tauri::command]
pub fn reset_shortcuts<R: Runtime>(app: AppHandle<R>) {
    *app.state::<KeymapState>().lock() = Keymap::default();
    persist(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pressed(ctrl: bool, shift: bool, alt: bool, key: &str) -> Option<Action> {
        Keymap::default().resolve(ctrl, shift, alt, key)
    }

    #[test]
    fn default_shortcuts() {
        assert_eq!(pressed(true, false, false, "t"), Some(Action::NewTab));
        assert_eq!(pressed(true, true, false, "t"), Some(Action::ReopenTab));
        assert_eq!(pressed(true, true, false, "tab"), Some(Action::PreviousTab));
        assert_eq!(pressed(true, false, false, "l"), Some(Action::FocusOmnibox));
        assert_eq!(
            pressed(true, false, false, "k"),
            Some(Action::CommandPalette)
        );
        assert_eq!(
            pressed(false, false, false, "f11"),
            Some(Action::Fullscreen)
        );
        assert_eq!(pressed(false, false, true, "left"), Some(Action::GoBack));
        assert_eq!(pressed(true, false, false, "9"), Some(Action::GoToTab(9)));
        assert_eq!(pressed(true, false, false, "0"), None);
        assert_eq!(pressed(false, false, false, "t"), None);
        assert_eq!(pressed(true, false, true, "t"), None);
    }

    #[test]
    fn every_default_is_valid_and_unique() {
        for (i, a) in CATALOG.iter().enumerate() {
            validate(a.default).unwrap_or_else(|e| panic!("{}: {e}", a.id));
            for b in &CATALOG[i + 1..] {
                assert_ne!(a.default, b.default, "{} e {}", a.id, b.id);
                assert_ne!(a.id, b.id);
            }
        }
    }

    #[test]
    fn combo_order_matches_the_catalog() {
        assert_eq!(combo(true, true, false, "T"), "ctrl+shift+t");
        assert_eq!(combo(true, false, true, "x"), "ctrl+alt+x");
    }

    #[test]
    fn remap_frees_the_old_combo_and_rejects_conflicts() {
        let mut map = Keymap::default();
        assert!(map.set("new-tab", Some("ctrl+w")).is_err(), "em uso");
        assert!(map.set("new-tab", Some("ctrl+c")).is_err(), "reservada");
        assert!(map.set("new-tab", Some("t")).is_err(), "sem modificador");
        map.set("new-tab", Some("ctrl+e")).unwrap();
        assert_eq!(map.resolve(true, false, false, "e"), Some(Action::NewTab));
        assert_eq!(map.resolve(true, false, false, "t"), None);
        map.set("new-tab", None).unwrap();
        assert_eq!(map.resolve(true, false, false, "e"), None);
    }

    #[test]
    fn saved_form_round_trips_and_ignores_garbage() {
        let mut map = Keymap::default();
        map.set("reload", Some("f5")).unwrap();
        map.set("history", None).unwrap();
        let again = Keymap::parse(&map.serialize());
        assert_eq!(
            again.resolve(false, false, false, "f5"),
            Some(Action::Reload)
        );
        assert_eq!(again.resolve(true, false, false, "h"), None);
        let junk = Keymap::parse("x=ctrl+t\nnew-tab=q\n???");
        assert_eq!(junk.resolve(true, false, false, "t"), Some(Action::NewTab));
    }

    #[test]
    fn default_value_is_not_stored_as_override() {
        let mut map = Keymap::default();
        map.set("reload", Some("ctrl+r")).unwrap();
        assert_eq!(map.serialize(), "");
    }
}
