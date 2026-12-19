use std::path::Path;

use tauri::State;

use crate::{
    core::application::ApplicationState,
    game::installation,
    loaders::{
        bepinex::{self, LoaderOverview},
        provider::{InstallPlan, ProviderStatus},
    },
    storage::database,
};

#[tauri::command]
pub async fn get_loader_status(
    state: State<'_, ApplicationState>,
) -> Result<LoaderOverview, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let connection = database::open(&state.database_path)
            .map_err(|error| format!("Could not open application database: {error}"))?;
        let game_path =
            database::read_setting(&connection, "game_path").map_err(|error| error.to_string())?;
        let Some(game_path) = game_path else {
            return Ok(bepinex::empty_overview());
        };
        let game = match installation::validate_directory(Path::new(&game_path)) {
            Ok(game) => game,
            Err(error) => {
                let mut overview = bepinex::empty_overview();
                overview.game_configured = true;
                overview.game_path = Some(game_path);
                overview.provider.issues = vec![error.to_string()];
                overview.error = Some(error.to_string());
                return Ok(overview);
            }
        };
        Ok(bepinex::inspect(&game, &state.app_data_dir))
    })
    .await
    .map_err(|error| format!("Loader status task failed: {error}"))?
}

#[tauri::command]
pub async fn prepare_bepinex_install(
    state: State<'_, ApplicationState>,
) -> Result<InstallPlan, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let game = configured_game(&state)?;
        bepinex::prepare_install(&game, &state.app_data_dir)
    })
    .await
    .map_err(|error| format!("BepInEx package preparation task failed: {error}"))?
}

#[tauri::command]
pub async fn install_bepinex(
    plan_id: String,
    state: State<'_, ApplicationState>,
) -> Result<ProviderStatus, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let game = configured_game(&state)?;
        bepinex::install_prepared(&game, &state.app_data_dir, &plan_id)
    })
    .await
    .map_err(|error| format!("BepInEx installation task failed: {error}"))?
}

#[tauri::command]
pub async fn uninstall_bepinex(
    state: State<'_, ApplicationState>,
) -> Result<ProviderStatus, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let game = configured_game(&state)?;
        bepinex::uninstall(&game, &state.app_data_dir)
    })
    .await
    .map_err(|error| format!("BepInEx removal task failed: {error}"))?
}

fn configured_game(
    state: &ApplicationState,
) -> Result<installation::ValidatedGameDirectory, String> {
    let connection = database::open(&state.database_path)
        .map_err(|error| format!("Could not open application database: {error}"))?;
    let game_path = database::read_setting(&connection, "game_path")
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "Choose and save a valid game folder first.".to_owned())?;
    installation::validate_directory(Path::new(&game_path))
        .map_err(|error| format!("The saved game folder is no longer valid: {error}"))
}
