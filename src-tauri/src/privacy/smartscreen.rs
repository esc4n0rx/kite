//! Microsoft Defender SmartScreen (phishing, malware e downloads suspeitos), ligado por padrão.
//! O custo de privacidade (a Microsoft é consultada) é explicado na tela, e dá para desligar.

use tauri::{AppHandle, Manager, Runtime};

use crate::storage::{Db, settings};

pub fn enabled<R: Runtime>(app: &AppHandle<R>) -> bool {
    // Na dúvida (banco falhou), a proteção fica ligada.
    app.state::<Db>()
        .with(|c| settings::get_bool(c, settings::SMARTSCREEN))
        .ok()
        .flatten()
        .unwrap_or(true)
}

/// Liga ou desliga a checagem de reputação numa webview. Em runtimes antigos vale o padrão
/// (ligado).
#[cfg(windows)]
pub fn apply(core: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2, on: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings8;
    use windows_core::Interface;

    // SAFETY: chamado na thread da UI com `core` vivo.
    unsafe {
        if let Ok(settings) = core
            .Settings()
            .and_then(|s| s.cast::<ICoreWebView2Settings8>())
        {
            let _ = settings.SetIsReputationCheckingRequired(on);
        }
    }
}

/// Aplica a **todas** as webviews: o motor só desliga a checagem se nenhuma delas a pedir
/// (inclusive a interface e o overlay).
pub fn apply_to_all<R: Runtime>(app: &AppHandle<R>, on: bool) {
    #[cfg(windows)]
    for (_, webview) in app.webviews() {
        let result = webview.with_webview(move |platform| {
            // SAFETY: roda na thread da UI com o controller vivo.
            if let Ok(core) = unsafe { platform.controller().CoreWebView2() } {
                apply(&core, on);
            }
        });
        if let Err(error) = result {
            eprintln!("não consegui ajustar o SmartScreen: {error}");
        }
    }
    #[cfg(not(windows))]
    let _ = (app, on);
}

#[tauri::command]
pub fn smartscreen_enabled<R: Runtime>(app: AppHandle<R>) -> bool {
    enabled(&app)
}

#[tauri::command]
pub async fn set_smartscreen<R: Runtime>(app: AppHandle<R>, enabled: bool) -> Result<(), String> {
    app.state::<Db>()
        .with(|c| settings::set_bool(c, settings::SMARTSCREEN, enabled))
        .map_err(|e| e.to_string())?;
    apply_to_all(&app, enabled);
    Ok(())
}
