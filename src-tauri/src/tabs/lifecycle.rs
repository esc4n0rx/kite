//! Ciclo de vida das abas em segundo plano: congelar (`TrySuspend`) e descartar a webview de
//! abas ociosas, para poupar memória. A política (quem está devendo) é pura e fica no modelo
//! ([`super::model::Tabs::due`]); aqui estão os timers, a varredura e as ações sobre as webviews.
//!
//! Duas camadas:
//! 1. **Dormir** (padrão 5 min): `TrySuspend` — a webview continua viva, mas congelada. Volta na
//!    hora e sem perder nada (scroll, formulários, histórico).
//! 2. **Descartar** (padrão 30 min): a webview é destruída, sobrando só URL e título. Libera o
//!    processo de renderização inteiro; recarrega a página ao ser ativada.
//!
//! Nunca mexe na aba ativa, em aba tocando áudio nem em aba com download em andamento ou
//! pausado (que só recomeçam a contar depois). O WebView2 não informa se há chamada com
//! câmera/microfone: esse caso não é protegido.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, State};

use super::model::{Idle, TabId, TabState};
use super::{TabManager, emit, label, read_tab, update_tab};
use crate::storage::{Db, settings};

const DEFAULT_SLEEP_MINUTES: u64 = 5;
const DEFAULT_DISCARD_MINUTES: u64 = 30;
/// Intervalo entre varreduras (os limites são em minutos: não precisa ser mais fino).
const SWEEP_EVERY: Duration = Duration::from_secs(15);

/// Quanto tempo uma aba fica ociosa antes de dormir/ser descartada; `None` desliga.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabTimers {
    pub sleep_after: Option<Duration>,
    pub discard_after: Option<Duration>,
}

impl Default for TabTimers {
    fn default() -> Self {
        Self::from_minutes(DEFAULT_SLEEP_MINUTES, DEFAULT_DISCARD_MINUTES)
    }
}

impl TabTimers {
    /// `0` minutos desliga o limite.
    pub fn from_minutes(sleep: u64, discard: u64) -> Self {
        let limit = |m: u64| (m > 0).then(|| Duration::from_secs(m * 60));
        Self {
            sleep_after: limit(sleep),
            discard_after: limit(discard),
        }
    }

    pub fn minutes(self) -> (u64, u64) {
        let m = |d: Option<Duration>| d.map_or(0, |d| d.as_secs() / 60);
        (m(self.sleep_after), m(self.discard_after))
    }
}

/// Timers atuais, gerenciados pelo Tauri.
pub struct TimersState(Mutex<TabTimers>);

impl TimersState {
    fn get(&self) -> TabTimers {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Lê os timers salvos (ou os padrões). Em debug/bench, `KITE_TAB_SLEEP_SECS` e
/// `KITE_TAB_DISCARD_SECS` os trocam por segundos (testes não esperam minutos).
pub fn load_timers(db: &Db) -> TimersState {
    let read = |key: &str, default: u64| {
        db.with(|c| settings::get(c, key))
            .ok()
            .flatten()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    // `mut` só é usado pelo bloco de testes/medição logo abaixo.
    #[cfg_attr(not(any(debug_assertions, feature = "bench")), allow(unused_mut))]
    let mut timers = TabTimers::from_minutes(
        read(settings::TAB_SLEEP_MINUTES, DEFAULT_SLEEP_MINUTES),
        read(settings::TAB_DISCARD_MINUTES, DEFAULT_DISCARD_MINUTES),
    );
    #[cfg(any(debug_assertions, feature = "bench"))]
    {
        let secs = |name: &str| {
            std::env::var(name)
                .ok()
                .and_then(|v| v.parse().ok())
                .map(Duration::from_secs)
        };
        if let Some(d) = secs("KITE_TAB_SLEEP_SECS") {
            timers.sleep_after = Some(d);
        }
        if let Some(d) = secs("KITE_TAB_DISCARD_SECS") {
            timers.discard_after = Some(d);
        }
    }
    TimersState(Mutex::new(timers))
}

#[derive(Serialize)]
pub struct TimersView {
    sleep_minutes: u64,
    discard_minutes: u64,
}

/// Timers em minutos (`0` = desligado); a tela de configurações (T11) usa.
#[tauri::command]
pub fn tab_timers(state: State<'_, TimersState>) -> TimersView {
    let (sleep_minutes, discard_minutes) = state.get().minutes();
    TimersView {
        sleep_minutes,
        discard_minutes,
    }
}

#[tauri::command]
pub fn set_tab_timers(
    state: State<'_, TimersState>,
    db: State<'_, Db>,
    sleep_minutes: u64,
    discard_minutes: u64,
) -> Result<(), String> {
    // Descartar antes de dormir não faz sentido: o descarte não pode vir antes do sono.
    if sleep_minutes > 0 && discard_minutes > 0 && discard_minutes < sleep_minutes {
        return Err("o descarte não pode vir antes do sono".to_owned());
    }
    *state.0.lock().unwrap_or_else(|e| e.into_inner()) =
        TabTimers::from_minutes(sleep_minutes, discard_minutes);
    db.with(|c| {
        settings::set(c, settings::TAB_SLEEP_MINUTES, &sleep_minutes.to_string())?;
        settings::set(
            c,
            settings::TAB_DISCARD_MINUTES,
            &discard_minutes.to_string(),
        )
    })
    .map_err(|e| e.to_string())
}

/// Liga a varredura periódica numa thread de segundo plano.
pub fn start_watcher<R: Runtime>(app: AppHandle<R>) {
    std::thread::Builder::new()
        .name("kite-tab-lifecycle".into())
        .spawn(move || {
            #[cfg(any(debug_assertions, feature = "bench"))]
            let every = std::env::var("KITE_TAB_SWEEP_MS")
                .ok()
                .and_then(|v| v.parse().ok())
                .map_or(SWEEP_EVERY, Duration::from_millis);
            #[cfg(not(any(debug_assertions, feature = "bench")))]
            let every = SWEEP_EVERY;
            loop {
                std::thread::sleep(every);
                sweep(&app);
            }
        })
        .expect("não consegui iniciar a thread de ciclo de vida das abas");
}

fn sweep<R: Runtime>(app: &AppHandle<R>) {
    let timers = app.state::<TimersState>().get();
    let due = app.state::<TabManager>().lock().due(
        Instant::now(),
        timers.sleep_after,
        timers.discard_after,
    );
    for (id, action) in due {
        if is_playing_audio(app, id) || crate::downloads::has_active_in_tab(app, id) {
            // Tocando áudio ou baixando: recomeça a contar a ociosidade.
            app.state::<TabManager>().lock().touch(id, Instant::now());
            continue;
        }
        match action {
            Idle::Sleep => sleep_tab(app, id),
            Idle::Discard => discard_tab(app, id),
        }
    }
}

#[cfg(windows)]
fn is_playing_audio<R: Runtime>(app: &AppHandle<R>, id: TabId) -> bool {
    app.get_webview(&label(id))
        .is_some_and(|webview| crate::nav::webview2::is_playing_audio(&webview))
}

#[cfg(not(windows))]
fn is_playing_audio<R: Runtime>(_app: &AppHandle<R>, _id: TabId) -> bool {
    false
}

/// Congela a webview de uma aba em segundo plano. O estado vira `Sleeping` só quando o
/// WebView2 confirma (ele recusa, por exemplo, se a aba está visível).
pub fn sleep_tab<R: Runtime>(app: &AppHandle<R>, id: TabId) {
    let eligible = read_tab(app, id, |t| t.state == TabState::Background).unwrap_or(false);
    if !eligible {
        return;
    }
    let Some(webview) = app.get_webview(&label(id)) else {
        return;
    };
    #[cfg(windows)]
    {
        let app = app.clone();
        crate::nav::webview2::try_suspend(&webview, move |ok| {
            if ok {
                update_tab(&app, id, |t| {
                    if t.state == TabState::Background {
                        t.state = TabState::Sleeping;
                    }
                });
            }
        });
    }
    #[cfg(not(windows))]
    let _ = webview;
}

/// Destrói a webview e guarda só a URL/título (a aba vira `Suspended`).
pub fn discard_tab<R: Runtime>(app: &AppHandle<R>, id: TabId) {
    if !app.state::<TabManager>().lock().discard(id) {
        return;
    }
    if let Some(webview) = app.get_webview(&label(id))
        && let Err(error) = webview.close()
    {
        eprintln!("não consegui descartar a aba {id}: {error}");
    }
    emit(app);
}

/// Descongela a webview (ao ativar uma aba que dormia).
pub fn resume_tab<R: Runtime>(app: &AppHandle<R>, id: TabId) {
    #[cfg(windows)]
    if let Some(webview) = app.get_webview(&label(id)) {
        crate::nav::webview2::resume(&webview);
    }
    #[cfg(not(windows))]
    let _ = (app, id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_five_and_thirty_minutes() {
        let timers = TabTimers::default();
        assert_eq!(timers.sleep_after, Some(Duration::from_secs(300)));
        assert_eq!(timers.discard_after, Some(Duration::from_secs(1800)));
        assert_eq!(timers.minutes(), (5, 30));
    }

    #[test]
    fn zero_minutes_turns_a_limit_off() {
        let timers = TabTimers::from_minutes(0, 10);
        assert_eq!(timers.sleep_after, None);
        assert_eq!(timers.minutes(), (0, 10));
        assert_eq!(TabTimers::from_minutes(0, 0).minutes(), (0, 0));
    }

    #[test]
    fn timers_round_trip_through_the_settings_table() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            settings::set(c, settings::TAB_SLEEP_MINUTES, "2")?;
            settings::set(c, settings::TAB_DISCARD_MINUTES, "0")
        })
        .unwrap();
        assert_eq!(load_timers(&db).get().minutes(), (2, 0));
    }

    #[test]
    fn missing_or_garbled_settings_fall_back_to_the_defaults() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(load_timers(&db).get(), TabTimers::default());
        db.with(|c| settings::set(c, settings::TAB_SLEEP_MINUTES, "abc"))
            .unwrap();
        assert_eq!(load_timers(&db).get().minutes(), (5, 30));
    }
}
