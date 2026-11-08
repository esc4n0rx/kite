//! Ganchos do WebView2 que o Tauri não expõe: histórico (voltar/avançar), falhas de navegação,
//! favicon e atalhos de teclado (a página tem o foco e não tem IPC).

use tauri::{AppHandle, Manager, Runtime, Webview};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, COREWEBVIEW2_WEB_ERROR_STATUS, ICoreWebView2,
    ICoreWebView2_3, ICoreWebView2_4, ICoreWebView2_8, ICoreWebView2_15,
    ICoreWebView2NavigationCompletedEventArgs2,
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, DownloadStartingEventHandler, FaviconChangedEventHandler,
    GetFaviconCompletedHandler, HistoryChangedEventHandler, NavigationCompletedEventHandler,
    TrySuspendCompletedHandler,
};
use windows::Win32::System::Com::IStream;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows_core::{BOOL, HSTRING, Interface};

use super::error_page::{self, ErrorKind};
use crate::privacy::Privacy;
use crate::shortcuts;
use crate::storage::{Writer, favicons, history};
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
            crate::privacy::webview2::attach(&core, &app, id);
            let _ = core.add_HistoryChanged(&history, &mut token);

            let completed_app = app.clone();
            let completed =
                NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
                    let (Some(core), Some(args)) = (sender, args) else {
                        return Ok(());
                    };
                    tabs::update_tab(&completed_app, id, |t| t.loading = false);
                    let mut success = BOOL(1);
                    let mut status = COREWEBVIEW2_WEB_ERROR_STATUS(0);
                    if args.IsSuccess(&mut success).is_err() || success.as_bool() {
                        completed_app.state::<Privacy>().upgrade_succeeded(id);
                        return Ok(());
                    }
                    let _ = args.WebErrorStatus(&mut status);
                    let mut http_status = 0i32;
                    if let Ok(args2) = args.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
                        let _ = args2.HttpStatusCode(&mut http_status);
                    }
                    eprintln!(
                        "navegação falhou: aba {id}, código do WebView2 {}, HTTP {http_status}, endereço {}",
                        status.0,
                        tabs::read_tab(&completed_app, id, |t| t.url.clone()).unwrap_or_default()
                    );
                    // Upgrade para HTTPS que falhou: volta ao `http://` original.
                    if let Some(original) = failed_upgrade(&completed_app, id, &core) {
                        navigate_to(&core, &original);
                        return Ok(());
                    }
                    // Erro HTTP sem corpo chega como falha "desconhecida": o status explica melhor.
                    let kind = ErrorKind::from_http(http_status)
                        .unwrap_or_else(|| ErrorKind::from_webview2(status.0));
                    show_error(&completed_app, id, &core, kind);
                    Ok(())
                }));
            let _ = core.add_NavigationCompleted(&completed, &mut token);

            if let Ok(core15) = core.cast::<ICoreWebView2_15>() {
                let favicon_app = app.clone();
                let favicon = FaviconChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(core) = sender.and_then(|core| core.cast::<ICoreWebView2_15>().ok())
                    {
                        request_favicon(&favicon_app, id, &core);
                    }
                    Ok(())
                }));
                let _ = core15.add_FaviconChanged(&favicon, &mut token);
            }

            if let Ok(core4) = core.cast::<ICoreWebView2_4>() {
                let download_app = app.clone();
                let downloads = DownloadStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        crate::downloads::webview2::on_starting(&download_app, id, &args);
                    }
                    Ok(())
                }));
                let _ = core4.add_DownloadStarting(&downloads, &mut token);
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

/// A navegação que acabou de falhar era um upgrade `http` → `https`? Devolve o `http://` original.
unsafe fn failed_upgrade<R: Runtime>(
    app: &AppHandle<R>,
    id: TabId,
    core: &ICoreWebView2,
) -> Option<String> {
    let mut uri = windows_core::PWSTR::null();
    // SAFETY: ponteiro para local válido; `take_pwstr` libera a string do WebView2.
    let current = unsafe {
        core.Source(&mut uri).ok()?;
        webview2_com::take_pwstr(uri)
    };
    app.state::<Privacy>().downgrade_after_failure(id, &current)
}

fn navigate_to(core: &ICoreWebView2, url: &str) {
    // SAFETY: `core` é válido neste callback; o HSTRING vive até o fim da chamada.
    unsafe {
        let _ = core.Navigate(&HSTRING::from(url));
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

/// Pede o favicon em PNG; ao chegar, vai para a aba (como `data:` URI) e para o cache em disco.
unsafe fn request_favicon<R: Runtime>(app: &AppHandle<R>, id: TabId, core: &ICoreWebView2_15) {
    let app = app.clone();
    let done = GetFaviconCompletedHandler::create(Box::new(move |result, stream| {
        let bytes = result
            .ok()
            .and(stream)
            .and_then(|stream| unsafe { read_stream(&stream) })
            .filter(|bytes| !bytes.is_empty() && bytes.len() <= favicons::MAX_ENTRY_BYTES);
        let icon = bytes.map(|data| favicons::Favicon {
            mime: "image/png".to_owned(),
            data,
        });
        let uri = icon.as_ref().map(favicons::Favicon::data_uri);
        if let Some(icon) = icon
            && let Some(host) = tabs::read_tab(&app, id, |t| {
                (!t.private).then(|| history::host_key(&t.url))
            })
            .flatten()
            .flatten()
        {
            app.state::<Writer>().favicon(host, icon.mime, icon.data);
        }
        tabs::update_tab(&app, id, |t| t.favicon = uri);
        Ok(())
    }));
    // SAFETY: `core` é válido neste callback; o handler vive até a conclusão.
    let _ = unsafe { core.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &done) };
}

/// Lê o `IStream` inteiro (até um limite, para não alocar à toa com um ícone gigante).
unsafe fn read_stream(stream: &IStream) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let mut read = 0u32;
        // SAFETY: `chunk` e `read` são locais válidos durante a chamada.
        let hr = unsafe {
            stream.Read(
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                Some(&mut read),
            )
        };
        if hr.is_err() {
            return None;
        }
        if read == 0 {
            return Some(out);
        }
        out.extend_from_slice(&chunk[..read as usize]);
        if out.len() > favicons::MAX_ENTRY_BYTES {
            return None;
        }
    }
}

fn key_down(virtual_key: u16) -> bool {
    // SAFETY: consulta síncrona do estado de uma tecla, sem ponteiros.
    unsafe { GetKeyState(i32::from(virtual_key)) < 0 }
}

/// Código de tecla virtual → nome usado por [`shortcuts::resolve`].
fn key_name(virtual_key: u32) -> Option<&'static str> {
    Some(match virtual_key {
        0x09 => "tab",
        0x44 => "d",
        0x4E => "n",
        0x48 => "h",
        0x4A => "j",
        0x4B => "k",
        0x4F => "o",
        0x50 => "p",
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

/// Janela em que um download que começou ou parou nesta aba explica o erro de navegação.
const DOWNLOAD_GRACE_MS: i64 = 3_000;
/// Quanto esperar antes de mostrar uma "conexão perdida" (ver [`show_error`]).
const AMBIGUOUS_ERROR_DELAY: std::time::Duration = std::time::Duration::from_millis(400);

/// Atualiza o modelo da aba com o erro e devolve o HTML da página de erro do Kite.
fn mark_error<R: Runtime>(app: &AppHandle<R>, id: TabId, kind: ErrorKind) -> String {
    tabs::update_tab(app, id, |t| {
        t.error = Some(kind.text().0.to_owned());
        t.loading = false;
    });
    let url = tabs::read_tab(app, id, |t| t.url.clone()).unwrap_or_default();
    error_page::html(kind, &url)
}

/// Troca a página que falhou pela página de erro do Kite, mantendo o endereço na barra.
///
/// Uma navegação que vira download é abortada pelo WebView2 e chega aqui como "conexão perdida"
/// (e o mesmo ao pausar ou cancelar o download). Isso não é página quebrada: esse tipo de erro
/// espera um instante, porque o aviso do download pode vir logo depois, e só é mostrado se
/// nenhum download começou ou parou nesta aba há pouco.
fn show_error<R: Runtime>(app: &AppHandle<R>, id: TabId, core: &ICoreWebView2, kind: ErrorKind) {
    if kind == ErrorKind::Canceled {
        return;
    }
    if kind != ErrorKind::ConnectionLost {
        let page = mark_error(app, id, kind);
        // SAFETY: `core` é válido neste callback; o HSTRING vive até o fim da chamada.
        unsafe {
            let _ = core.NavigateToString(&HSTRING::from(page));
        }
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(AMBIGUOUS_ERROR_DELAY);
        let involved = app
            .state::<crate::downloads::Downloads>()
            .involved_recently(id, crate::storage::now_ms(), DOWNLOAD_GRACE_MS);
        if involved {
            tabs::update_tab(&app, id, |t| t.loading = false);
            return;
        }
        let page = mark_error(&app, id, kind);
        if let Some(webview) = app.get_webview(&tabs::label(id)) {
            let _ = webview.with_webview(move |platform| {
                // SAFETY: roda na thread da UI com o controller vivo.
                unsafe {
                    if let Ok(core) = platform.controller().CoreWebView2() {
                        let _ = core.NavigateToString(&HSTRING::from(page));
                    }
                }
            });
        }
    });
}

/// Congela a webview (`TrySuspend`). `done(true)` quando o WebView2 confirma; `done(false)` se
/// recusa (ex.: a webview está visível) ou se algo falha antes. Roda na thread da UI.
pub fn try_suspend<R: Runtime>(webview: &Webview<R>, done: impl FnOnce(bool) + Send + 'static) {
    use std::sync::{Arc, Mutex};

    // `done` pode ser chamado pelo handler ou, se o pedido nem partir, por aqui: só uma vez.
    let done = Arc::new(Mutex::new(Some(done)));
    let finish = move |ok: bool| {
        if let Some(done) = done.lock().ok().and_then(|mut slot| slot.take()) {
            done(ok);
        }
    };
    let result = webview.with_webview({
        let finish = finish.clone();
        move |platform| {
            // SAFETY: roda na thread da UI com o controller vivo; o handler só chama `finish`.
            unsafe {
                let Ok(core) = platform
                    .controller()
                    .CoreWebView2()
                    .and_then(|core| core.cast::<ICoreWebView2_3>())
                else {
                    finish(false);
                    return;
                };
                let on_done = finish.clone();
                let handler = TrySuspendCompletedHandler::create(Box::new(move |result, ok| {
                    on_done(result.is_ok() && ok);
                    Ok(())
                }));
                if core.TrySuspend(&handler).is_err() {
                    finish(false);
                }
            }
        }
    });
    if result.is_err() {
        finish(false);
    }
}

/// Descongela a webview (a webview também retoma sozinha ao ficar visível).
pub fn resume<R: Runtime>(webview: &Webview<R>) {
    let _ = webview.with_webview(|platform| {
        // SAFETY: roda na thread da UI com o controller vivo.
        unsafe {
            if let Ok(core) = platform
                .controller()
                .CoreWebView2()
                .and_then(|core| core.cast::<ICoreWebView2_3>())
            {
                let _ = core.Resume();
            }
        }
    });
}

/// A página está tocando áudio? Bloqueia até 500 ms pela resposta da thread da UI; na dúvida
/// (sem resposta) devolve `true`: melhor não congelar do que cortar um som.
pub fn is_playing_audio<R: Runtime>(webview: &Webview<R>) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    let sent = webview.with_webview(move |platform| {
        // SAFETY: roda na thread da UI com o controller vivo; ponteiro para local válido.
        let playing = unsafe {
            platform
                .controller()
                .CoreWebView2()
                .and_then(|core| core.cast::<ICoreWebView2_8>())
                .ok()
                .map(|core| {
                    let mut playing = BOOL(0);
                    let _ = core.IsDocumentPlayingAudio(&mut playing);
                    playing.as_bool()
                })
        };
        let _ = tx.send(playing.unwrap_or(false));
    });
    sent.is_err()
        || rx
            .recv_timeout(std::time::Duration::from_millis(500))
            .unwrap_or(true)
}
