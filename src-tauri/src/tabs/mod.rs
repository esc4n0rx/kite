//! Abas: uma webview por aba (`tab-{id}`), só a ativa visível.
//!
//! O modelo ([`model::Tabs`]) é a fonte da verdade e a UI recebe tudo por [`TABS_EVENT`]. Criar
//! webviews só funciona fora de comandos síncronos no Windows (`add_child` trava): os comandos
//! daqui são `async` e [`open_tab`] nunca deve ser chamado da thread principal fora do `setup`.
//!
//! Regra de ouro: **nunca segurar o lock do modelo enquanto se mexe numa webview** (as chamadas
//! esperam a thread principal, que pode estar num callback de evento esperando o mesmo lock).

mod bookmarks_api;
mod bookmarks_page;
mod downloads_api;
mod downloads_page;
mod history_api;
mod history_page;
mod internal_api;
mod internal_style;
pub mod lifecycle;
pub mod model;
mod newtab;
mod privacy_api;
mod privacy_page;
mod private_page;

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, Url, Webview, WebviewUrl};

use crate::nav::{self, NavError, SHELL_LABEL};
use crate::omnibox;
use crate::storage::{Db, Writer, favicons, history, now_ms, session, session::SessionTab};
use crate::window;
pub use internal_api::InternalToken;
pub use lifecycle::{load_timers, start_watcher};
use model::{RestoredTab, Tab, TabId, Tabs};

/// Atende o protocolo interno `kite://`: nova aba (estática), página de histórico e a API dela.
pub fn internal_protocol<R: Runtime>(
    app: &AppHandle<R>,
    request: tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let response = route(app, request);
    let accent = app
        .try_state::<crate::settings::AppearanceState>()
        .and_then(|state| crate::settings::accent_css(&state.get().accent));
    match accent {
        Some(style) => with_style(response, &style),
        None => response,
    }
}

/// Acrescenta `style` ao `<head>` das respostas HTML (as demais passam intactas).
fn with_style(
    response: tauri::http::Response<Vec<u8>>,
    style: &str,
) -> tauri::http::Response<Vec<u8>> {
    let html = response
        .headers()
        .get(tauri::http::header::CONTENT_TYPE)
        .is_some_and(|v| v.as_bytes().starts_with(b"text/html"));
    if !html {
        return response;
    }
    let (parts, body) = response.into_parts();
    let body = String::from_utf8_lossy(&body)
        .replacen("</head>", &format!("{style}</head>"), 1)
        .into_bytes();
    tauri::http::Response::from_parts(parts, body)
}

fn route<R: Runtime>(
    app: &AppHandle<R>,
    request: tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let token = app.state::<InternalToken>();
    let db = app.state::<Db>();
    if let Some(response) = history_api::handle(&db, token.as_str(), &request) {
        return response;
    }
    if let Some(response) = downloads_api::handle(app, token.as_str(), &request) {
        return response;
    }
    if request.uri().path() == crate::wallpaper::PATH {
        return crate::wallpaper::respond(app, &request);
    }
    if let Some(response) = privacy_api::handle(app, token.as_str(), &request) {
        return response;
    }
    let notify = || crate::favorites::notify(app);
    if let Some(response) = bookmarks_api::handle(&db, token.as_str(), &request, &notify) {
        return response;
    }
    match request.uri().path() {
        internal_style::FONT_PATH => internal_style::font_response(),
        "/downloads" => {
            newtab::html_response_csp(200, &downloads_page::html(token.as_str()), newtab::API_CSP)
        }
        // Desenhada pelo shell (como a tela inicial): a webview fica escondida.
        "/settings" => {
            let page = newtab::PAGE.replace("<title>Nova aba", "<title>Configurações");
            newtab::html_response(200, &internal_style::apply(&page))
        }
        "/private" => newtab::html_response(200, &private_page::html()),
        "/privacy" => {
            newtab::html_response_csp(200, &privacy_page::html(token.as_str()), newtab::API_CSP)
        }
        "/bookmarks" => {
            newtab::html_response_csp(200, &bookmarks_page::html(token.as_str()), newtab::API_CSP)
        }
        "/history" => {
            newtab::html_response_csp(200, &history_page::html(token.as_str()), newtab::API_CSP)
        }
        _ => newtab::protocol(request),
    }
}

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
    /// Aba ativa.
    pub fn active_tab(&self) -> Option<TabId> {
        self.lock().active()
    }

    /// Aba ativa (usado pelo autoteste).
    #[cfg(any(debug_assertions, feature = "bench"))]
    pub fn active_id(&self) -> Option<TabId> {
        self.lock().active()
    }

    /// Ids na ordem de exibição (usado pelo autoteste).
    #[cfg(any(debug_assertions, feature = "bench"))]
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
    let snapshot = snapshot(app);
    save_session(app, &snapshot);
    let _ = app.emit_to(SHELL_LABEL, TABS_EVENT, snapshot);
}

/// Manda o instantâneo das abas ao escritor (que agrupa e grava depois de ~1 s).
fn save_session<R: Runtime>(app: &AppHandle<R>, snapshot: &TabsSnapshot) {
    // Abas privadas nunca vão para o disco.
    let tabs = snapshot
        .tabs
        .iter()
        .filter(|t| !t.private)
        .map(|t| SessionTab {
            url: t.url.clone(),
            title: t.title.clone(),
            active: Some(t.id) == snapshot.active,
        })
        .collect();
    app.state::<Writer>().session(tabs);
}

/// Altera uma aba e avisa a UI. Ignora abas que já não existem (eventos tardios).
pub fn update_tab<R: Runtime>(app: &AppHandle<R>, id: TabId, change: impl FnOnce(&mut Tab)) {
    let (changed, flipped) = {
        let tabs = app.state::<TabManager>();
        let mut guard = tabs.lock();
        let before = guard.get(id).map(Tab::shows_shell_page);
        let changed = guard.update(id, change).is_some();
        let after = guard.get(id).map(Tab::shows_shell_page);
        (changed, before != after)
    };
    if changed {
        // Entrou ou saiu da tela inicial do shell: mostra/esconde a webview da aba.
        if flipped {
            sync_visibility(app);
        }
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

/// A aba ativa está mostrando a tela inicial do shell (sem webview visível)?
fn active_shows_shell_page<R: Runtime>(app: &AppHandle<R>) -> bool {
    let tabs = app.state::<TabManager>();
    let guard = tabs.lock();
    guard
        .active()
        .and_then(|id| guard.get(id))
        .is_some_and(Tab::shows_shell_page)
}

/// Mostra só a webview da aba ativa (e nenhuma, se ela mostra a tela inicial do shell).
/// Idempotente: chamada depois de qualquer mudança.
pub fn sync_visibility<R: Runtime>(app: &AppHandle<R>) {
    let active = app.state::<TabManager>().lock().active();
    // No onboarding, como nas telas do shell, nenhuma aba aparece.
    let shell_page = active_shows_shell_page(app) || crate::onboarding::active(app);
    for (name, webview) in app.webviews() {
        let Some(id) = id_from_label(&name) else {
            continue;
        };
        let result = if Some(id) == active && !shell_page {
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
    // Na tela inicial do shell quem recebe o foco é o próprio shell (omnibox).
    if active_shows_shell_page(app) || crate::onboarding::active(app) {
        return;
    }
    if let Ok((_, webview)) = active_webview(app) {
        let _ = webview.set_focus();
    }
}

/// Páginas internas servidas pelo protocolo `kite://`. Em `Tab::url` aparecem como
/// `kite://historico`; o WebView2 no Windows as pede como `http://kite.localhost/...`.
const INTERNAL_PAGES: [&str; 5] = ["history", "bookmarks", "downloads", "privacy", "settings"];

/// Endereço a mostrar para uma página interna (`None` = nova aba ou erro: omnibox vazio).
pub fn internal_display_url(url: &str) -> Option<String> {
    let path = url
        .strip_prefix("http://kite.localhost/")
        .or_else(|| url.strip_prefix("kite://localhost/"))?;
    let page = path.split(['?', '#', '/']).next().unwrap_or_default();
    INTERNAL_PAGES
        .contains(&page)
        .then(|| format!("{INTERNAL_SCHEME}://{page}"))
}

/// URL guardada para a página de nova aba: vazia, para o omnibox ficar limpo.
fn webview_url(url: &str, private: bool) -> WebviewUrl {
    if let Some(page) = url.strip_prefix("kite://") {
        let page = page.trim_start_matches("localhost/");
        if let Ok(url) = format!("kite://localhost/{page}").parse() {
            return WebviewUrl::CustomProtocol(url);
        }
    }
    match url.parse::<Url>() {
        Ok(url) if !url.as_str().is_empty() => WebviewUrl::External(url),
        _ if private => WebviewUrl::CustomProtocol(private_page::url()),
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

/// Cria uma aba privada (webview em modo InPrivate) e a ativa. Mesma regra de thread de
/// [`open_tab`].
pub fn open_private_tab<R: Runtime>(app: &AppHandle<R>, url: String) -> Result<TabId, NavError> {
    let id = app.state::<TabManager>().lock().open_private(url.clone());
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
        let private = read_tab(app, id, |t| t.private).unwrap_or(false);
        nav::build_tab_webview(&window, id, webview_url(url, private), rect, private)?;
        Ok::<_, NavError>(())
    })();
    if built.is_err() {
        app.state::<TabManager>().lock().close(id);
    }
    sync_visibility(app);
    emit(app);
    sync_view(app);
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

/// Aba restaurada de uma sessão (ou suspensa) não tem webview até ser ativada: cria agora.
/// Mesma regra de thread de [`open_tab`].
fn ensure_webview<R: Runtime>(app: &AppHandle<R>, id: TabId) {
    if app.get_webview(&label(id)).is_some() {
        return;
    }
    let Some(url) = read_tab(app, id, |t| t.url.clone()) else {
        return;
    };
    if let Err(error) = attach_webview(app, id, &url) {
        eprintln!("não consegui carregar a aba {id}: {error}");
    }
}

/// Ícone guardado no cache para o site de `url`, já como `data:` URI.
fn cached_favicon<R: Runtime>(app: &AppHandle<R>, url: &str) -> Option<String> {
    let host = history::host_key(url)?;
    app.state::<Db>()
        .with(|c| favicons::get(c, &host, now_ms()))
        .ok()
        .flatten()
        .map(|icon| icon.data_uri())
}

/// No início: restaura a sessão salva (só a aba ativa carrega; as outras esperam ser ativadas)
/// ou abre uma nova aba. Em debug, `KITE_START_URL` ignora a sessão (testes).
///
/// Roda no `setup` (ver o topo do módulo).
pub fn restore_or_open<R: Runtime>(app: &AppHandle<R>) -> Result<(), NavError> {
    let start = nav::start_url();
    if !start.is_empty() {
        return open_tab(app, start).map(|_| ());
    }
    let saved = app
        .state::<Db>()
        .with(session::load)
        .unwrap_or_else(|error| {
            eprintln!("não consegui ler a sessão: {error}");
            Vec::new()
        });
    let restored = saved
        .into_iter()
        .filter(|s| s.url != "kite://welcome")
        .map(|s| RestoredTab {
            favicon: cached_favicon(app, &s.url),
            url: s.url,
            title: s.title,
            active: s.active,
        })
        .collect();
    let active = app.state::<TabManager>().lock().restore(restored);
    match active {
        Some(id) => {
            ensure_webview(app, id);
            Ok(())
        }
        None => open_blank(app).map(|_| ()),
    }
}

pub fn activate<R: Runtime>(app: &AppHandle<R>, id: TabId) {
    let was_sleeping = read_tab(app, id, |t| t.state == model::TabState::Sleeping).unwrap_or(false);
    if app.state::<TabManager>().lock().activate(id) {
        ensure_webview(app, id);
        if was_sleeping {
            lifecycle::resume_tab(app, id);
        }
        sync_visibility(app);
        focus_active(app);
        emit(app);
        sync_view(app);
    }
}

/// A tela cheia pedida por uma página só vale enquanto a aba dela está ativa.
fn sync_view<R: Runtime>(app: &AppHandle<R>) {
    if app
        .try_state::<window::view::ViewState>()
        .is_some_and(|v| v.get().page.is_some())
    {
        window::view::apply(app);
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
        // Fechar a última aba encerra o app e a sessão salva fica vazia (não ressuscita a aba).
        app.state::<Writer>().session(Vec::new());
        if let Some(window) = app.get_window(window::MAIN_LABEL) {
            let _ = window.close();
        }
        return;
    }
    if let Some(next) = closed.next_active {
        ensure_webview(app, next);
    }
    sync_visibility(app);
    if closed.next_active.is_some() {
        focus_active(app);
    }
    emit(app);
    sync_view(app);
}

/// Abre `url`, ou só ativa a aba que já a mostra (páginas internas como o histórico).
pub fn open_or_focus<R: Runtime>(app: &AppHandle<R>, url: &str) -> Result<(), NavError> {
    let existing = app
        .state::<TabManager>()
        .lock()
        .list()
        .iter()
        .find(|t| t.url == url)
        .map(|t| t.id);
    match existing {
        Some(id) => {
            activate(app, id);
            Ok(())
        }
        None => open_tab(app, url.to_owned()).map(|_| ()),
    }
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

/// Nova aba privada (`Ctrl+Shift+N`); `input` vazio abre a página de nova aba.
#[tauri::command]
pub async fn new_private_tab<R: Runtime>(
    app: AppHandle<R>,
    input: Option<String>,
) -> Result<TabId, NavError> {
    let engine = app.state::<omnibox::SearchEngineState>().get();
    open_private_tab(&app, resolve_input(input, engine)?)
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
    if read_tab(&app, id, |t| t.private).unwrap_or(false) {
        open_private_tab(&app, url).map(|_| ())
    } else {
        open_tab(&app, url).map(|_| ())
    }
}

#[tauri::command]
pub async fn reopen_closed_tab<R: Runtime>(app: AppHandle<R>) -> Result<(), NavError> {
    reopen(&app)
}

/// Fecha todas as abas menos `id`.
pub fn close_others<R: Runtime>(app: &AppHandle<R>, id: TabId) {
    if read_tab(app, id, |_| ()).is_none() {
        return;
    }
    activate(app, id);
    for tab in list(app) {
        if tab.id != id {
            close(app, tab.id);
        }
    }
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
