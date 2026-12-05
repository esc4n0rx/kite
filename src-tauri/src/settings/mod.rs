//! Preferências de aparência: tema, cor de destaque e barra de favoritos. A UI aplica o tema e a
//! cor no CSS; aqui ficam a persistência, o tema da janela (que o WebView2 repassa às páginas como
//! `prefers-color-scheme`) e o espaço reservado à barra de favoritos.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, Theme};

use crate::nav::SHELL_LABEL;
use crate::omnibox::popup::OVERLAY_LABEL;
use crate::storage::{Db, settings};

/// Evento com a aparência nova.
pub const CHANGED_EVENT: &str = "appearance-changed";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeChoice {
    fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    fn from_id(id: &str) -> Self {
        match id {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }

    pub fn window_theme(self) -> Option<Theme> {
        match self {
            Self::System => None,
            Self::Light => Some(Theme::Light),
            Self::Dark => Some(Theme::Dark),
        }
    }
}

/// Cores de destaque: (id, cor no tema escuro, cor no claro). `""` = o padrão invertido do Kite.
/// Espelham os blocos `[data-accent]` de `src/app.css`.
pub const ACCENTS: &[(&str, &str, &str)] = &[
    ("blue", "#4c9dff", "#0062cc"),
    ("purple", "#b794f6", "#7c4dcc"),
    ("pink", "#ff7ab6", "#c2255c"),
    ("orange", "#ffa94d", "#a8530a"),
    ("green", "#4cd07d", "#1b7a3a"),
];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Appearance {
    pub theme: ThemeChoice,
    pub accent: String,
    pub bookmarks_bar: bool,
}

fn known_accent(id: &str) -> String {
    ACCENTS
        .iter()
        .find(|(name, ..)| *name == id)
        .map_or_else(String::new, |(name, ..)| (*name).to_owned())
}

#[derive(Default)]
pub struct AppearanceState(Mutex<Appearance>);

impl AppearanceState {
    pub fn load(db: &Db) -> Self {
        let appearance = db
            .with(|c| {
                Ok(Appearance {
                    theme: settings::get(c, settings::THEME)?
                        .map(|v| ThemeChoice::from_id(&v))
                        .unwrap_or_default(),
                    accent: known_accent(&settings::get(c, settings::ACCENT)?.unwrap_or_default()),
                    bookmarks_bar: settings::get_bool(c, settings::BOOKMARKS_BAR)?.unwrap_or(false),
                })
            })
            .unwrap_or_default();
        Self(Mutex::new(appearance))
    }

    pub fn get(&self) -> Appearance {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set(&self, value: Appearance) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = value;
    }
}

/// CSS que leva a cor de destaque às páginas internas (`kite://`), que não enxergam o `app.css`.
pub fn accent_css(accent: &str) -> Option<String> {
    let (_, dark, light) = ACCENTS.iter().find(|(name, ..)| *name == accent)?;
    Some(format!(
        "<style>:root{{--accent:{dark};--on-accent:#1a1a1c}}\
         @media (prefers-color-scheme: light){{:root{{--accent:{light};--on-accent:#fff}}}}</style>"
    ))
}

fn apply<R: Runtime>(app: &AppHandle<R>, value: Appearance) {
    let saved = app.state::<Db>().with(|c| {
        settings::set(c, settings::THEME, value.theme.id())?;
        settings::set(c, settings::ACCENT, &value.accent)?;
        settings::set_bool(c, settings::BOOKMARKS_BAR, value.bookmarks_bar)
    });
    if let Err(error) = saved {
        eprintln!("não consegui salvar a aparência: {error}");
    }
    let state = app.state::<AppearanceState>();
    let before = state.get();
    state.set(value.clone());
    if before.theme != value.theme {
        crate::window::apply_theme(app, value.theme);
    }
    if before.bookmarks_bar != value.bookmarks_bar {
        crate::window::view::relayout(app);
    }
    for label in [SHELL_LABEL, OVERLAY_LABEL] {
        let _ = app.emit_to(label, CHANGED_EVENT, value.clone());
    }
}

pub fn toggle_bookmarks_bar<R: Runtime>(app: &AppHandle<R>) {
    let mut value = app.state::<AppearanceState>().get();
    value.bookmarks_bar = !value.bookmarks_bar;
    apply(app, value);
}

#[tauri::command]
pub fn appearance<R: Runtime>(app: AppHandle<R>) -> Appearance {
    app.state::<AppearanceState>().get()
}

// Assíncrono: mexe no tema da janela e no tamanho das webviews (fora da thread da UI).
#[tauri::command]
pub async fn set_appearance<R: Runtime>(
    app: AppHandle<R>,
    theme: ThemeChoice,
    accent: String,
    bookmarks_bar: bool,
) {
    apply(
        &app,
        Appearance {
            theme,
            accent: known_accent(&accent),
            bookmarks_bar,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_ids_round_trip() {
        for theme in [ThemeChoice::System, ThemeChoice::Light, ThemeChoice::Dark] {
            assert_eq!(ThemeChoice::from_id(theme.id()), theme);
        }
        assert_eq!(ThemeChoice::from_id("?"), ThemeChoice::System);
    }

    #[test]
    fn unknown_accent_falls_back_to_default() {
        assert_eq!(known_accent("blue"), "blue");
        assert_eq!(known_accent("</style>"), "");
        assert!(accent_css("").is_none());
        assert!(accent_css("blue").unwrap().contains("#0062cc"));
    }

    #[test]
    fn app_css_declares_every_accent_with_the_same_colors() {
        let css = include_str!("../../../src/app.css");
        for (id, dark, light) in ACCENTS {
            assert!(css.contains(&format!("[data-accent=\"{id}\"]")), "{id}");
            assert!(css.contains(dark) && css.contains(light), "{id}");
        }
    }
}
