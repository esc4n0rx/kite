pub(crate) mod downloads;
mod favorites;
mod nav;
mod omnibox;
mod privacy;
#[cfg(any(debug_assertions, feature = "bench"))]
mod selftest;
mod settings;
mod shortcuts;
mod storage;
mod tabs;
mod updater;
mod wallpaper;
mod window;

use std::sync::OnceLock;
use std::time::Instant;

use tauri::Manager;

/// Início do processo (aproximado: entrada de `run`), para medir o startup.
static STARTED: OnceLock<Instant> = OnceLock::new();

/// Argumentos padrão do wry para o WebView2 (repetidos porque `additional_browser_args` os
/// substitui por inteiro).
#[cfg(any(debug_assertions, feature = "bench"))]
const DEFAULT_WEBVIEW_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection";

/// Flags extras do WebView2 para **experimentos de medição** (`KITE_WEBVIEW_ARGS`). Têm de ser
/// as mesmas em todas as webviews (elas dividem o mesmo ambiente). No produto final não há
/// leitura de variável: só flags medidas e escolhidas ficam fixas no código.
pub(crate) fn webview_args() -> Option<String> {
    #[cfg(any(debug_assertions, feature = "bench"))]
    {
        let extra = std::env::var("KITE_WEBVIEW_ARGS").ok()?;
        let extra = extra.trim();
        (!extra.is_empty()).then(|| format!("{DEFAULT_WEBVIEW_ARGS} {extra}"))
    }
    #[cfg(not(any(debug_assertions, feature = "bench")))]
    None
}

/// Aplica [`webview_args`] a um builder de webview.
pub(crate) fn with_webview_args<R: tauri::Runtime>(
    builder: tauri::webview::WebviewBuilder<R>,
) -> tauri::webview::WebviewBuilder<R> {
    match webview_args() {
        Some(args) => builder.additional_browser_args(&args),
        None => builder,
    }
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
