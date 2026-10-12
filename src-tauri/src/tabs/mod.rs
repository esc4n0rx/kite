//! Abas: uma webview por aba (`tab-{id}`), só a ativa visível.
//!
//! O modelo ([`model::Tabs`]) é a fonte da verdade e a UI recebe tudo por [`TABS_EVENT`]. Criar
//! webviews só funciona fora de comandos síncronos no Windows (`add_child` trava): os comandos
//! daqui são `async` e [`open_tab`] nunca deve ser chamado da thread principal fora do `setup`.
//!
//! Regra de ouro: **nunca segurar o lock do modelo enquanto se mexe numa webview** (as chamadas
//! esperam a thread principal, que pode estar num callback de evento esperando o mesmo lock).

pub mod model;
mod newtab;

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, Url, Webview, WebviewUrl};

use crate::nav::{self, NavError, SHELL_LABEL};
use crate::omnibox;
use crate::window;
use model::{Tab, TabId, Tabs};

pub use newtab::protocol as newtab_protocol;

/// Evento enviado à UI sempre que a lista de abas ou algo nelas muda.
pub const TABS_EVENT: &str = "tabs-changed";
/// Prefixo do label das webviews de aba.
pub const TAB_PREFIX: &str = "tab-";
/// Esquema da página de nova aba (servida por [`newtab::protocol`]).
pub const INTERNAL_SCHEME: &str = "kite";

/// Estado gerenciado pelo Tauri.
#[derive(Default)]
pub struct TabManager(Mutex<Tabs>);

impl TabManager {
    /// Ids na ordem de exibição (usado pelo autoteste).
    #[cfg(debug_assertions)]
    pub fn list_ids(&self) -> Vec<TabId> {
        self.lock().list().iter().map(|t| t.id).collect()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Tabs> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// O que a UI recebe: abas na ordem de exibição e qual está ativa.
#[derive(Debug, Clone, Serialize)]
pub struct TabsSnapshot {
    pub tabs: Vec<Tab>,
    pub active: Option<TabId>,
}

pub fn label(id: TabId) -> String {
    format!("{TAB_PREFIX}{id}")
}

/// `tab-7` → `7`.
pub fn id_from_label(label: &str) -> Option<TabId> {
    label.strip_prefix(TAB_PREFIX)?.parse().ok()
}

/// Cópia da lista de abas, na ordem de exibição.
pub fn list<R: Runtime>(app: &AppHandle<R>) -> Vec<Tab> {
    app.state::<TabManager>().lock().list().to_vec()
}

fn snapshot<R: Runtime>(app: &AppHandle<R>) -> TabsSnapshot {
    let tabs = app.state::<TabManager>();
    let guard = tabs.lock();
    TabsSnapshot {
        tabs: guard.list().to_vec(),
        active: guard.active(),
    }
}

fn emit<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.emit_to(SHELL_LABEL, TABS_EVENT, snapshot(app));
}

/// Altera uma aba e avisa a UI. Ignora abas que já não existem (eventos tardios).
pub fn update_tab<R: Runtime>(app: &AppHandle<R>, id: TabId, change: impl FnOnce(&mut Tab)) {
    let changed = app
        .state::<TabManager>()
        .lock()
        .update(id, change)
        .is_some();
    if changed {
        emit(app);
    }
}

/// Leitura de uma aba sem expor o lock.
pub fn read_tab<R: Runtime, T>(
    app: &AppHandle<R>,
    id: TabId,
    read: impl FnOnce(&Tab) -> T,
) -> Option<T> {
    app.state::<TabManager>().lock().get(id).map(read)
}

/// Webview da aba ativa.
pub fn active_webview<R: Runtime>(app: &AppHandle<R>) -> Result<(TabId, Webview<R>), NavError> {
    let id = app
        .state::<TabManager>()
        .lock()
        .active()
        .ok_or(NavError::NoContent)?;
    let webview = app.get_webview(&label(id)).ok_or(NavError::NoContent)?;
    Ok((id, webview))
}

/// Mostra só a webview da aba ativa. Idempotente: chamada depois de qualquer mudança.
fn sync_visibility<R: Runtime>(app: &AppHandle<R>) {
    let active = app.state::<TabManager>().lock().active();
    for (name, webview) in app.webviews() {
        let Some(id) = id_from_label(&name) else {
            continue;
        };
        let result = if Some(id) == active {
            webview.show()
        } else {
            webview.hide()
        };
        if let Err(error) = result {
            eprintln!("não consegui alternar a aba {id}: {error}");
        }
    }
}

pub fn focus_active<R: Runtime>(app: &AppHandle<R>) {
    if let Ok((_, webview)) = active_webview(app) {
        let _ = webview.set_focus();
    }
}

/// URL guardada para a página de nova aba: vazia, para o omnibox ficar limpo.
fn webview_url(url: &str) -> WebviewUrl {
    match url.parse::<Url>() {
        Ok(url) if !url.as_str().is_empty() => WebviewUrl::External(url),
        _ => WebviewUrl::CustomProtocol(newtab::url()),
    }
}

/// Cria uma aba (a ativa) com `url` (vazia = nova aba) e a sua webview.
///
/// Deve rodar no `setup` ou numa thread que não seja a principal (ver o topo do módulo).
pub fn open_tab<R: Runtime>(app: &AppHandle<R>, url: String) -> Result<TabId, NavError> {
    let id = app.state::<TabManager>().lock().open(url.clone());
    attach_webview(app, id, &url)?;
    Ok(id)
}

/// Cria a webview de uma aba que já está no modelo; se falhar, tira a aba do modelo.
fn attach_webview<R: Runtime>(app: &AppHandle<R>, id: TabId, url: &str) -> Result<(), NavError> {
    let built = (|| {
        let window = app
            .get_window(window::MAIN_LABEL)
            .ok_or(NavError::NoContent)?;
        let rect = window::current_content_rect(&window)?;
        nav::build_tab_webview(&window, id, webview_url(url), rect)?;
        Ok::<_, NavError>(())
    })();
    if built.is_err() {
        app.state::<TabManager>().lock().close(id);
    }
    sync_visibility(app);
    emit(app);
    built
}

/// Resolve o que o usuário digitou (vazio = página de nova aba).
fn resolve_input(input: Option<String>, engine: omnibox::SearchEngine) -> Result<String, NavError> {
    match input.as_deref().map(str::trim) {
        None | Some("") => Ok(String::new()),
        Some(text) => omnibox::resolve_with(text, engine)
            .map(|r| r.url.to_string())
            .ok_or(NavError::BadAddress),
    }
}

pub fn activate<R: Runtime>(app: &AppHandle<R>, id: TabId) {
    if app.state::<TabManager>().lock().activate(id) {
        sync_visibility(app);
        focus_active(app);
        emit(app);
    }
}

/// Fecha a aba e destrói a webview. Fechar a última encerra o app (como Chrome/Edge no Windows).
pub fn close<R: Runtime>(app: &AppHandle<R>, id: TabId) {
    let Some(closed) = app.state::<TabManager>().lock().close(id) else {
        return;
    };
    if let Some(webview) = app.get_webview(&label(id))
        && let Err(error) = webview.close()
    {
        eprintln!("não consegui fechar a webview da aba {id}: {error}");
    }
    if closed.empty {
        if let Some(window) = app.get_window(window::MAIN_LABEL) {
            let _ = window.close();
        }
        return;
    }
    sync_visibility(app);
    if closed.next_active.is_some() {
        focus_active(app);
    }
    emit(app);
}

/// Atalho de `Ctrl+T` e do botão "+".
pub fn open_blank<R: Runtime>(app: &AppHandle<R>) -> Result<TabId, NavError> {
    open_tab(app, String::new())
}

pub fn reopen<R: Runtime>(app: &AppHandle<R>) -> Result<(), NavError> {
    let Some((id, url)) = app.state::<TabManager>().lock().reopen() else {
        return Ok(());
    };
    attach_webview(app, id, &url)
}

pub fn cycle<R: Runtime>(app: &AppHandle<R>, delta: isize) {
    let next = app.state::<TabManager>().lock().cycle(delta);
    if let Some(id) = next {
        activate(app, id);
    }
}

pub fn activate_nth<R: Runtime>(app: &AppHandle<R>, n: usize) {
    let target = app.state::<TabManager>().lock().nth(n);
    if let Some(id) = target {
        activate(app, id);
    }
}

pub fn close_active<R: Runtime>(app: &AppHandle<R>) {
    let active = app.state::<TabManager>().lock().active();
    if let Some(id) = active {
        close(app, id);
    }
}

#[tauri::command]
pub fn tabs_state<R: Runtime>(app: AppHandle<R>) -> TabsSnapshot {
    snapshot(&app)
}

/// Nova aba; `input` vazio abre a página de nova aba, senão endereço/busca.
#[tauri::command]
pub async fn new_tab<R: Runtime>(
    app: AppHandle<R>,
    input: Option<String>,
) -> Result<TabId, NavError> {
    let engine = app.state::<omnibox::SearchEngineState>().get();
    open_tab(&app, resolve_input(input, engine)?)
}

#[tauri::command]
pub async fn close_tab<R: Runtime>(app: AppHandle<R>, id: TabId) {
    close(&app, id);
}

#[tauri::command]
pub async fn activate_tab<R: Runtime>(app: AppHandle<R>, id: TabId) {
    activate(&app, id);
}

#[tauri::command]
pub async fn move_tab<R: Runtime>(app: AppHandle<R>, id: TabId, to: usize) {
    if app.state::<TabManager>().lock().move_to(id, to) {
        emit(&app);
    }
}

#[tauri::command]
pub async fn duplicate_tab<R: Runtime>(app: AppHandle<R>, id: TabId) -> Result<(), NavError> {
    let Some(url) = read_tab(&app, id, |t| t.url.clone()) else {
        return Ok(());
    };
    open_tab(&app, url).map(|_| ())
}

#[tauri::command]
pub async fn reopen_closed_tab<R: Runtime>(app: AppHandle<R>) -> Result<(), NavError> {
    reopen(&app)
}

/// Só a webview da aba ativa (quadros intermediários de uma animação).
pub fn relayout_active<R: Runtime>(
    app: &AppHandle<R>,
    rect: window::layout::Rect,
) -> tauri::Result<()> {
    if let Ok((_, webview)) = active_webview(app) {
        webview.set_position(tauri::LogicalPosition::new(rect.x, rect.y))?;
        webview.set_size(tauri::LogicalSize::new(rect.width, rect.height))?;
    }
    Ok(())
}

/// Aplica a mudança de tamanho às webviews de todas as abas (as ocultas também, para a troca
/// ser instantânea e já no tamanho certo).
pub fn relayout_tabs<R: Runtime>(
    app: &AppHandle<R>,
    rect: window::layout::Rect,
) -> tauri::Result<()> {
    for (name, webview) in app.webviews() {
        if id_from_label(&name).is_some() {
            webview.set_position(tauri::LogicalPosition::new(rect.x, rect.y))?;
            webview.set_size(tauri::LogicalSize::new(rect.width, rect.height))?;
        }
    }
    Ok(())
}
