use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
};

use serde::Serialize;

use super::{installation, vdf};

pub const GAME_APP_ID: &str = "4576490";
const GAME_NAME: &str = "Casualties: Unknown";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameInstallation {
    pub path: String,
    pub executable_path: String,
    pub library_path: String,
    pub build_id: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDiscovery {
    pub steam_found: bool,
    pub steam_roots: Vec<String>,
    pub installations: Vec<GameInstallation>,
    pub warnings: Vec<String>,
}

pub fn discover() -> GameDiscovery {
    discover_from_roots(&steam_roots())
}

pub fn discover_from_roots(steam_roots: &[PathBuf]) -> GameDiscovery {
    let mut report = GameDiscovery {
        steam_found: !steam_roots.is_empty(),
        steam_roots: steam_roots
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
        ..GameDiscovery::default()
    };
    let mut visited_libraries = HashSet::new();
    let mut visited_games = HashSet::new();

    for steam_root in steam_roots {
        let mut libraries = vec![steam_root.clone()];
        let folders_file = steam_root.join("steamapps").join("libraryfolders.vdf");
        if folders_file.is_file() {
            match fs::read_to_string(&folders_file)
                .map_err(|error| error.to_string())
                .and_then(|contents| vdf::steam_library_paths(&contents))
            {
                Ok(paths) => libraries.extend(paths),
                Err(error) => report.warnings.push(format!(
                    "Could not read Steam library list at {}: {error}",
                    folders_file.display()
                )),
            }
        }

        for library in libraries {
            let library_key = normalized_key(&library);
            if !visited_libraries.insert(library_key) {
                continue;
            }
            inspect_library(&library, &mut report, &mut visited_games);
        }
    }

    report
}

fn inspect_library(
    library: &Path,
    report: &mut GameDiscovery,
    visited_games: &mut HashSet<String>,
) {
    let steamapps = library.join("steamapps");
    let manifest = steamapps.join(format!("appmanifest_{}.acf", GAME_APP_ID));
    if !manifest.is_file() {
        return;
    }

    let parsed = match fs::read_to_string(&manifest)
        .map_err(|error| error.to_string())
        .and_then(|contents| vdf::parse(&contents))
    {
        Ok(parsed) => parsed,
        Err(error) => {
            report.warnings.push(format!(
                "Could not read the Casualties: Unknown Steam manifest at {}: {error}",
                manifest.display()
            ));
            return;
        }
    };

    let app_state = vdf::field(&parsed, "AppState").unwrap_or(&parsed);
    let app_id = vdf::field(app_state, "appid").and_then(vdf::scalar);
    let name = vdf::field(app_state, "name").and_then(vdf::scalar);
    if app_id != Some(GAME_APP_ID)
        || !name.is_some_and(|value| value.eq_ignore_ascii_case(GAME_NAME))
    {
        report.warnings.push(format!(
            "The Steam manifest at {} did not match the expected game identity.",
            manifest.display()
        ));
        return;
    }

    let Some(install_dir) = vdf::field(app_state, "installdir")
        .and_then(vdf::scalar)
        .and_then(|value| installation::validate_install_directory(value).ok())
    else {
        report.warnings.push(format!(
            "The Steam manifest at {} contains an invalid install directory.",
            manifest.display()
        ));
        return;
    };

    let common = steamapps.join("common");
    let candidate = common.join(install_dir);
    let (Ok(common_root), Ok(candidate_root)) = (common.canonicalize(), candidate.canonicalize())
    else {
        report.warnings.push(format!(
            "Steam lists the game in {}, but its install folder is unavailable.",
            library.display()
        ));
        return;
    };
    if !candidate_root.starts_with(&common_root) {
        report.warnings.push(format!(
            "Steam install path for {} resolves outside its library.",
            GAME_NAME
        ));
        return;
    }

    let validated = match installation::validate_directory(&candidate_root) {
        Ok(validated) => validated,
        Err(error) => {
            report.warnings.push(format!(
                "Steam lists {} in {}, but validation failed: {error}",
                GAME_NAME,
                candidate_root.display()
            ));
            return;
        }
    };
    let path_key = normalized_key(&validated.root);
    if !visited_games.insert(path_key) {
        return;
    }
    let build_id = vdf::field(app_state, "buildid")
        .and_then(vdf::scalar)
        .map(ToOwned::to_owned);

    report.installations.push(GameInstallation {
        path: validated.root.to_string_lossy().into_owned(),
        executable_path: validated.executable.to_string_lossy().into_owned(),
        library_path: library.to_string_lossy().into_owned(),
        build_id,
    });
}

fn steam_roots() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(path) = env::var_os("STEAM_DIR") {
        candidates.push(PathBuf::from(path));
    }

    #[cfg(windows)]
    candidates.extend(windows_registry_roots());

    #[cfg(target_os = "linux")]
    if let Some(home) = env::var_os("HOME") {
        let home = PathBuf::from(home);
        candidates.push(home.join(".steam").join("steam"));
        candidates.push(home.join(".local").join("share").join("Steam"));
    }

    #[cfg(target_os = "macos")]
    if let Some(home) = env::var_os("HOME") {
        candidates.push(
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("Steam"),
        );
    }

    let mut seen = HashSet::new();
    candidates
        .into_iter()
        .filter(|path| path.join("steamapps").is_dir())
        .filter(|path| seen.insert(normalized_key(path)))
        .collect()
}

#[cfg(windows)]
fn windows_registry_roots() -> Vec<PathBuf> {
    use winreg::{
        enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
        RegKey,
    };

    let mut roots = Vec::new();
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for key_path in [
            "Software\\Valve\\Steam",
            "Software\\WOW6432Node\\Valve\\Steam",
        ] {
            if let Ok(key) = RegKey::predef(hive).open_subkey(key_path) {
                for value_name in ["SteamPath", "InstallPath"] {
                    if let Ok(value) = key.get_value::<String, _>(value_name) {
                        roots.push(PathBuf::from(value));
                    }
                }
            }
        }
    }
    roots
}

fn normalized_key(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use super::{discover_from_roots, GAME_APP_ID};
    use crate::game::installation::GAME_EXECUTABLE;

    #[test]
    fn discovers_the_game_in_a_secondary_steam_library() {
        let directory = tempfile::tempdir().expect("temporary directory should be available");
        let steam = directory.path().join("Steam");
        let library = directory.path().join("Library Two");
        let app_root = library
            .join("steamapps")
            .join("common")
            .join("Casualties Unknown");
        fs::create_dir_all(steam.join("steamapps")).expect("Steam folder should be created");
        fs::create_dir_all(&app_root).expect("game folder should be created");
        fs::create_dir_all(library.join("steamapps")).expect("secondary library should be created");
        fs::write(
            steam.join("steamapps").join("libraryfolders.vdf"),
            format!(
                "\"libraryfolders\" {{ \"0\" {{ \"path\" \"{}\" }} \"1\" {{ \"path\" \"{}\" }} }}",
                steam.to_string_lossy().replace('\\', "\\\\"),
                library.to_string_lossy().replace('\\', "\\\\")
            ),
        )
        .expect("library list should be created");
        fs::write(
            library
                .join("steamapps")
                .join(format!("appmanifest_{}.acf", GAME_APP_ID)),
            format!(
                "\"AppState\" {{ \"appid\" \"{}\" \"name\" \"Casualties: Unknown\" \"installdir\" \"Casualties Unknown\" \"buildid\" \"123456\" }}",
                GAME_APP_ID
            ),
        )
        .expect("game manifest should be created");
        fs::write(app_root.join(GAME_EXECUTABLE), b"fixture")
            .expect("game executable fixture should be created");

        let report = discover_from_roots(&[steam, PathBuf::from("/nonexistent/duplicate-root")]);

        assert_eq!(report.installations.len(), 1);
        assert_eq!(report.installations[0].build_id.as_deref(), Some("123456"));
        let expected_path = app_root
            .canonicalize()
            .expect("path canonicalizes")
            .to_string_lossy()
            .into_owned();
        assert_eq!(report.installations[0].path, expected_path);
    }
}
