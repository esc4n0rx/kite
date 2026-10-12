//! Ganchos do WebView2 para downloads: `DownloadStarting` (decide o destino e registra),
//! progresso/estado por operação e os controles (pausar, retomar, cancelar).
//!
//! As operações do WebView2 são objetos COM presos à thread da UI: ficam num registro local da
//! thread (`OPERATIONS`) e os controles chegam até elas por `run_on_main_thread`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use tauri::{AppHandle, Manager, Runtime};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_ACCESS_DENIED as ACCESS_DENIED,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_BLOCKED_BY_POLICY as BLOCKED,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_MALICIOUS as MALICIOUS,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_NAME_TOO_LONG as NAME_TOO_LONG,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_NO_SPACE as NO_SPACE,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_TOO_LARGE as TOO_LARGE,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_DISCONNECTED as NET_DISCONNECTED,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_FAILED as NET_FAILED,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_SERVER_DOWN as SERVER_DOWN,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_TIMEOUT as NET_TIMEOUT,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_SERVER_FORBIDDEN as FORBIDDEN,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_SERVER_UNAUTHORIZED as UNAUTHORIZED,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED as USER_CANCELED,
    COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED as USER_PAUSED,
    COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED, COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS,
    COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED, ICoreWebView2DownloadOperation,
    ICoreWebView2DownloadStartingEventArgs,
};
use webview2_com::{BytesReceivedChangedEventHandler, StateChangedEventHandler, take_pwstr};
use windows_core::{HSTRING, PWSTR};

use super::model::{Download, DownloadId, DownloadState, sanitize_file_name};
use super::{Downloads, notice, persist, publish};
use crate::storage::{Db, downloads as store, now_ms};
use crate::tabs::model::TabId;

thread_local! {
    /// Operações vivas por id (só a thread da UI as toca).
    static OPERATIONS: RefCell<HashMap<DownloadId, ICoreWebView2DownloadOperation>> =
        RefCell::new(HashMap::new());
}

#[derive(Debug, Clone, Copy)]
pub enum Control {
    Pause,
    Resume,
    Cancel,
}

/// Pausa, retoma ou cancela um download (despachado para a thread da UI).
pub fn control<R: Runtime>(app: &AppHandle<R>, id: DownloadId, control: Control) {
    let result = app.run_on_main_thread(move || {
        OPERATIONS.with(|operations| {
            if let Some(operation) = operations.borrow().get(&id) {
                // SAFETY: estamos na thread da UI, dona do objeto COM.
                let outcome = unsafe {
                    match control {
                        Control::Pause => operation.Pause(),
                        Control::Resume => operation.Resume(),
                        Control::Cancel => operation.Cancel(),
                    }
                };
                if let Err(error) = outcome {
                    eprintln!("não consegui {control:?} o download {id}: {error}");
                }
            }
        });
    });
    if let Err(error) = result {
        eprintln!("não consegui despachar {control:?}: {error}");
    }
}

/// Texto, em português, do motivo de uma interrupção que não foi pedida pelo usuário.
pub fn interrupt_text(reason: COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON) -> &'static str {
    let r = reason.0;
    if r == ACCESS_DENIED.0 {
        "Sem permissão para gravar o arquivo"
    } else if r == NO_SPACE.0 {
        "Sem espaço em disco"
    } else if r == NAME_TOO_LONG.0 {
        "Nome de arquivo longo demais"
    } else if r == TOO_LARGE.0 {
        "Arquivo grande demais para o disco"
    } else if r == BLOCKED.0 || r == MALICIOUS.0 {
        "Bloqueado por segurança"
    } else if r == NET_DISCONNECTED.0 || r == NET_FAILED.0 {
        "Falha de rede"
    } else if r == NET_TIMEOUT.0 {
        "A conexão demorou demais"
    } else if r == SERVER_DOWN.0 {
        "Servidor indisponível"
    } else if r == FORBIDDEN.0 || r == UNAUTHORIZED.0 {
        "O servidor negou o acesso"
    } else {
        "Falha no download"
    }
}

fn read_text(read: impl FnOnce(*mut PWSTR) -> windows_core::Result<()>) -> String {
    let mut text = PWSTR::null();
    match read(&mut text) {
        Ok(()) => take_pwstr(text),
        Err(_) => String::new(),
    }
}

/// Tamanho informado pelo servidor (`None` se desconhecido: o WebView2 devolve 0 ou -1).
fn total_of(operation: &ICoreWebView2DownloadOperation) -> Option<u64> {
    let mut total = 0i64;
    // SAFETY: ponteiro para local válido durante a chamada.
    unsafe { operation.TotalBytesToReceive(&mut total) }.ok()?;
    u64::try_from(total).ok().filter(|&t| t > 0)
}

fn received_of(operation: &ICoreWebView2DownloadOperation) -> u64 {
    let mut received = 0i64;
    // SAFETY: ponteiro para local válido durante a chamada.
    let _ = unsafe { operation.BytesReceived(&mut received) };
    u64::try_from(received).unwrap_or(0)
}

/// Um download vai começar na aba `tab`: escolhe o destino, registra e acompanha.
pub fn on_starting<R: Runtime>(
    app: &AppHandle<R>,
    tab: TabId,
    args: &ICoreWebView2DownloadStartingEventArgs,
) {
    // SAFETY: roda na thread da UI, dentro do evento, com `args` válido.
    unsafe {
        let Ok(operation) = args.DownloadOperation() else {
            return;
        };
        let url = read_text(|p| operation.Uri(p));
        let mime = read_text(|p| operation.MimeType(p));
        let suggested = PathBuf::from(read_text(|p| args.ResultFilePath(p)));
        let config = app.state::<super::DownloadSettings>().get();
        let manager = app.state::<Downloads>();

        // Quem escolhe o destino: o usuário (diálogo padrão do WebView2) ou o Kite.
        let path = if config.ask {
            suggested.clone()
        } else {
            let name = suggested
                .file_name()
                .and_then(|n| n.to_str())
                .map_or_else(|| "download".to_owned(), sanitize_file_name);
            let dir = config
                .dir
                .clone()
                .or_else(|| app.path().download_dir().ok())
                .or_else(|| suggested.parent().map(Path::to_path_buf))
                .unwrap_or_default();
            if let Err(error) = std::fs::create_dir_all(&dir) {
                eprintln!("não consegui criar a pasta de downloads {dir:?}: {error}");
            }
            let path = manager.reserve_unique(&dir, &name, &|p| p.exists());
            let _ = args.SetResultFilePath(&HSTRING::from(path.to_string_lossy().as_ref()));
            // Handled: o Kite mostra o progresso; o WebView2 não abre a janelinha dele.
            let _ = args.SetHandled(true);
            path
        };

        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("download")
            .to_owned();
        let mut download = Download {
            id: 0,
            url,
            file_name,
            path: path.to_string_lossy().into_owned(),
            total: total_of(&operation),
            received: 0,
            state: DownloadState::InProgress,
            error: None,
            mime,
            started_at: now_ms(),
            finished_at: None,
            speed: 0,
            eta_secs: None,
            tab: Some(tab),
        };
        match app.state::<Db>().with(|c| store::insert(c, &download)) {
            Ok(id) => download.id = id,
            Err(error) => {
                eprintln!("não consegui registrar o download: {error}");
                return;
            }
        }
        let id = download.id;
        let download_url = download.url.clone();
        manager.register(download);
        // A navegação que virou download não troca a página mostrada na aba.
        crate::tabs::update_tab(app, tab, |t| {
            t.undo_navigation(&download_url);
        });
        OPERATIONS.with(|operations| operations.borrow_mut().insert(id, operation.clone()));
        watch(app, id, &operation);
        publish(app);
    }
}

/// Liga os eventos de progresso e de estado de uma operação.
///
/// # Safety
/// Deve ser chamada na thread da UI, com `operation` viva.
unsafe fn watch<R: Runtime>(
    app: &AppHandle<R>,
    id: DownloadId,
    operation: &ICoreWebView2DownloadOperation,
) {
    let progress_app = app.clone();
    let progress = BytesReceivedChangedEventHandler::create(Box::new(move |sender, _| {
        if let Some(operation) = sender {
            let (received, total) = (received_of(&operation), total_of(&operation));
            let updated =
                progress_app
                    .state::<Downloads>()
                    .progress(id, received, total, Instant::now());
            if let Some((_, true)) = updated {
                publish(&progress_app);
            }
        }
        Ok(())
    }));
    let state_app = app.clone();
    let state = StateChangedEventHandler::create(Box::new(move |sender, _| {
        if let Some(operation) = sender {
            on_state_changed(&state_app, id, &operation);
        }
        Ok(())
    }));
    let mut token = 0i64;
    // SAFETY: garantido pelo contrato da função.
    unsafe {
        let _ = operation.add_BytesReceivedChanged(&progress, &mut token);
        let _ = operation.add_StateChanged(&state, &mut token);
    }
}

fn on_state_changed<R: Runtime>(
    app: &AppHandle<R>,
    id: DownloadId,
    operation: &ICoreWebView2DownloadOperation,
) {
    let manager = app.state::<Downloads>();
    let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
    let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON(0);
    // SAFETY: ponteiros para locais válidos; roda na thread da UI.
    unsafe {
        let _ = operation.State(&mut state);
        let _ = operation.InterruptReason(&mut reason);
    }
    // O destino pode ter mudado (diálogo do WebView2, renumeração).
    let path = read_text(|p| unsafe { operation.ResultFilePath(p) });
    if !path.is_empty() {
        manager.set_path(id, &path);
    }
    manager.progress(
        id,
        received_of(operation),
        total_of(operation),
        Instant::now(),
    );

    let (new_state, error) = if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
        (DownloadState::Completed, None)
    } else if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
        if reason.0 == USER_PAUSED.0 {
            (DownloadState::Paused, None)
        } else if reason.0 == USER_CANCELED.0 {
            (DownloadState::Cancelled, None)
        } else {
            (
                DownloadState::Failed,
                Some(interrupt_text(reason).to_owned()),
            )
        }
    } else {
        (DownloadState::InProgress, None)
    };
    let Some(download) = manager.set_state(id, new_state, error) else {
        return;
    };
    if new_state.is_final() {
        OPERATIONS.with(|operations| operations.borrow_mut().remove(&id));
        persist(app, &download);
        match new_state {
            DownloadState::Completed => {
                notice(app, &format!("Download concluído: {}", download.file_name));
            }
            DownloadState::Failed => {
                notice(app, &format!("Falha no download: {}", download.file_name))
            }
            _ => {}
        }
    }
    publish(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interruption_reasons_have_friendly_texts() {
        assert_eq!(interrupt_text(NO_SPACE), "Sem espaço em disco");
        assert_eq!(interrupt_text(NET_DISCONNECTED), "Falha de rede");
        assert_eq!(interrupt_text(NET_FAILED), "Falha de rede");
        assert_eq!(interrupt_text(FORBIDDEN), "O servidor negou o acesso");
        assert_eq!(interrupt_text(MALICIOUS), "Bloqueado por segurança");
        assert_eq!(
            interrupt_text(COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON(9_999)),
            "Falha no download"
        );
    }
}
