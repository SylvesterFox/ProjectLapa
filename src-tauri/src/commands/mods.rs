use tauri::State;

use crate::{
    core::application::ApplicationState,
    mods::{deployment, featured, importer, manager},
    storage::database,
};

#[tauri::command]
pub async fn get_mod_workspace(
    selected_profile_id: Option<String>,
    state: State<'_, ApplicationState>,
) -> Result<manager::ModWorkspace, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let connection = database::open(&state.database_path)
            .map_err(|error| format!("Could not open the mod database: {error}"))?;
        manager::workspace(&connection, selected_profile_id.as_deref())
    })
    .await
    .map_err(|error| format!("Mod workspace task failed: {error}"))?
}

#[tauri::command]
pub async fn get_featured_mod_release() -> Result<featured::FeaturedModRelease, String> {
    tokio::task::spawn_blocking(featured::latest_release)
        .await
        .map_err(|error| format!("Featured mod lookup task failed: {error}"))?
}

#[tauri::command]
pub async fn install_featured_mod(
    profile_id: String,
    expected_tag: String,
    expected_sha256: String,
    state: State<'_, ApplicationState>,
) -> Result<manager::ModWorkspace, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let mut connection = database::open(&state.database_path)
            .map_err(|error| format!("Could not open the mod database: {error}"))?;
        featured::install_latest(
            &mut connection,
            &state.app_data_dir,
            &profile_id,
            &expected_tag,
            &expected_sha256,
        )
    })
    .await
    .map_err(|error| format!("Featured mod installation task failed: {error}"))?
}

#[tauri::command]
pub async fn prepare_mod_import(
    archive_path: String,
    state: State<'_, ApplicationState>,
) -> Result<importer::ModImportPlanPreview, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || importer::prepare(&archive_path, &state.app_data_dir))
        .await
        .map_err(|error| format!("Mod archive inspection task failed: {error}"))?
}

#[tauri::command]
pub async fn install_mod_import(
    plan_id: String,
    profile_id: String,
    name: String,
    version: Option<String>,
    author: Option<String>,
    description: String,
    state: State<'_, ApplicationState>,
) -> Result<manager::ModWorkspace, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let mut connection = database::open(&state.database_path)
            .map_err(|error| format!("Could not open the mod database: {error}"))?;
        importer::install(
            &mut connection,
            &state.app_data_dir,
            &plan_id,
            &profile_id,
            &name,
            version.as_deref(),
            author.as_deref(),
            &description,
        )?;
        manager::workspace(&connection, Some(&profile_id))
    })
    .await
    .map_err(|error| format!("Mod import task failed: {error}"))?
}

#[tauri::command]
pub async fn set_mod_enabled(
    profile_id: String,
    mod_id: String,
    enabled: bool,
    state: State<'_, ApplicationState>,
) -> Result<manager::ModWorkspace, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let connection = database::open(&state.database_path)
            .map_err(|error| format!("Could not open the mod database: {error}"))?;
        manager::set_mod_enabled(&connection, &profile_id, &mod_id, enabled)?;
        manager::workspace(&connection, Some(&profile_id))
    })
    .await
    .map_err(|error| format!("Mod state task failed: {error}"))?
}

#[tauri::command]
pub async fn remove_mod(
    mod_id: String,
    selected_profile_id: Option<String>,
    state: State<'_, ApplicationState>,
) -> Result<manager::ModWorkspace, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let mut connection = database::open(&state.database_path)
            .map_err(|error| format!("Could not open the mod database: {error}"))?;
        manager::remove_mod(&mut connection, &state.app_data_dir, &mod_id)?;
        manager::workspace(&connection, selected_profile_id.as_deref())
    })
    .await
    .map_err(|error| format!("Mod removal task failed: {error}"))?
}

#[tauri::command]
pub async fn create_profile(
    name: String,
    description: String,
    copy_from_profile_id: Option<String>,
    state: State<'_, ApplicationState>,
) -> Result<manager::ModWorkspace, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let mut connection = database::open(&state.database_path)
            .map_err(|error| format!("Could not open the profile database: {error}"))?;
        let profile_id = manager::create_profile(
            &mut connection,
            &name,
            &description,
            copy_from_profile_id.as_deref(),
        )?;
        manager::workspace(&connection, Some(&profile_id))
    })
    .await
    .map_err(|error| format!("Profile creation task failed: {error}"))?
}

#[tauri::command]
pub async fn update_profile(
    profile_id: String,
    name: String,
    description: String,
    state: State<'_, ApplicationState>,
) -> Result<manager::ModWorkspace, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let connection = database::open(&state.database_path)
            .map_err(|error| format!("Could not open the profile database: {error}"))?;
        manager::update_profile(&connection, &profile_id, &name, &description)?;
        manager::workspace(&connection, Some(&profile_id))
    })
    .await
    .map_err(|error| format!("Profile update task failed: {error}"))?
}

#[tauri::command]
pub async fn activate_profile(
    profile_id: String,
    state: State<'_, ApplicationState>,
) -> Result<manager::ModWorkspace, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let mut connection = database::open(&state.database_path)
            .map_err(|error| format!("Could not open the profile database: {error}"))?;
        manager::activate_profile(&mut connection, &profile_id)?;
        manager::workspace(&connection, Some(&profile_id))
    })
    .await
    .map_err(|error| format!("Profile activation task failed: {error}"))?
}

#[tauri::command]
pub async fn delete_profile(
    profile_id: String,
    state: State<'_, ApplicationState>,
) -> Result<manager::ModWorkspace, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let mut connection = database::open(&state.database_path)
            .map_err(|error| format!("Could not open the profile database: {error}"))?;
        manager::delete_profile(&mut connection, &profile_id)?;
        manager::workspace(&connection, None)
    })
    .await
    .map_err(|error| format!("Profile removal task failed: {error}"))?
}

#[tauri::command]
pub async fn apply_active_profile(
    profile_id: String,
    state: State<'_, ApplicationState>,
) -> Result<deployment::DeploymentResult, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let connection = database::open(&state.database_path)
            .map_err(|error| format!("Could not open the profile database: {error}"))?;
        deployment::apply_active_profile(&connection, &state.app_data_dir, &profile_id)
    })
    .await
    .map_err(|error| format!("Profile deployment task failed: {error}"))?
}
