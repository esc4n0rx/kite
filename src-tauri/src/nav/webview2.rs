//! Ganchos do WebView2 que o Tauri não expõe: histórico (voltar/avançar), falhas de navegação,
//! favicon e atalhos de teclado (a página tem o foco e não tem IPC).

use tauri::{AppHandle, Manager, Runtime, Webview};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, COREWEBVIEW2_WEB_ERROR_STATUS, ICoreWebView2,
    ICoreWebView2_3, ICoreWebView2_4, ICoreWebView2_8, ICoreWebView2_15,
    ICoreWebView2NavigationCompletedEventArgs2, ICoreWebView2Settings6,
};
use webview2_com::{
    AcceleratorKeyPressedEventHandler, ContainsFullScreenElementChangedEventHandler,
    DownloadStartingEventHandler, ExecuteScriptCompletedHandler, FaviconChangedEventHandler,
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
                    let http = ErrorKind::from_http(http_status);
                    let kind = http.unwrap_or_else(|| ErrorKind::from_webview2(status.0));
                    show_error(&completed_app, id, &core, kind, http.is_some());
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

            let fullscreen_app = app.clone();
            let fullscreen =
                ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(core) = sender {
                        let mut on = BOOL(0);
                        if core.ContainsFullScreenElement(&mut on).is_ok() {
                            crate::window::view::page_fullscreen(&fullscreen_app, id, on.as_bool());
                        }
                    }
                    Ok(())
                }));
            let _ = core.add_ContainsFullScreenElementChanged(&fullscreen, &mut token);

            // Voltar/avançar por gesto horizontal: recurso nativo do WebView2, deixado explícito.
            if let Ok(settings6) = core
                .Settings()
                .and_then(|s| s.cast::<ICoreWebView2Settings6>())
            {
                let _ = settings6.SetIsSwipeNavigationEnabled(true);
            }

            crate::popover::context_menu::attach(&core, &app, id);
            crate::privacy::smartscreen::apply(&core, crate::privacy::smartscreen::enabled(&app));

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
                let action = keys_app
                    .state::<shortcuts::KeymapState>()
                    .resolve(ctrl, shift, alt, &key);
                if let Some(action) = action {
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

/// Código de tecla virtual → nome usado pelos atalhos (o mesmo de `lib/shortcuts` na UI).
fn key_name(virtual_key: u32) -> Option<String> {
    let name = match virtual_key {
        0x09 => "tab",
        0x25 => "left",
        0x26 => "up",
        0x27 => "right",
        0x28 => "down",
        0x30..=0x39 | 0x41..=0x5A => {
            return char::from_u32(virtual_key).map(|c| c.to_ascii_lowercase().to_string());
        }
        0x70..=0x7B => return Some(format!("f{}", virtual_key - 0x6F)),
        0xBB => "=",
        0xBC => ",",
        0xBD => "-",
        0xBE => ".",
        _ => return None,
    };
    Some(name.to_owned())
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

/// O que está na tela depois da falha: um aviso de segurança do motor (`warning`, ex.:
/// SmartScreen), a página de erro de rede dele (`engine`) ou uma página comum (`page`).
const DOCUMENT_KIND: &str = "location.protocol !== 'chrome-error:' ? 'page' \
    : document.getElementById('main-frame-error') ? 'engine' : 'warning'";

/// A página do Kite pode entrar no lugar do que está na tela? Aviso de segurança nunca é
/// coberto, e numa resposta HTTP de erro a página enviada pelo site (verificação "não sou um
/// robô", 404 próprio...) fica. Resposta desconhecida do script também não cobre nada.
fn may_replace(document: &str, from_http: bool) -> bool {
    match document {
        "\"engine\"" => true,
        "\"page\"" => !from_http,
        _ => false,
    }
}

/// Mostra a página de erro do Kite, se couber (ver [`may_replace`]). Roda na thread da UI.
fn replace_with_error<R: Runtime>(
    app: &AppHandle<R>,
    id: TabId,
    core: &ICoreWebView2,
    kind: ErrorKind,
    from_http: bool,
) {
    let app = app.clone();
    let target = core.clone();
    let done = ExecuteScriptCompletedHandler::create(Box::new(move |result, document| {
        // O certificado inválido continua bloqueado pela tela do Kite.
        let replace =
            kind == ErrorKind::Certificate || (result.is_ok() && may_replace(&document, from_http));
        if replace {
            let page = mark_error(&app, id, kind);
            navigate_to_string(&target, &page);
        } else {
            tabs::update_tab(&app, id, |t| t.loading = false);
        }
        Ok(())
    }));
    // SAFETY: `core` é válido na thread da UI; o handler vive até a conclusão.
    let _ = unsafe { core.ExecuteScript(&HSTRING::from(DOCUMENT_KIND), &done) };
}

fn navigate_to_string(core: &ICoreWebView2, page: &str) {
    // SAFETY: `core` é válido neste callback; o HSTRING vive até o fim da chamada.
    unsafe {
        let _ = core.NavigateToString(&HSTRING::from(page));
    }
}

/// Troca a página que falhou pela página de erro do Kite, mantendo o endereço na barra.
///
/// Uma navegação que vira download é abortada pelo WebView2 e chega aqui como "conexão perdida"
/// (e o mesmo ao pausar ou cancelar o download). Isso não é página quebrada: esse tipo de erro
/// espera um instante, porque o aviso do download pode vir logo depois, e só é mostrado se
/// nenhum download começou ou parou nesta aba há pouco.
fn show_error<R: Runtime>(
    app: &AppHandle<R>,
    id: TabId,
    core: &ICoreWebView2,
    kind: ErrorKind,
    from_http: bool,
) {
    if kind == ErrorKind::Canceled {
        return;
    }
    if kind != ErrorKind::ConnectionLost {
        replace_with_error(app, id, core, kind, from_http);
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
        if let Some(webview) = app.get_webview(&tabs::label(id)) {
            let handle = app.clone();
            let _ = webview.with_webview(move |platform| {
                // SAFETY: roda na thread da UI com o controller vivo.
                if let Ok(core) = unsafe { platform.controller().CoreWebView2() } {
                    replace_with_error(&handle, id, &core, kind, from_http);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn security_warnings_are_never_covered() {
        for from_http in [true, false] {
            assert!(!may_replace("\"warning\"", from_http));
            assert!(!may_replace("null", from_http));
            assert!(may_replace("\"engine\"", from_http));
        }
        assert!(may_replace("\"page\"", false));
        assert!(!may_replace("\"page\"", true), "a página do site fica");
    }
}
