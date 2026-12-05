pub(crate) mod downloads;
mod favorites;
mod import;
mod nav;
mod omnibox;
mod onboarding;
mod popover;
mod privacy;
#[cfg(any(debug_assertions, feature = "bench"))]
mod selftest;
mod settings;
mod shortcuts;
mod storage;
mod tabs;
mod updater;
mod vault;
mod wallpaper;
mod window;

use std::sync::OnceLock;
use std::time::Instant;

use tauri::Manager;

/// Início do processo (aproximado: entrada de `run`), para medir o startup.
static STARTED: OnceLock<Instant> = OnceLock::new();

/// Argumentos do WebView2. O padrão do wry desliga também o SmartScreen
/// (`msSmartScreenProtection`); o Kite repete os outros dois e deixa a proteção contra phishing e
/// malware ligada (o usuário pode desligá-la em Configurações, ver [`privacy::smartscreen`]).
const WEBVIEW_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI";

/// Têm de ser os mesmos em todas as webviews (elas dividem o mesmo ambiente). Em builds de
/// medição, `KITE_WEBVIEW_ARGS` acrescenta flags para experimentos; no produto final não há
/// leitura de variável.
pub(crate) fn webview_args() -> String {
    #[cfg(any(debug_assertions, feature = "bench"))]
    if let Ok(extra) = std::env::var("KITE_WEBVIEW_ARGS")
        && !extra.trim().is_empty()
    {
        return format!("{WEBVIEW_ARGS} {}", extra.trim());
    }
    WEBVIEW_ARGS.to_owned()
}

/// Aplica [`webview_args`] a um builder de webview.
pub(crate) fn with_webview_args<R: tauri::Runtime>(
    builder: tauri::webview::WebviewBuilder<R>,
) -> tauri::webview::WebviewBuilder<R> {
    builder.additional_browser_args(&webview_args())
}

/// Marca uma fase do startup (só o harness de medição registra; no produto é um no-op).
pub(crate) fn startup_phase(name: &str) {
    #[cfg(any(debug_assertions, feature = "bench"))]
    if let Some(started) = STARTED.get() {
        selftest::note_phase(name, started.elapsed());
    }
    #[cfg(not(any(debug_assertions, feature = "bench")))]
    let _ = name;
}

/// A UI avisa depois do primeiro quadro pintado: "janela utilizável". Só o harness de medição
/// registra o tempo.
#[tauri::command]
fn shell_ready() {
    #[cfg(any(debug_assertions, feature = "bench"))]
    if let Some(started) = STARTED.get() {
        selftest::note_shell_ready(started.elapsed());
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = STARTED.set(Instant::now());
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Assíncrono: banco, diálogo de pasta e afins rodam fora da thread da UI.
        .register_asynchronous_uri_scheme_protocol(
            tabs::INTERNAL_SCHEME,
            |ctx, request, responder| {
                let app = ctx.app_handle().clone();
                tauri::async_runtime::spawn_blocking(move || {
                    responder.respond(tabs::internal_protocol(&app, request));
                });
            },
        )
        .setup(move |app| {
            storage::setup(app);
            downloads::setup(app);
            privacy::setup(app);
            vault::setup(app);
            startup_phase("banco aberto");
            app.manage(tabs::InternalToken::generate());
            window::setup(app)?;
            #[cfg(any(debug_assertions, feature = "bench"))]
            if std::env::var_os("KITE_SELFTEST").is_some() {
                if let Some(started) = STARTED.get() {
                    selftest::note_setup(started.elapsed());
                }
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
            omnibox::popup::downloads_popover,
            omnibox::popup::downloads_popover_fit,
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
            tabs::new_private_tab,
            tabs::close_tab,
            tabs::activate_tab,
            tabs::move_tab,
            tabs::duplicate_tab,
            tabs::reopen_closed_tab,
            shell_ready,
            downloads::downloads_list,
            downloads::download_settings,
            downloads::set_download_settings,
            downloads::download_pause,
            downloads::download_resume,
            downloads::download_cancel,
            downloads::download_open,
            downloads::download_reveal,
            downloads::download_remove,
            downloads::downloads_clear_finished,
            tabs::lifecycle::tab_timers,
            tabs::lifecycle::set_tab_timers,
            storage::clear_browsing_data,
            storage::forget_visit,
            storage::top_sites,
            wallpaper::wallpaper_info,
            wallpaper::wallpaper_choose,
            wallpaper::wallpaper_clear,
            wallpaper::set_wallpaper_style,
            favorites::bookmarks_bar,
            favorites::bookmark_toggle,
            favorites::bookmark_remove,
            favorites::bookmark_open,
            shortcuts::shortcut,
            updater::about,
            updater::update_check,
            updater::update_install,
            privacy::smartscreen::smartscreen_enabled,
            privacy::smartscreen::set_smartscreen,
            import::import_sources,
            import::import_browser,
            onboarding::onboarding_active,
            onboarding::onboarding_finish,
            vault::vault_status,
            vault::vault_create,
            vault::vault_unlock,
            vault::vault_lock,
            vault::vault_list,
            vault::vault_reveal,
            vault::vault_copy,
            vault::vault_save,
            vault::vault_delete,
            vault::vault_import_csv,
            vault::vault_remove_csv,
            shortcuts::run_action,
            shortcuts::shortcuts_list,
            shortcuts::set_shortcut,
            shortcuts::reset_shortcuts,
            settings::appearance,
            settings::set_appearance,
            window::view::view_state,
            omnibox::popup::overlay_dismiss,
            popover::menu::tab_menu,
            popover::menu::folder_menu,
            popover::menu::menu_pick,
            popover::palette::palette_search,
            popover::palette::palette_run,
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
