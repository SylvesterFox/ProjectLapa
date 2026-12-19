mod commands;
mod core;
mod game;
mod loaders;
mod logging;
mod mods;
mod storage;

use tauri::Manager;

fn application_data_dir(app: &tauri::AppHandle) -> tauri::Result<std::path::PathBuf> {
    if cfg!(feature = "portable") {
        let executable = std::env::current_exe()?;
        let executable_dir = executable.parent().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "the application executable has no parent directory",
            )
        })?;

        Ok(executable_dir.join("portable-data"))
    } else {
        app.path().app_data_dir()
    }
}

pub fn run() -> tauri::Result<()> {
    logging::initialize();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let app_data_dir = application_data_dir(&app.handle())?;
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
            commands::loaders::uninstall_bepinex,
            commands::mods::get_mod_workspace,
            commands::mods::get_featured_mod_release,
            commands::mods::install_featured_mod,
            commands::mods::prepare_mod_import,
            commands::mods::install_mod_import,
            commands::mods::set_mod_enabled,
            commands::mods::remove_mod,
            commands::mods::create_profile,
            commands::mods::update_profile,
            commands::mods::activate_profile,
            commands::mods::delete_profile,
            commands::mods::apply_active_profile
        ])
        .run(tauri::generate_context!())
}
