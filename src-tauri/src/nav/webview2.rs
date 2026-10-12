//! Ganchos do WebView2 que o Tauri não expõe: histórico (voltar/avançar), falhas de navegação,
//! favicon e atalhos de teclado (a página tem o foco e não tem IPC).

use tauri::{AppHandle, Runtime, Webview};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_WEB_ERROR_STATUS, ICoreWebView2, ICoreWebView2_15,
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, FaviconChangedEventHandler, HistoryChangedEventHandler,
    NavigationCompletedEventHandler, take_pwstr,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows_core::{BOOL, HSTRING, Interface, PWSTR};

use super::error_page::{self, ErrorKind};
use crate::shortcuts;
use crate::tabs::{self, model::TabId};

/// Registra os eventos nativos na webview da aba `id`.
pub fn attach<R: Runtime>(webview: &Webview<R>, app: AppHandle<R>, id: TabId) {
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
                    tabs::update_tab(&history_app, id, |t| {
                        t.can_go_back = back;
                        t.can_go_forward = forward;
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
                    show_error(
                        &completed_app,
                        id,
                        &core,
                        ErrorKind::from_webview2(status.0),
                    );
                    Ok(())
                }));
            let _ = core.add_NavigationCompleted(&completed, &mut token);

            if let Ok(core15) = core.cast::<ICoreWebView2_15>() {
                let favicon_app = app.clone();
                let favicon = FaviconChangedEventHandler::create(Box::new(move |sender, _| {
                    let uri = sender
                        .and_then(|core| core.cast::<ICoreWebView2_15>().ok())
                        .and_then(|core| favicon_uri(&core));
                    tabs::update_tab(&favicon_app, id, |t| t.favicon = uri);
                    Ok(())
                }));
                let _ = core15.add_FaviconChanged(&favicon, &mut token);
            }

            let keys_app = app.clone();
            let keys = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let mut kind = Default::default();
                let mut virtual_key = 0u32;
                if args.KeyEventKind(&mut kind).is_err()
                    || args.VirtualKey(&mut virtual_key).is_err()
                {
                    return Ok(());
                }
                // Só pressionamentos (KEY_DOWN = 0, SYSTEM_KEY_DOWN = 2).
                if !matches!(kind.0, 0 | 2) {
                    return Ok(());
                }
                let Some(key) = key_name(virtual_key) else {
                    return Ok(());
                };
                let (ctrl, shift, alt) = (
                    key_down(VK_CONTROL.0),
                    key_down(VK_SHIFT.0),
                    key_down(VK_MENU.0),
                );
                if let Some(action) = shortcuts::resolve(ctrl, shift, alt, key) {
                    let _ = args.SetHandled(true);
                    shortcuts::run(&keys_app, action);
                }
                Ok(())
            }));
            let _ = platform
                .controller()
                .add_AcceleratorKeyPressed(&keys, &mut token);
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

/// URI do favicon da página, se houver.
unsafe fn favicon_uri(core: &ICoreWebView2_15) -> Option<String> {
    let mut uri = PWSTR::null();
    // SAFETY: ponteiro para local válido; `take_pwstr` libera a string alocada pelo WebView2.
    unsafe { core.FaviconUri(&mut uri).ok()? };
    let uri = take_pwstr(uri);
    (!uri.is_empty()).then_some(uri)
}

fn key_down(virtual_key: u16) -> bool {
    // SAFETY: consulta síncrona do estado de uma tecla, sem ponteiros.
    unsafe { GetKeyState(i32::from(virtual_key)) < 0 }
}

/// Código de tecla virtual → nome usado por [`shortcuts::resolve`].
fn key_name(virtual_key: u32) -> Option<&'static str> {
    Some(match virtual_key {
        0x09 => "tab",
        0x4B => "k",
        0x4C => "l",
        0x54 => "t",
        0x57 => "w",
        0x31 => "1",
        0x32 => "2",
        0x33 => "3",
        0x34 => "4",
        0x35 => "5",
        0x36 => "6",
        0x37 => "7",
        0x38 => "8",
        0x39 => "9",
        _ => return None,
    })
}

/// Troca a página que falhou pela página de erro do Kite, mantendo o endereço na barra.
fn show_error<R: Runtime>(app: &AppHandle<R>, id: TabId, core: &ICoreWebView2, kind: ErrorKind) {
    if kind == ErrorKind::Canceled {
        return;
    }
    tabs::update_tab(app, id, |t| {
        t.error = Some(kind.text().0.to_owned());
        t.loading = false;
    });
    let url = tabs::read_tab(app, id, |t| t.url.clone()).unwrap_or_default();
    let page = error_page::html(kind, &url);
    // SAFETY: `core` é válido neste callback; o HSTRING vive até o fim da chamada.
    unsafe {
        let _ = core.NavigateToString(&HSTRING::from(page));
    }
}
