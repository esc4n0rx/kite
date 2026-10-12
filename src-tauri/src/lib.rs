mod downloads;
mod nav;
mod omnibox;
mod privacy;
#[cfg(debug_assertions)]
mod selftest;
mod settings;
mod shortcuts;
mod storage;
mod tabs;
mod updater;
mod window;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .register_uri_scheme_protocol(tabs::INTERNAL_SCHEME, |_, request| {
            tabs::newtab_protocol(request)
        })
        .setup(|app| {
            window::setup(app)?;
            #[cfg(debug_assertions)]
            if std::env::var_os("KITE_SELFTEST").is_some() {
                selftest::run(app.handle().clone());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            window::window_chrome,
            window::set_sidebar_collapsed,
            omnibox::popup::omnibox_update,
            omnibox::popup::omnibox_accept,
            omnibox::popup::omnibox_dismiss,
            omnibox::engine::search_engines,
            omnibox::engine::set_search_engine,
            nav::navigate,
            nav::go_back,
            nav::go_forward,
            nav::reload,
            nav::stop,
            tabs::tabs_state,
            tabs::new_tab,
            tabs::close_tab,
            tabs::activate_tab,
            tabs::move_tab,
            tabs::duplicate_tab,
            tabs::reopen_closed_tab,
            shortcuts::shortcut,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
