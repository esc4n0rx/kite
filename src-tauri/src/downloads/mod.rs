//! Downloads: o WebView2 baixa (e informa progresso, pausa, cancelamento); o Kite registra,
//! mostra e persiste. A UI vê um estado só ([`Downloads`]), atualizado por eventos nativos.
//!
//! - `model`: tipos e regras puras (nome seguro, conflitos, velocidade).
//! - `webview2` (Windows): ganchos do `DownloadStarting` e controles das operações.
//! - Persistência: `storage::downloads` (início e desfecho; o progresso ao vivo fica em memória).
//!
//! O motor que de fato baixa fica atrás de um ponto de troca: hoje é sempre o do WebView2; um
//! motor próprio de downloads segmentados (acelerador) encaixaria aqui sem mudar a UI.

pub mod model;
#[cfg(windows)]
pub(crate) mod webview2;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::nav::SHELL_LABEL;
use crate::omnibox::popup::OVERLAY_LABEL;
use crate::storage::{Db, downloads as store, now_ms, settings};
use crate::tabs::model::TabId;
use model::{Download, DownloadId, DownloadState, EmitGate, SpeedMeter, eta_secs};

/// Evento com a lista nova de downloads (para o shell e para o overlay).
pub const CHANGED_EVENT: &str = "downloads-changed";
/// Quantos downloads a UI recebe (os mais recentes).
const LIST_LIMIT: usize = 200;
/// Intervalo mínimo entre avisos de progresso.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// Estado ao vivo de um download em andamento.
struct Live {
    meter: SpeedMeter,
    gate: EmitGate,
}

#[derive(Default)]
struct Inner {
    items: Vec<Download>,
    live: HashMap<DownloadId, Live>,
    /// Caminhos já prometidos a downloads em andamento (dois com o mesmo nome não colidem).
    reserved: HashSet<PathBuf>,
    /// Quando cada aba teve o último download interrompido (pausado, cancelado ou falho), em ms.
    stops: HashMap<TabId, i64>,
}

/// Lista de downloads da sessão + histórico, gerenciada pelo Tauri.
#[derive(Default)]
pub struct Downloads(Mutex<Inner>);

impl Downloads {
    /// Começa com o histórico do banco (mais recentes primeiro).
    pub fn new(history: Vec<Download>) -> Self {
        Self(Mutex::new(Inner {
            items: history,
            ..Inner::default()
        }))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn snapshot(&self) -> Vec<Download> {
        self.lock().items.iter().take(LIST_LIMIT).cloned().collect()
    }

    pub fn get(&self, id: DownloadId) -> Option<Download> {
        self.lock().items.iter().find(|d| d.id == id).cloned()
    }

    /// Caminho livre em `dir` para `name`, já reservado para este download.
    pub fn reserve_unique(
        &self,
        dir: &Path,
        name: &str,
        exists_on_disk: &dyn Fn(&Path) -> bool,
    ) -> PathBuf {
        let mut inner = self.lock();
        let path = {
            let reserved = &inner.reserved;
            model::unique_path(dir, name, &|p| reserved.contains(p) || exists_on_disk(p))
        };
        inner.reserved.insert(path.clone());
        path
    }

    /// Entra na lista (no topo) e começa a medir.
    pub fn register(&self, download: Download) {
        let mut inner = self.lock();
        inner.live.insert(
            download.id,
            Live {
                meter: SpeedMeter::new(),
                gate: EmitGate::new(PROGRESS_EVERY),
            },
        );
        inner.items.insert(0, download);
    }

    /// Progresso novo. Devolve o download atualizado e se vale avisar a UI agora.
    pub fn progress(
        &self,
        id: DownloadId,
        received: u64,
        total: Option<u64>,
        now: Instant,
    ) -> Option<(Download, bool)> {
        let mut inner = self.lock();
        let Inner { items, live, .. } = &mut *inner;
        let item = items.iter_mut().find(|d| d.id == id)?;
        if item.state.is_final() {
            return None;
        }
        item.apply_progress(received, total);
        let live = live.get_mut(&id)?;
        if item.state == DownloadState::InProgress {
            item.speed = live.meter.sample(now, received);
            item.eta_secs = eta_secs(item.total, item.received, item.speed);
        }
        let emit = live.gate.allow(now, false);
        Some((item.clone(), emit))
    }

    /// Muda o estado (pausa, retomada, fim). Estados finais liberam o caminho reservado.
    pub fn set_state(
        &self,
        id: DownloadId,
        state: DownloadState,
        error: Option<String>,
    ) -> Option<Download> {
        let mut inner = self.lock();
        let Inner {
            items,
            live,
            reserved,
            stops,
        } = &mut *inner;
        let item = items.iter_mut().find(|d| d.id == id)?;
        if item.state.is_final() {
            return None;
        }
        if matches!(
            state,
            DownloadState::Cancelled | DownloadState::Failed | DownloadState::Paused
        ) && let Some(tab) = item.tab
        {
            stops.insert(tab, now_ms());
        }
        if state.is_final() {
            item.finish(state, error, now_ms());
            live.remove(&id);
            reserved.remove(Path::new(&item.path));
        } else {
            item.state = state;
            item.speed = 0;
            item.eta_secs = None;
            if let Some(live) = live.get_mut(&id) {
                live.meter.reset();
            }
        }
        Some(item.clone())
    }

    /// O WebView2 pode trocar o caminho (o usuário escolheu outro, ou houve renumeração).
    pub fn set_path(&self, id: DownloadId, path: &str) {
        let mut inner = self.lock();
        let Some(item) = inner.items.iter_mut().find(|d| d.id == id) else {
            return;
        };
        if item.path != path {
            item.path = path.to_owned();
            if let Some(name) = Path::new(path).file_name().and_then(|n| n.to_str()) {
                item.file_name = name.to_owned();
            }
        }
    }

    /// Registra que o usuário pediu para interromper o download `id` (pausar ou cancelar), antes
    /// de o WebView2 confirmar.
    pub fn note_stop(&self, id: DownloadId, now_ms: i64) {
        let mut inner = self.lock();
        if let Some(tab) = inner.items.iter().find(|d| d.id == id).and_then(|d| d.tab) {
            inner.stops.insert(tab, now_ms);
        }
    }

    /// Um download desta aba começou ou foi interrompido (pausado, cancelado, falho) há menos de
    /// `grace_ms`? Nesse caso o erro de navegação que o WebView2 manda junto não é uma página
    /// quebrada: é a navegação original sendo abortada.
    pub fn involved_recently(&self, tab: TabId, now_ms: i64, grace_ms: i64) -> bool {
        let inner = self.lock();
        let recent = |at: i64| now_ms.saturating_sub(at) < grace_ms;
        inner.stops.get(&tab).is_some_and(|at| recent(*at))
            || inner
                .items
                .iter()
                .any(|d| d.tab == Some(tab) && recent(d.started_at))
    }

    /// A aba tem download em andamento ou pausado? (não pode ser suspensa)
    pub fn has_active_in_tab(&self, tab: TabId) -> bool {
        self.lock()
            .items
            .iter()
            .any(|d| d.tab == Some(tab) && d.state.is_active())
    }

    /// Tira da lista. Recusa (`false`) o que ainda baixa: cancele antes.
    pub fn remove(&self, id: DownloadId) -> bool {
        let mut inner = self.lock();
        match inner.items.iter().position(|d| d.id == id) {
            Some(at) if !inner.items[at].state.is_active() => {
                inner.items.remove(at);
                true
            }
            _ => false,
        }
    }

    /// Tira da lista os que já terminaram; devolve os ids removidos.
    pub fn clear_finished(&self) -> Vec<DownloadId> {
        let mut inner = self.lock();
        let ids = inner
            .items
            .iter()
            .filter(|d| d.state.is_final())
            .map(|d| d.id)
            .collect();
        inner.items.retain(|d| !d.state.is_final());
        ids
    }
}

/// Pasta e comportamento de "onde salvar".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DownloadConfig {
    /// `None` = pasta Downloads do sistema.
    pub dir: Option<PathBuf>,
    /// Deixar o WebView2 perguntar onde salvar a cada download.
    pub ask: bool,
}

#[derive(Default)]
pub struct DownloadSettings(Mutex<DownloadConfig>);

impl DownloadSettings {
    pub fn load(db: &Db) -> Self {
        let config = db
            .with(|c| {
                Ok(DownloadConfig {
                    dir: settings::get(c, settings::DOWNLOAD_DIR)?
                        .filter(|d| !d.is_empty())
                        .map(PathBuf::from),
                    ask: settings::get_bool(c, settings::DOWNLOAD_ASK)?.unwrap_or(false),
                })
            })
            .unwrap_or_default();
        Self(Mutex::new(config))
    }

    pub fn get(&self) -> DownloadConfig {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Troca a configuração e a grava no banco.
    pub fn set(&self, db: &Db, config: DownloadConfig) -> crate::storage::Result<()> {
        db.with(|c| {
            let dir = config
                .dir
                .as_deref()
                .map(|d| d.to_string_lossy().into_owned())
                .unwrap_or_default();
            settings::set(c, settings::DOWNLOAD_DIR, &dir)?;
            settings::set_bool(c, settings::DOWNLOAD_ASK, config.ask)
        })?;
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = config;
        Ok(())
    }
}

/// Configuração como a UI a vê.
#[derive(Debug, Serialize)]
pub struct SettingsView {
    /// Pasta em uso (a escolhida ou a padrão do sistema).
    pub dir: String,
    /// `false` = está usando a pasta padrão do sistema.
    pub custom: bool,
    pub ask: bool,
}

pub fn settings_view<R: Runtime>(app: &AppHandle<R>) -> SettingsView {
    let config = app.state::<DownloadSettings>().get();
    let custom = config.dir.is_some();
    let dir = config
        .dir
        .or_else(|| app.path().download_dir().ok())
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    SettingsView {
        dir,
        custom,
        ask: config.ask,
    }
}

/// Valida e grava. `dir` vazio/`None` volta para a pasta padrão do sistema.
pub fn apply_settings<R: Runtime>(
    app: &AppHandle<R>,
    dir: Option<&str>,
    ask: bool,
) -> Result<(), DownloadError> {
    let dir = match dir.map(str::trim).filter(|d| !d.is_empty()) {
        None => None,
        Some(text) => {
            let path = PathBuf::from(text);
            if !path.is_absolute() {
                return Err(DownloadError::Other("use um caminho completo".to_owned()));
            }
            std::fs::create_dir_all(&path)
                .map_err(|e| DownloadError::Other(format!("não consegui usar a pasta: {e}")))?;
            Some(path)
        }
    };
    app.state::<DownloadSettings>()
        .set(&app.state::<Db>(), DownloadConfig { dir, ask })
        .map_err(|e| DownloadError::Other(e.to_string()))
}

/// O que o app faz ao iniciar: nada está baixando, então o que ficou em andamento falhou.
pub fn setup<R: Runtime>(app: &tauri::App<R>) {
    let db = app.state::<Db>();
    if let Err(error) = db.with(|c| store::interrupt_unfinished(c, now_ms())) {
        eprintln!("não consegui fechar downloads pendentes: {error}");
    }
    let history = db.with(|c| store::list(c, LIST_LIMIT)).unwrap_or_default();
    app.manage(Downloads::new(history));
    app.manage(DownloadSettings::load(&db));
}

/// Manda a lista atual ao shell e ao overlay (o popover de downloads).
pub fn publish<R: Runtime>(app: &AppHandle<R>) {
    let snapshot = app.state::<Downloads>().snapshot();
    let _ = app.emit_to(SHELL_LABEL, CHANGED_EVENT, &snapshot);
    let _ = app.emit_to(OVERLAY_LABEL, CHANGED_EVENT, &snapshot);
}

/// Aviso curto na barra de título.
pub fn notice<R: Runtime>(app: &AppHandle<R>, message: &str) {
    let _ = app.emit_to(SHELL_LABEL, crate::favorites::NOTICE_EVENT, message);
}

/// Grava no banco o desfecho de um download que acabou de terminar.
pub fn persist<R: Runtime>(app: &AppHandle<R>, download: &Download) {
    if let Err(error) = app.state::<Db>().with(|c| store::update(c, download)) {
        eprintln!("não consegui gravar o download: {error}");
    }
}

/// A aba tem download em andamento? (usado para não suspendê-la)
pub fn has_active_in_tab<R: Runtime>(app: &AppHandle<R>, tab: TabId) -> bool {
    app.state::<Downloads>().has_active_in_tab(tab)
}

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("download não encontrado")]
    NotFound,
    #[error("o arquivo não existe mais")]
    FileMissing,
    #[error("termine ou cancele o download antes de tirá-lo da lista")]
    StillRunning,
    #[error("{0}")]
    Other(String),
}

impl Serialize for DownloadError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

/// Abre o arquivo concluído; executáveis só são mostrados na pasta (nunca rodados daqui).
pub fn open_file<R: Runtime>(app: &AppHandle<R>, id: DownloadId) -> Result<(), DownloadError> {
    use tauri_plugin_opener::OpenerExt;
    let download = completed_on_disk(app, id)?;
    let opener = app.opener();
    let result = if model::is_executable(&download.file_name) {
        opener.reveal_item_in_dir(&download.path)
    } else {
        opener.open_path(&download.path, None::<&str>)
    };
    result.map_err(|e| DownloadError::Other(e.to_string()))
}

/// Mostra o arquivo (ou a pasta, se o arquivo sumiu) no Explorer.
pub fn reveal_file<R: Runtime>(app: &AppHandle<R>, id: DownloadId) -> Result<(), DownloadError> {
    use tauri_plugin_opener::OpenerExt;
    let download = app
        .state::<Downloads>()
        .get(id)
        .ok_or(DownloadError::NotFound)?;
    let path = PathBuf::from(&download.path);
    let opener = app.opener();
    let result = if path.exists() {
        opener.reveal_item_in_dir(&path)
    } else if let Some(dir) = path.parent().filter(|d| d.exists()) {
        opener.open_path(dir.to_string_lossy(), None::<&str>)
    } else {
        return Err(DownloadError::FileMissing);
    };
    result.map_err(|e| DownloadError::Other(e.to_string()))
}

fn completed_on_disk<R: Runtime>(
    app: &AppHandle<R>,
    id: DownloadId,
) -> Result<Download, DownloadError> {
    let download = app
        .state::<Downloads>()
        .get(id)
        .ok_or(DownloadError::NotFound)?;
    if download.state != DownloadState::Completed || !Path::new(&download.path).exists() {
        return Err(DownloadError::FileMissing);
    }
    Ok(download)
}

pub fn remove<R: Runtime>(app: &AppHandle<R>, id: DownloadId) -> Result<(), DownloadError> {
    if app.state::<Downloads>().get(id).is_none() {
        return Err(DownloadError::NotFound);
    }
    if !app.state::<Downloads>().remove(id) {
        return Err(DownloadError::StillRunning);
    }
    let _ = app.state::<Db>().with(|c| store::delete(c, id));
    publish(app);
    Ok(())
}

pub fn clear_finished<R: Runtime>(app: &AppHandle<R>) {
    let removed = app.state::<Downloads>().clear_finished();
    if !removed.is_empty() {
        let _ = app.state::<Db>().with(store::delete_finished);
        publish(app);
    }
}

pub fn pause<R: Runtime>(app: &AppHandle<R>, id: DownloadId) {
    app.state::<Downloads>().note_stop(id, now_ms());
    #[cfg(windows)]
    webview2::control(app, id, webview2::Control::Pause);
    #[cfg(not(windows))]
    let _ = (app, id);
}

pub fn resume<R: Runtime>(app: &AppHandle<R>, id: DownloadId) {
    #[cfg(windows)]
    webview2::control(app, id, webview2::Control::Resume);
    #[cfg(not(windows))]
    let _ = (app, id);
}

pub fn cancel<R: Runtime>(app: &AppHandle<R>, id: DownloadId) {
    app.state::<Downloads>().note_stop(id, now_ms());
    #[cfg(windows)]
    webview2::control(app, id, webview2::Control::Cancel);
    #[cfg(not(windows))]
    let _ = (app, id);
}

#[tauri::command]
pub fn download_settings<R: Runtime>(app: AppHandle<R>) -> SettingsView {
    settings_view(&app)
}

#[tauri::command]
pub fn set_download_settings<R: Runtime>(
    app: AppHandle<R>,
    dir: Option<String>,
    ask: bool,
) -> Result<(), DownloadError> {
    apply_settings(&app, dir.as_deref(), ask)
}

#[tauri::command]
pub fn downloads_list(downloads: State<'_, Downloads>) -> Vec<Download> {
    downloads.snapshot()
}

#[tauri::command]
pub fn download_pause<R: Runtime>(app: AppHandle<R>, id: DownloadId) {
    pause(&app, id);
}

#[tauri::command]
pub fn download_resume<R: Runtime>(app: AppHandle<R>, id: DownloadId) {
    resume(&app, id);
}

#[tauri::command]
pub fn download_cancel<R: Runtime>(app: AppHandle<R>, id: DownloadId) {
    cancel(&app, id);
}

#[tauri::command]
pub fn download_open<R: Runtime>(app: AppHandle<R>, id: DownloadId) -> Result<(), DownloadError> {
    open_file(&app, id)
}

#[tauri::command]
pub fn download_reveal<R: Runtime>(app: AppHandle<R>, id: DownloadId) -> Result<(), DownloadError> {
    reveal_file(&app, id)
}

#[tauri::command]
pub fn download_remove<R: Runtime>(app: AppHandle<R>, id: DownloadId) -> Result<(), DownloadError> {
    remove(&app, id)
}

#[tauri::command]
pub fn downloads_clear_finished<R: Runtime>(app: AppHandle<R>) {
    clear_finished(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn download(id: DownloadId, tab: Option<TabId>, state: DownloadState) -> Download {
        Download {
            id,
            url: format!("https://a.com/{id}"),
            file_name: format!("f{id}.zip"),
            path: format!("D/f{id}.zip"),
            total: Some(1000),
            received: 0,
            state,
            error: None,
            mime: String::new(),
            started_at: id,
            finished_at: None,
            speed: 0,
            eta_secs: None,
            tab,
        }
    }

    #[test]
    fn register_puts_the_newest_on_top() {
        let manager = Downloads::default();
        manager.register(download(1, None, DownloadState::InProgress));
        manager.register(download(2, None, DownloadState::InProgress));
        let ids: Vec<_> = manager.snapshot().iter().map(|d| d.id).collect();
        assert_eq!(ids, [2, 1]);
    }

    #[test]
    fn reserved_paths_do_not_collide_between_simultaneous_downloads() {
        let manager = Downloads::default();
        let none = |_: &Path| false;
        let a = manager.reserve_unique(Path::new("D"), "a.zip", &none);
        let b = manager.reserve_unique(Path::new("D"), "a.zip", &none);
        assert_eq!(a, Path::new("D").join("a.zip"));
        assert_eq!(b, Path::new("D").join("a (1).zip"));
        let on_disk = |p: &Path| p == Path::new("D").join("b.zip");
        assert_eq!(
            manager.reserve_unique(Path::new("D"), "b.zip", &on_disk),
            Path::new("D").join("b (1).zip"),
            "também respeita o que já existe no disco"
        );
    }

    #[test]
    fn finishing_frees_the_reserved_path() {
        let manager = Downloads::default();
        let none = |_: &Path| false;
        let path = manager.reserve_unique(Path::new("D"), "f1.zip", &none);
        let mut d = download(1, None, DownloadState::InProgress);
        d.path = path.to_string_lossy().into_owned();
        manager.register(d);
        manager.set_state(1, DownloadState::Cancelled, None);
        assert_eq!(
            manager.reserve_unique(Path::new("D"), "f1.zip", &none),
            path
        );
    }

    #[test]
    fn progress_tracks_speed_and_throttles_notifications() {
        let manager = Downloads::default();
        manager.register(download(1, None, DownloadState::InProgress));
        let t0 = Instant::now();
        let (first, emit_first) = manager.progress(1, 0, Some(1000), t0).unwrap();
        assert!(emit_first);
        assert_eq!(first.speed, 0);
        let (second, emit_second) = manager
            .progress(1, 500, Some(1000), t0 + Duration::from_millis(200))
            .unwrap();
        assert!(!emit_second, "200 ms depois do aviso anterior: ainda não");
        assert_eq!(second.received, 500);
        assert!(second.speed > 0);
        assert!(second.eta_secs.is_some());
        let (_, emit_third) = manager
            .progress(1, 600, Some(1000), t0 + Duration::from_millis(300))
            .unwrap();
        assert!(emit_third);
    }

    #[test]
    fn progress_for_unknown_or_finished_downloads_is_ignored() {
        let manager = Downloads::default();
        assert!(manager.progress(9, 1, None, Instant::now()).is_none());
        manager.register(download(1, None, DownloadState::InProgress));
        manager.set_state(1, DownloadState::Completed, None);
        assert!(manager.progress(1, 5, None, Instant::now()).is_none());
    }

    #[test]
    fn pausing_zeroes_the_speed_and_resuming_remeasures() {
        let manager = Downloads::default();
        manager.register(download(1, None, DownloadState::InProgress));
        let t0 = Instant::now();
        manager.progress(1, 0, Some(1000), t0);
        manager.progress(1, 400, Some(1000), t0 + Duration::from_secs(1));
        let paused = manager.set_state(1, DownloadState::Paused, None).unwrap();
        assert_eq!((paused.state, paused.speed), (DownloadState::Paused, 0));
        manager.set_state(1, DownloadState::InProgress, None);
        let (after, _) = manager
            .progress(1, 450, Some(1000), t0 + Duration::from_secs(60))
            .unwrap();
        assert_eq!(after.speed, 0, "o minuto parado não vira velocidade");
    }

    #[test]
    fn final_states_stick() {
        let manager = Downloads::default();
        manager.register(download(1, None, DownloadState::InProgress));
        let done = manager
            .set_state(1, DownloadState::Completed, None)
            .unwrap();
        assert!(done.finished_at.is_some());
        assert!(
            manager
                .set_state(1, DownloadState::Failed, Some("x".into()))
                .is_none()
        );
        assert_eq!(manager.get(1).unwrap().state, DownloadState::Completed);
    }

    #[test]
    fn a_tab_with_an_active_download_is_flagged_but_not_after_it_ends() {
        let manager = Downloads::default();
        manager.register(download(1, Some(7), DownloadState::InProgress));
        manager.register(download(2, Some(8), DownloadState::Paused));
        manager.register(download(3, Some(9), DownloadState::Completed));
        assert!(manager.has_active_in_tab(7));
        assert!(manager.has_active_in_tab(8), "pausado também segura a aba");
        assert!(!manager.has_active_in_tab(9));
        assert!(!manager.has_active_in_tab(99));
        manager.set_state(1, DownloadState::Cancelled, None);
        assert!(!manager.has_active_in_tab(7));
    }

    #[test]
    fn an_interrupted_download_silences_the_navigation_error_that_comes_with_it() {
        let manager = Downloads::default();
        manager.register(download(1, Some(7), DownloadState::InProgress)); // começou em t=1
        assert!(
            !manager.involved_recently(7, 10_000, 2_000),
            "baixando há muito: nada novo"
        );
        manager.note_stop(1, 10_000); // o usuário pediu para cancelar
        assert!(manager.involved_recently(7, 10_500, 2_000));
        assert!(
            !manager.involved_recently(7, 12_500, 2_000),
            "passou a janela"
        );
        assert!(
            !manager.involved_recently(8, 10_500, 2_000),
            "outra aba não é afetada"
        );
    }

    #[test]
    fn a_download_that_just_started_also_explains_the_error() {
        let manager = Downloads::default();
        let mut d = download(1, Some(7), DownloadState::InProgress);
        d.started_at = 10_000;
        manager.register(d);
        assert!(manager.involved_recently(7, 10_500, 3_000));
        assert!(
            !manager.involved_recently(7, 14_000, 3_000),
            "baixando há muito tempo: erro é de outra coisa"
        );
        assert!(!manager.involved_recently(8, 10_500, 3_000));
    }

    #[test]
    fn a_failure_or_cancel_reported_by_the_webview_also_counts_as_a_stop() {
        let manager = Downloads::default();
        manager.register(download(1, Some(7), DownloadState::InProgress));
        manager.register(download(2, Some(9), DownloadState::InProgress));
        manager.set_state(1, DownloadState::Failed, Some("rede".into()));
        manager.set_state(2, DownloadState::Completed, None);
        let now = now_ms();
        assert!(manager.involved_recently(7, now, 2_000));
        assert!(
            !manager.involved_recently(9, now, 2_000),
            "concluir não é parar"
        );
    }

    #[test]
    fn pausing_also_counts_because_it_drops_the_connection_too() {
        let manager = Downloads::default();
        manager.register(download(1, Some(7), DownloadState::InProgress));
        manager.set_state(1, DownloadState::Paused, None);
        assert!(manager.involved_recently(7, now_ms(), 2_000));
    }

    #[test]
    fn running_downloads_cannot_be_removed_but_finished_ones_can() {
        let manager = Downloads::default();
        manager.register(download(1, None, DownloadState::InProgress));
        manager.register(download(2, None, DownloadState::Completed));
        assert!(!manager.remove(1));
        assert!(manager.remove(2));
        assert!(!manager.remove(2), "já saiu");
        assert_eq!(manager.snapshot().len(), 1);
    }

    #[test]
    fn clear_finished_keeps_the_running_ones() {
        let manager = Downloads::default();
        manager.register(download(1, None, DownloadState::InProgress));
        manager.register(download(2, None, DownloadState::Completed));
        manager.register(download(3, None, DownloadState::Failed));
        manager.register(download(4, None, DownloadState::Paused));
        let mut removed = manager.clear_finished();
        removed.sort_unstable();
        assert_eq!(removed, [2, 3]);
        let left: Vec<_> = manager.snapshot().iter().map(|d| d.id).collect();
        assert_eq!(left, [4, 1]);
    }

    #[test]
    fn a_path_change_by_the_webview_updates_the_name() {
        let manager = Downloads::default();
        manager.register(download(1, None, DownloadState::InProgress));
        manager.set_path(1, "E:\\Outra\\novo nome.zip");
        let d = manager.get(1).unwrap();
        assert_eq!(d.path, "E:\\Outra\\novo nome.zip");
        assert_eq!(d.file_name, "novo nome.zip");
    }

    #[test]
    fn history_loaded_from_the_database_is_listed_after_new_ones() {
        let manager = Downloads::new(vec![download(5, None, DownloadState::Completed)]);
        manager.register(download(6, None, DownloadState::InProgress));
        let ids: Vec<_> = manager.snapshot().iter().map(|d| d.id).collect();
        assert_eq!(ids, [6, 5]);
    }

    #[test]
    fn settings_load_defaults_and_saved_values() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(DownloadSettings::load(&db).get(), DownloadConfig::default());
        db.with(|c| {
            settings::set(c, settings::DOWNLOAD_DIR, "E:\\Meus Downloads")?;
            settings::set_bool(c, settings::DOWNLOAD_ASK, true)
        })
        .unwrap();
        let config = DownloadSettings::load(&db).get();
        assert_eq!(config.dir, Some(PathBuf::from("E:\\Meus Downloads")));
        assert!(config.ask);
        db.with(|c| settings::set(c, settings::DOWNLOAD_DIR, ""))
            .unwrap();
        assert_eq!(
            DownloadSettings::load(&db).get().dir,
            None,
            "vazio = padrão do sistema"
        );
    }
}
