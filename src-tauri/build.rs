/// Comandos que a UI do Kite (webviews `shell` e `overlay`) pode chamar. Qualquer comando que
/// não esteja aqui e na capability `default` é negado a todas as webviews, em especial às
/// páginas web das abas. Ao registrar um comando novo em `lib.rs`, inclua-o aqui.
const COMMANDS: &[&str] = &[
    "window_chrome",
    "set_sidebar_collapsed",
    "sidebar_collapsed",
    "omnibox_update",
    "omnibox_accept",
    "omnibox_dismiss",
    "downloads_popover",
    "downloads_popover_fit",
    "omnibox_complete",
    "search_engines",
    "set_search_engine",
    "navigate",
    "go_back",
    "go_forward",
    "reload",
    "stop",
    "tabs_state",
    "new_tab",
    "new_private_tab",
    "close_tab",
    "activate_tab",
    "move_tab",
    "duplicate_tab",
    "reopen_closed_tab",
    "shell_ready",
    "downloads_list",
    "download_settings",
    "set_download_settings",
    "download_pause",
    "download_resume",
    "download_cancel",
    "download_open",
    "download_reveal",
    "download_remove",
    "downloads_clear_finished",
    "tab_timers",
    "set_tab_timers",
    "clear_browsing_data",
    "forget_visit",
    "top_sites",
    "wallpaper_info",
    "wallpaper_choose",
    "wallpaper_clear",
    "set_wallpaper_style",
    "bookmarks_bar",
    "bookmark_toggle",
    "bookmark_remove",
    "bookmark_open",
    "shortcut",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("falha no tauri-build");
}
