use serde::Serialize;
use tauri::State;

use crate::{
    commands::application::{self, ApplicationStatus},
    core::application::ApplicationState,
    game::{detection, installation},
    storage::database,
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDiscoveryResponse {
    pub steam_found: bool,
    pub steam_roots: Vec<String>,
    pub installations: Vec<detection::GameInstallation>,
    pub warnings: Vec<String>,
}

#[tauri::command]
pub async fn detect_game() -> Result<GameDiscoveryResponse, String> {
    tokio::task::spawn_blocking(detection::discover)
        .await
        .map(|report| GameDiscoveryResponse {
            steam_found: report.steam_found,
            steam_roots: report.steam_roots,
            installations: report.installations,
            warnings: report.warnings,
        })
        .map_err(|error| format!("Game discovery task failed: {error}"))
}

#[tauri::command]
pub async fn set_game_path(
    path: String,
    state: State<'_, ApplicationState>,
) -> Result<ApplicationStatus, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let validated = installation::validate_directory(std::path::Path::new(&path))
            .map_err(|error| error.to_string())?;
        let mut connection = database::open(&state.database_path)
            .map_err(|error| format!("Could not open application database: {error}"))?;
        database::write_setting(
            &mut connection,
            "game_path",
            &validated.root.to_string_lossy(),
        )
        .map_err(|error| error.to_string())?;
        tracing::info!(path = %validated.root.display(), "game installation path saved");
        application::read_status(&state)
    })
    .await
    .map_err(|error| format!("Game path validation task failed: {error}"))?
}
