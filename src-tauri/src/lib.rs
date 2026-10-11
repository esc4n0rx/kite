mod downloads;
mod nav;
mod omnibox;
mod privacy;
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
        .setup(|app| {
            window::setup(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            window::window_chrome,
            nav::navigate,
            nav::go_back,
            nav::go_forward,
            nav::reload,
            nav::stop,
            nav::nav_state,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
