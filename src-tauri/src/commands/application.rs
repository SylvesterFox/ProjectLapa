use serde::Serialize;
use tauri::State;

use crate::{
    core::{application::ApplicationState, configuration},
    storage::database,
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationStatus {
    pub app_version: String,
    pub app_data_dir: String,
    pub database_ready: bool,
    pub schema_version: u32,
    pub language: String,
    pub game_path: Option<String>,
    pub game_path_valid: Option<bool>,
}

#[tauri::command]
pub async fn get_application_status(
    state: State<'_, ApplicationState>,
) -> Result<ApplicationStatus, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || read_status(&state))
        .await
        .map_err(|error| format!("Application status task failed: {error}"))?
}

#[tauri::command]
pub async fn set_language(
    language: String,
    state: State<'_, ApplicationState>,
) -> Result<ApplicationStatus, String> {
    if !configuration::SUPPORTED_LANGUAGES.contains(&language.as_str()) {
        return Err(format!("Unsupported language: {language}"));
    }

    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let mut connection = database::open(&state.database_path)
            .map_err(|error| format!("Could not open application database: {error}"))?;
        database::write_setting(&mut connection, "language", &language)
            .map_err(|error| error.to_string())?;

        read_status(&state)
    })
    .await
    .map_err(|error| format!("Language update task failed: {error}"))?
}

pub(crate) fn read_status(state: &ApplicationState) -> Result<ApplicationStatus, String> {
    let connection = database::open(&state.database_path)
        .map_err(|error| format!("Could not open application database: {error}"))?;
    let schema_version = connection
        .pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0))
        .map_err(|error| format!("Could not read database schema version: {error}"))?;
    let stored_language = database::read_setting(&connection, "language")
        .map_err(|error| error.to_string())?
        .unwrap_or_else(|| configuration::DEFAULT_LANGUAGE.to_owned());
    let language = if configuration::SUPPORTED_LANGUAGES.contains(&stored_language.as_str()) {
        stored_language
    } else {
        configuration::DEFAULT_LANGUAGE.to_owned()
    };
    let game_path =
        database::read_setting(&connection, "game_path").map_err(|error| error.to_string())?;
    let game_path_valid = game_path.as_deref().map(|path| {
        crate::game::installation::validate_directory(std::path::Path::new(path)).is_ok()
    });

    Ok(ApplicationStatus {
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        app_data_dir: state.app_data_dir.to_string_lossy().into_owned(),
        database_ready: true,
        schema_version,
        language,
        game_path,
        game_path_valid,
    })
}
