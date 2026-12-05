//! Atualização do próprio Kite (o motor WebView2 se atualiza sozinho pelo Windows). O plugin só
//! aceita instaladores assinados pela chave cuja parte pública está em `tauri.conf.json`.
//! Procurar é automático; baixar e instalar só quando o usuário pede.

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, Webview};
use tauri_plugin_updater::UpdaterExt;

use crate::nav::SHELL_LABEL;
use crate::storage::Writer;

#[derive(Serialize)]
pub struct Available {
    version: String,
    notes: String,
}

#[derive(Serialize)]
pub struct About {
    version: String,
    engine: String,
}

fn only_shell<R: Runtime>(webview: &Webview<R>) -> Result<(), String> {
    if webview.label() == SHELL_LABEL {
        Ok(())
    } else {
        Err("só a interface principal atualiza o Kite".into())
    }
}

#[tauri::command]
pub fn about<R: Runtime>(app: AppHandle<R>) -> About {
    About {
        version: app.package_info().version.to_string(),
        engine: tauri::webview_version().unwrap_or_default(),
    }
}

async fn find<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<Option<tauri_plugin_updater::Update>, String> {
    app.updater()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| format!("não consegui procurar atualizações: {e}"))
}

/// Há versão nova? `None` = já está na mais recente.
#[tauri::command]
pub async fn update_check<R: Runtime>(webview: Webview<R>) -> Result<Option<Available>, String> {
    only_shell(&webview)?;
    Ok(find(webview.app_handle()).await?.map(|update| Available {
        version: update.version.clone(),
        notes: update.body.clone().unwrap_or_default(),
    }))
}

/// Baixa, confere a assinatura e instala. No Windows o instalador fecha e reabre o Kite.
#[tauri::command]
pub async fn update_install<R: Runtime>(webview: Webview<R>) -> Result<(), String> {
    only_shell(&webview)?;
    let app = webview.app_handle().clone();
    let update = find(&app).await?.ok_or("não há atualização disponível")?;
    // O processo é encerrado pelo instalador: grava antes o que está na fila.
    app.state::<Writer>().flush();
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| format!("não consegui instalar: {e}"))?;
    app.restart();
}
