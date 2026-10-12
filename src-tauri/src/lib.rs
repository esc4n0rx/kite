mod downloads;
mod favorites;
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

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(debug_assertions)]
    let started = std::time::Instant::now();
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .register_uri_scheme_protocol(tabs::INTERNAL_SCHEME, |ctx, request| {
            tabs::internal_protocol(ctx.app_handle(), request)
        })
        .setup(move |app| {
            storage::setup(app);
            app.manage(tabs::InternalToken::generate());
            window::setup(app)?;
            #[cfg(debug_assertions)]
            if std::env::var_os("KITE_SELFTEST").is_some() {
                eprintln!("RESULT:setup concluído em {:?}", started.elapsed());
                selftest::run(app.handle().clone());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            window::window_chrome,
            window::set_sidebar_collapsed,
            window::sidebar_collapsed,
            omnibox::popup::omnibox_update,
            omnibox::popup::omnibox_accept,
            omnibox::popup::omnibox_dismiss,
            omnibox::popup::omnibox_complete,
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
            storage::clear_browsing_data,
            storage::forget_visit,
            favorites::bookmarks_bar,
            favorites::bookmark_toggle,
            favorites::bookmark_remove,
            favorites::bookmark_open,
            shortcuts::shortcut,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            // Esvazia a fila do escritor antes de o processo terminar.
            if matches!(event, tauri::RunEvent::Exit) {
                app.state::<storage::Writer>().flush();
            }
        });
}
