mod commands;
mod core;
mod game;
mod loaders;
mod logging;
mod storage;

use tauri::Manager;

pub fn run() -> tauri::Result<()> {
    logging::initialize();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&app_data_dir)?;

            let database_path = app_data_dir.join("unknown.sqlite3");
            let schema_version = storage::database::initialize(&database_path)?;
            tracing::info!(
                path = %database_path.display(),
                schema_version,
                "application storage initialized"
            );

            app.manage(core::application::ApplicationState {
                app_data_dir,
                database_path,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::application::get_application_status,
            commands::application::set_language,
            commands::game::detect_game,
            commands::game::set_game_path,
            commands::loaders::get_loader_status,
            commands::loaders::prepare_bepinex_install,
            commands::loaders::install_bepinex,
            commands::loaders::uninstall_bepinex
        ])
        .run(tauri::generate_context!())
}
