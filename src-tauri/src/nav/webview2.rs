//! Ganchos do WebView2 que o Tauri não expõe: histórico (voltar/avançar) e falhas de navegação.

use tauri::{AppHandle, Runtime, Webview};
use webview2_com::Microsoft::Web::WebView2::Win32::{COREWEBVIEW2_WEB_ERROR_STATUS, ICoreWebView2};
use webview2_com::{HistoryChangedEventHandler, NavigationCompletedEventHandler};
use windows_core::{BOOL, HSTRING};

use super::error_page::{self, ErrorKind};
use super::update;

/// Registra os eventos nativos na webview de conteúdo.
pub fn attach<R: Runtime>(webview: &Webview<R>, app: AppHandle<R>) {
    let result = webview.with_webview(move |platform| {
        // SAFETY: roda na thread da UI, com o controller vivo enquanto a webview existir; os
        // handlers só tocam no `ICoreWebView2` que recebem e em dados `Send` (`AppHandle`).
        unsafe {
            let Ok(core) = platform.controller().CoreWebView2() else {
                return;
            };

            let history_app = app.clone();
            let history = HistoryChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(core) = sender {
                    let (back, forward) = history_state(&core);
                    update(&history_app, |s| {
                        s.can_go_back = back;
                        s.can_go_forward = forward;
                    });
                }
                Ok(())
            }));
            let mut token = 0i64;
            let _ = core.add_HistoryChanged(&history, &mut token);

            let completed_app = app.clone();
            let completed =
                NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
                    let (Some(core), Some(args)) = (sender, args) else {
                        return Ok(());
                    };
                    let mut success = BOOL(1);
                    let mut status = COREWEBVIEW2_WEB_ERROR_STATUS(0);
                    if args.IsSuccess(&mut success).is_err() || success.as_bool() {
                        return Ok(());
                    }
                    let _ = args.WebErrorStatus(&mut status);
                    show_error(&completed_app, &core, ErrorKind::from_webview2(status.0));
                    Ok(())
                }));
            let _ = core.add_NavigationCompleted(&completed, &mut token);
        }
    });
    if let Err(error) = result {
        eprintln!("não consegui ligar os eventos do WebView2: {error}");
    }
}

/// (pode voltar, pode avançar) segundo o histórico nativo.
unsafe fn history_state(core: &ICoreWebView2) -> (bool, bool) {
    let (mut back, mut forward) = (BOOL(0), BOOL(0));
    // SAFETY: ponteiros para locais válidos durante a chamada.
    unsafe {
        let _ = core.CanGoBack(&mut back);
        let _ = core.CanGoForward(&mut forward);
    }
    (back.as_bool(), forward.as_bool())
}

/// Troca a página que falhou pela página de erro do Kite, mantendo o endereço na barra.
fn show_error<R: Runtime>(app: &AppHandle<R>, core: &ICoreWebView2, kind: ErrorKind) {
    if kind == ErrorKind::Canceled {
        return;
    }
    let url = update(app, |s| {
        s.error = Some(kind.text().0.to_owned());
        s.loading = false;
    })
    .url;
    let page = error_page::html(kind, &url);
    // SAFETY: `core` é válido neste callback; o HSTRING vive até o fim da chamada.
    unsafe {
        let _ = core.NavigateToString(&HSTRING::from(page));
    }
}
