use crate::AppState;
use crate::errors::Result;
use crate::storage::Storage;
use crate::storage::models::{ProfilesDocument, SettingsDocument};
use tauri_plugin_autostart::ManagerExt;

#[tauri::command]
pub async fn get_settings(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<SettingsDocument> {
    let mut settings =
        Storage::read_json(&state.storage.settings_path, SettingsDocument::default())?;
    // Read Windows autostart registration, not the potentially stale JSON cache.
    settings.data.start_with_windows = app.autolaunch().is_enabled().map_err(|_| {
        crate::errors::app_error(
            "autostart_state_error",
            "Impossible de lire l'état du démarrage automatique Windows.",
        )
    })?;
    Ok(settings)
}

#[tauri::command]
pub async fn update_settings(
    _app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    close_to_tray: bool,
    start_with_windows: bool,
) -> Result<()> {
    Storage::update_json(
        &state.storage.settings_path,
        SettingsDocument::default(),
        1,
        |document| {
            document.data.close_to_tray = close_to_tray;
            document.data.start_with_windows = start_with_windows;
            Ok(())
        },
    )
}

#[tauri::command]
pub async fn enable_autostart(app: tauri::AppHandle) -> Result<()> {
    app.autolaunch().enable().map_err(|_| {
        crate::errors::app_error(
            "autostart_error",
            "Impossible d'activer le démarrage automatique.",
        )
    })?;
    Ok(())
}

#[tauri::command]
pub async fn disable_autostart(app: tauri::AppHandle) -> Result<()> {
    app.autolaunch().disable().map_err(|_| {
        crate::errors::app_error(
            "autostart_error",
            "Impossible de désactiver le démarrage automatique.",
        )
    })?;
    Ok(())
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoverableDocument {
    Settings,
    Profiles,
}

#[tauri::command]
pub async fn recover_local_backup(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, AppState>,
    document: RecoverableDocument,
) -> Result<()> {
    if window.label() != "main" {
        return Err(crate::errors::forbidden_error(
            "Récupération réservée à la fenêtre principale.",
        ));
    }
    match document {
        RecoverableDocument::Settings => {
            Storage::restore_missing_json::<SettingsDocument>(&state.storage.settings_path)
        }
        RecoverableDocument::Profiles => {
            Storage::restore_missing_json::<ProfilesDocument>(&state.storage.profiles_path)
        }
    }
}
