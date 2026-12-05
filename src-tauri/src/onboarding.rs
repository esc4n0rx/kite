//! Primeira execução: o onboarding ocupa a janela inteira (desenhado pelo shell), antes do
//! navegador. Enquanto ele está ativo as webviews das abas ficam escondidas e os atalhos não agem.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager, Runtime};

use crate::storage::{Db, settings};
use crate::tabs;

#[derive(Default)]
pub struct Onboarding(AtomicBool);

impl Onboarding {
    pub fn load(db: &Db) -> Self {
        // Se o banco falhar, não prende o usuário no onboarding a cada abertura.
        let done = db
            .with(|c| settings::get_bool(c, settings::ONBOARDING_DONE))
            .map_or(true, |value| value.unwrap_or(false));
        #[cfg(any(debug_assertions, feature = "bench"))]
        let done = done || std::env::var_os("KITE_SELFTEST").is_some();
        Self(AtomicBool::new(!done))
    }
}

pub fn active<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<Onboarding>()
        .is_some_and(|state| state.0.load(Ordering::SeqCst))
}

#[tauri::command]
pub fn onboarding_active<R: Runtime>(app: AppHandle<R>) -> bool {
    active(&app)
}

#[tauri::command]
pub async fn onboarding_finish<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    app.state::<Db>()
        .with(|c| settings::set_bool(c, settings::ONBOARDING_DONE, true))
        .map_err(|e| e.to_string())?;
    app.state::<Onboarding>().0.store(false, Ordering::SeqCst);
    tabs::sync_visibility(&app);
    tabs::focus_active(&app);
    Ok(())
}
