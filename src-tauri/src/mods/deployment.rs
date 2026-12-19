use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    game::installation,
    loaders::{archive, bepinex},
    mods::{importer::ModManifest, manager, new_id},
    storage::database,
};

const DEPLOYMENT_DIRECTORY: &str = "UNKNOWN-CU";
const MAX_DEPLOYED_FILES: usize = 8192;
const MAX_DEPLOYED_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeploymentManifest {
    game_root: String,
    profile_id: String,
    profile_name: String,
    deployed_at: String,
    files: Vec<DeploymentFile>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeploymentFile {
    relative_path: String,
    sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeploymentJournal {
    game_root: String,
    staging_directory: String,
    backup_directory: Option<String>,
    previous_manifest: Option<DeploymentManifest>,
    next_manifest: DeploymentManifest,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeploymentResult {
    pub profile_id: String,
    pub profile_name: String,
    pub mod_count: usize,
    pub file_count: usize,
    pub backup_saved: bool,
}

pub fn apply_active_profile(
    connection: &Connection,
    app_data_dir: &Path,
    profile_id: &str,
) -> Result<DeploymentResult, String> {
    let app_data_dir = app_data_dir
        .canonicalize()
        .map_err(|error| format!("Could not resolve application data: {error}"))?;
    ensure_app_directory(&app_data_dir, &["mods"])?;
    let active_profile: Option<String> = database::read_setting(connection, "active_profile_id")
        .map_err(|error| error.to_string())?;
    if active_profile.as_deref() != Some(profile_id) {
        return Err(
            "Activate this profile first. Only the active profile can be applied to the game."
                .to_owned(),
        );
    }
    let game_path = database::read_setting(connection, "game_path")
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "Choose and save a valid game folder before applying mods.".to_owned())?;
    let game = installation::validate_directory(Path::new(&game_path))
        .map_err(|error| format!("The saved game folder is no longer valid: {error}"))?;
    let loader_status = bepinex::inspect(&game, &app_data_dir);
    if !loader_status.provider.installed || !loader_status.provider.valid {
        return Err(
            "A valid BepInEx installation is required before applying a mod profile.".to_owned(),
        );
    }
    recover_pending(&game, &app_data_dir)?;

    let profile_name: String = connection
        .query_row(
            "SELECT name FROM profiles WHERE id = ?1",
            [profile_id],
            |row| row.get(0),
        )
        .map_err(|error| format!("Could not read the active profile: {error}"))?;
    let mods = enabled_mods(connection, profile_id)?;
    let mut files = Vec::new();
    let mut payloads = Vec::new();
    let mut total_size = 0_u64;
    for (mod_id, metadata_json) in &mods {
        if !valid_mod_id(mod_id) {
            return Err("The mod library contains an invalid internal identifier.".to_owned());
        }
        let manifest: ModManifest = serde_json::from_str(metadata_json)
            .map_err(|error| format!("Could not read metadata for a profile mod: {error}"))?;
        if manifest
            .files
            .iter()
            .any(|file| is_installer_file(&file.path))
        {
            return Err(format!("The archive for {mod_id} includes an installer or script. It remains in the library and will not be copied into BepInEx/plugins."));
        }
        for file in &manifest.files {
            let relative = archive::validate_archive_path(&file.path)?;
            let source = safe_library_file(&app_data_dir, mod_id, &relative)?;
            let actual_size = fs::metadata(&source)
                .map_err(|error| format!("Could not inspect a stored mod file: {error}"))?
                .len();
            if actual_size != file.size {
                return Err(format!(
                    "A stored mod file changed size after import: {}",
                    file.path
                ));
            }
            total_size = total_size
                .checked_add(actual_size)
                .ok_or_else(|| "The selected profile size overflowed.".to_owned())?;
            if total_size > MAX_DEPLOYED_BYTES {
                return Err("The active profile exceeds the 2 GiB deployment limit.".to_owned());
            }
            if hash_file(&source)? != file.sha256 {
                return Err(format!(
                    "A stored mod file changed after import and was not applied: {}",
                    file.path
                ));
            }
            let target_relative = format!("{mod_id}/payload/{relative}");
            files.push(DeploymentFile {
                relative_path: target_relative,
                sha256: file.sha256.clone(),
            });
            payloads.push(source);
            if files.len() > MAX_DEPLOYED_FILES {
                return Err("The active profile contains too many files to apply.".to_owned());
            }
        }
    }

    let plugins_root = ensure_plugins_directory(&game.root)?;
    let live_path = plugins_root.join(DEPLOYMENT_DIRECTORY);
    let manifest_path = deployment_manifest_path(&app_data_dir);
    let previous_manifest = read_deployment_manifest(&manifest_path, &game.root)?;
    match (fs::symlink_metadata(&live_path), previous_manifest.as_ref()) {
        (Ok(metadata), Some(manifest)) => {
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err("The managed plugin destination is not a regular directory.".to_owned());
            }
            verify_tree(&live_path, &manifest.files)?;
        }
        (Ok(_), None) => {
            return Err("BepInEx/plugins/UNKNOWN-CU already exists but is not managed by this application. It was preserved.".to_owned());
        }
        (Err(error), _) if error.kind() == std::io::ErrorKind::NotFound => {}
        (Err(error), _) => {
            return Err(format!(
                "Could not inspect the managed plugin directory: {error}"
            ))
        }
    }

    let operation_id = new_id("deploy");
    let staging_directory = format!(".unknown-cu-staging-{operation_id}");
    let backup_directory = previous_manifest
        .as_ref()
        .map(|_| format!(".unknown-cu-backup-{operation_id}"));
    let staging_path = plugins_root.join(&staging_directory);
    let backup_path = backup_directory
        .as_ref()
        .map(|directory| plugins_root.join(directory));
    let backup_saved = if let Some(previous) = &previous_manifest {
        let history_root = ensure_app_directory(&app_data_dir, &["backups", "mod-deployments"])?;
        let history_path = history_root.join(&operation_id);
        copy_tree(&live_path, &history_path)?;
        if let Err(error) = verify_tree(&history_path, &previous.files) {
            let _ = fs::remove_dir_all(&history_path);
            return Err(error);
        }
        true
    } else {
        false
    };

    let next_manifest = DeploymentManifest {
        game_root: game.root.to_string_lossy().into_owned(),
        profile_id: profile_id.to_owned(),
        profile_name: profile_name.clone(),
        deployed_at: unix_timestamp(),
        files,
    };

    if let Err(error) = fs::create_dir(&staging_path) {
        if backup_saved {
            let history_path = app_data_dir
                .join("backups")
                .join("mod-deployments")
                .join(&operation_id);
            let _ = fs::remove_dir_all(history_path);
        }
        return Err(format!(
            "Could not create the profile staging directory: {error}"
        ));
    }
    let build_result = (|| {
        for (source, file) in payloads.iter().zip(&next_manifest.files) {
            let target = safe_relative_path(&staging_path, &file.relative_path)?;
            let parent = target
                .parent()
                .ok_or_else(|| "A staged plugin file has no parent directory.".to_owned())?;
            fs::create_dir_all(parent)
                .map_err(|error| format!("Could not create a plugin subfolder: {error}"))?;
            fs::copy(source, &target)
                .map_err(|error| format!("Could not stage a mod file: {error}"))?;
            if hash_file(&target)? != file.sha256 {
                return Err(format!(
                    "Staged mod file integrity check failed: {}",
                    file.relative_path
                ));
            }
        }
        verify_tree(&staging_path, &next_manifest.files)
    })();
    if let Err(error) = build_result {
        let _ = fs::remove_dir_all(&staging_path);
        if backup_saved {
            let history_path = app_data_dir
                .join("backups")
                .join("mod-deployments")
                .join(&operation_id);
            let _ = fs::remove_dir_all(history_path);
        }
        return Err(error);
    }

    let journal = DeploymentJournal {
        game_root: game.root.to_string_lossy().into_owned(),
        staging_directory,
        backup_directory,
        previous_manifest,
        next_manifest: next_manifest.clone(),
    };
    if let Err(error) = write_json_new(&deployment_journal_path(&app_data_dir), &journal) {
        let _ = fs::remove_dir_all(&staging_path);
        if backup_saved {
            let history_path = app_data_dir
                .join("backups")
                .join("mod-deployments")
                .join(&operation_id);
            let _ = fs::remove_dir_all(history_path);
        }
        return Err(error);
    }

    if live_path.exists() {
        let backup_path = backup_path
            .as_ref()
            .ok_or_else(|| "Could not prepare the previous profile backup.".to_owned())?;
        if let Err(error) = fs::rename(&live_path, backup_path) {
            let _ = recover_pending(&game, &app_data_dir);
            return Err(format!(
                "Could not stage the previous profile files: {error}"
            ));
        }
    }
    if let Err(error) = fs::rename(&staging_path, &live_path) {
        let recovery = recover_pending(&game, &app_data_dir);
        return Err(match recovery {
            Ok(()) => format!("Could not install the new profile files: {error}"),
            Err(recovery_error) => format!("Could not install the new profile files: {error}. Rollback is pending: {recovery_error}"),
        });
    }
    if let Err(error) = verify_tree(&live_path, &next_manifest.files) {
        let recovery = recover_pending(&game, &app_data_dir);
        return Err(match recovery {
            Ok(()) => error,
            Err(recovery_error) => format!("{error}. Rollback is pending: {recovery_error}"),
        });
    }
    if let Err(error) = write_json_replace(&manifest_path, &next_manifest) {
        let recovery = recover_pending(&game, &app_data_dir);
        return Err(match recovery {
            Ok(()) => error,
            Err(recovery_error) => format!("{error}. Rollback is pending: {recovery_error}"),
        });
    }
    if let Err(error) = write_commit_marker(&deployment_commit_path(&app_data_dir)) {
        let recovery = recover_pending(&game, &app_data_dir);
        return Err(match recovery {
            Ok(()) => error,
            Err(recovery_error) => format!("{error}. Rollback is pending: {recovery_error}"),
        });
    }
    finish_committed(&plugins_root, &app_data_dir, &journal)?;
    manager::log_deployment(
        connection,
        &profile_name,
        mods.len(),
        next_manifest.files.len(),
    );
    tracing::info!(profile = %profile_name, mods = mods.len(), files = next_manifest.files.len(), game = %game.root.display(), "active mod profile applied");

    Ok(DeploymentResult {
        profile_id: profile_id.to_owned(),
        profile_name,
        mod_count: mods.len(),
        file_count: next_manifest.files.len(),
        backup_saved,
    })
}

fn enabled_mods(
    connection: &Connection,
    profile_id: &str,
) -> Result<Vec<(String, String)>, String> {
    let mut statement = connection
        .prepare(
            "SELECT m.id, m.metadata_json FROM profile_mods pm
             JOIN mods m ON m.id = pm.mod_id
             WHERE pm.profile_id = ?1 AND pm.enabled = 1
             ORDER BY m.name COLLATE NOCASE",
        )
        .map_err(|error| format!("Could not read the active profile mods: {error}"))?;
    let rows = statement
        .query_map([profile_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|error| format!("Could not query the active profile mods: {error}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("Could not read an active profile mod: {error}"))
}

fn ensure_plugins_directory(game_root: &Path) -> Result<PathBuf, String> {
    let canonical_root = game_root
        .canonicalize()
        .map_err(|error| format!("Could not resolve the game folder: {error}"))?;
    let mut current = canonical_root.clone();
    for part in ["BepInEx", "plugins"] {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(format!(
                    "The loader directory is not safe to use: {}",
                    current.display()
                ))
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|error| {
                    format!("Could not create the BepInEx plugin folder: {error}")
                })?;
            }
            Err(error) => {
                return Err(format!(
                    "Could not inspect the BepInEx plugin folder: {error}"
                ))
            }
        }
        let resolved = current
            .canonicalize()
            .map_err(|error| format!("Could not resolve the BepInEx plugin folder: {error}"))?;
        if !resolved.starts_with(&canonical_root) {
            return Err(
                "The BepInEx plugin folder resolves outside the game directory.".to_owned(),
            );
        }
    }
    Ok(current)
}

fn ensure_app_directory(root: &Path, components: &[&str]) -> Result<PathBuf, String> {
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("Could not resolve application data: {error}"))?;
    let mut current = canonical_root.clone();
    for component in components {
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(format!(
                    "{} is not a regular application data directory.",
                    current.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|error| {
                    format!("Could not create application data folder: {error}")
                })?;
            }
            Err(error) => {
                return Err(format!(
                    "Could not inspect application data folder: {error}"
                ))
            }
        }
        let resolved = current
            .canonicalize()
            .map_err(|error| format!("Could not resolve application data folder: {error}"))?;
        if !resolved.starts_with(&canonical_root) {
            return Err(
                "An application data folder resolves outside the application directory.".to_owned(),
            );
        }
        current = resolved;
    }
    Ok(current)
}

fn safe_library_file(app_data_dir: &Path, mod_id: &str, relative: &str) -> Result<PathBuf, String> {
    let normalized = archive::validate_archive_path(relative)?;
    let app_data_root = app_data_dir
        .canonicalize()
        .map_err(|error| format!("Could not resolve application data: {error}"))?;
    let mods_root = app_data_root
        .join("mods")
        .canonicalize()
        .map_err(|error| format!("Could not resolve the local mod library: {error}"))?;
    if !mods_root.starts_with(&app_data_root) {
        return Err("The local mod library resolves outside application data.".to_owned());
    }
    let mod_root = mods_root.join(mod_id);
    let mod_metadata = fs::symlink_metadata(&mod_root)
        .map_err(|error| format!("Could not inspect stored mod files: {error}"))?;
    if mod_metadata.file_type().is_symlink() || !mod_metadata.is_dir() {
        return Err("The mod library entry is not a regular directory.".to_owned());
    }
    let library_root = mod_root.join("payload");
    let payload_metadata = fs::symlink_metadata(&library_root)
        .map_err(|error| format!("Could not inspect stored mod files: {error}"))?;
    if payload_metadata.file_type().is_symlink() || !payload_metadata.is_dir() {
        return Err("The mod payload is not a regular directory.".to_owned());
    }
    let library_root = library_root
        .canonicalize()
        .map_err(|error| format!("Could not resolve stored mod files: {error}"))?;
    if !library_root.starts_with(&mods_root) {
        return Err("The stored mod payload resolves outside the local library.".to_owned());
    }
    let target = library_root.join(normalized);
    let canonical_target = target
        .canonicalize()
        .map_err(|error| format!("A stored mod file is missing: {error}"))?;
    if !canonical_target.starts_with(&library_root) || !canonical_target.is_file() {
        return Err("A stored mod file resolves outside its private library directory.".to_owned());
    }
    let metadata = fs::symlink_metadata(&target)
        .map_err(|error| format!("Could not inspect a stored mod file: {error}"))?;
    if metadata.file_type().is_symlink() {
        return Err("A stored mod file was replaced with a symbolic link.".to_owned());
    }
    Ok(canonical_target)
}

fn safe_relative_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let normalized = archive::validate_archive_path(relative)?;
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("Could not resolve the staging directory: {error}"))?;
    let target = canonical_root.join(&normalized);
    let parent = target
        .parent()
        .ok_or_else(|| "A mod file has no parent directory.".to_owned())?;
    let relative_parent = parent
        .strip_prefix(&canonical_root)
        .map_err(|_| "A mod file escaped the staging directory.".to_owned())?;
    let mut current = canonical_root;
    for part in relative_parent.components() {
        let Component::Normal(part) = part else {
            return Err("A mod file contains an unsafe path component.".to_owned());
        };
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err("A mod file path crosses an unsafe directory.".to_owned())
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("Could not inspect a staged mod directory: {error}")),
        }
    }
    Ok(target)
}

fn verify_tree(root: &Path, files: &[DeploymentFile]) -> Result<(), String> {
    let mut expected = HashMap::new();
    for file in files {
        let normalized = archive::validate_archive_path(&file.relative_path)?;
        if expected
            .insert(
                normalized.to_ascii_lowercase(),
                (normalized, file.sha256.clone()),
            )
            .is_some()
        {
            return Err("The deployment manifest contains duplicate file paths.".to_owned());
        }
    }
    let mut seen = HashSet::new();
    verify_directory(root, root, &expected, &mut seen)?;
    if seen.len() != expected.len() {
        return Err("A managed deployment file is missing and was preserved.".to_owned());
    }
    Ok(())
}

fn verify_directory(
    root: &Path,
    directory: &Path,
    expected: &HashMap<String, (String, String)>,
    seen: &mut HashSet<String>,
) -> Result<(), String> {
    for entry in fs::read_dir(directory)
        .map_err(|error| format!("Could not read the managed plugin directory: {error}"))?
    {
        let entry =
            entry.map_err(|error| format!("Could not inspect a managed plugin entry: {error}"))?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("Could not inspect a managed plugin entry: {error}"))?;
        if metadata.file_type().is_symlink() {
            return Err(
                "A symbolic link was found in the managed plugin directory and was preserved."
                    .to_owned(),
            );
        }
        if metadata.is_dir() {
            verify_directory(root, &path, expected, seen)?;
            continue;
        }
        if !metadata.is_file() {
            return Err(
                "A non-file entry was found in the managed plugin directory and was preserved."
                    .to_owned(),
            );
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| "A managed plugin file escaped its deployment directory.".to_owned())?
            .to_string_lossy()
            .replace('\\', "/");
        let key = relative.to_ascii_lowercase();
        let Some((_, expected_hash)) = expected.get(&key) else {
            return Err(format!("An unmanaged file was found in the application-owned plugin folder and was preserved: {relative}"));
        };
        if hash_file(&path)? != *expected_hash {
            return Err(format!(
                "A deployed mod file was modified and was preserved: {relative}"
            ));
        }
        seen.insert(key);
    }
    Ok(())
}

fn recover_pending(
    game: &installation::ValidatedGameDirectory,
    app_data_dir: &Path,
) -> Result<(), String> {
    let journal_path = deployment_journal_path(app_data_dir);
    let commit_path = deployment_commit_path(app_data_dir);
    let journal_bytes = read_regular_file(
        &journal_path,
        16 * 1024 * 1024,
        "deployment recovery journal",
    )?;
    let committed = read_regular_file(&commit_path, 64, "deployment commit marker")?.is_some();
    let Some(journal_bytes) = journal_bytes else {
        if committed {
            fs::remove_file(commit_path).map_err(|error| {
                format!("Could not clear the completed deployment marker: {error}")
            })?;
        }
        return Ok(());
    };
    let journal: DeploymentJournal = serde_json::from_slice(&journal_bytes)
        .map_err(|error| format!("The deployment recovery journal is invalid: {error}"))?;
    if journal.game_root != game.root.to_string_lossy() {
        return Err("A pending profile deployment belongs to a different game folder.".to_owned());
    }
    let plugins_root = ensure_plugins_directory(&game.root)?;
    let staging = transaction_child(
        &plugins_root,
        &journal.staging_directory,
        ".unknown-cu-staging-",
    )?;
    let backup = journal
        .backup_directory
        .as_deref()
        .map(|name| transaction_child(&plugins_root, name, ".unknown-cu-backup-"))
        .transpose()?;
    let live = plugins_root.join(DEPLOYMENT_DIRECTORY);

    if committed {
        verify_tree(&live, &journal.next_manifest.files)?;
        if let Some(backup) = backup {
            if backup.exists() {
                let previous = journal.previous_manifest.as_ref().ok_or_else(|| {
                    "A deployment backup has no ownership record and was preserved.".to_owned()
                })?;
                verify_tree(&backup, &previous.files)?;
            }
            remove_owned_directory(&plugins_root, &backup)?;
        }
        if staging.exists() {
            verify_tree(&staging, &journal.next_manifest.files)?;
        }
        remove_owned_directory(&plugins_root, &staging)?;
        fs::remove_file(&journal_path)
            .and_then(|_| fs::remove_file(&commit_path))
            .map_err(|error| format!("Could not finish the committed deployment: {error}"))?;
        return Ok(());
    }

    match (backup.as_ref(), journal.previous_manifest.as_ref()) {
        (Some(backup), Some(previous)) if backup.exists() => {
            if live.exists() {
                verify_tree(&live, &journal.next_manifest.files)?;
                remove_owned_directory(&plugins_root, &live)?;
            }
            verify_tree(backup, &previous.files)?;
            fs::rename(backup, &live)
                .map_err(|error| format!("Could not restore the previous mod profile: {error}"))?;
        }
        (None, None) => {
            if live.exists() {
                verify_tree(&live, &journal.next_manifest.files)?;
                remove_owned_directory(&plugins_root, &live)?;
            }
        }
        (Some(_), Some(previous)) if live.exists() => verify_tree(&live, &previous.files)?,
        (Some(_), Some(_)) => {
            return Err(
                "The previous profile backup is missing; game files were left untouched."
                    .to_owned(),
            );
        }
        _ => {
            return Err(
                "The deployment journal does not contain a valid rollback state.".to_owned(),
            )
        }
    }
    remove_owned_directory(&plugins_root, &staging)?;
    restore_manifest(app_data_dir, &journal)?;
    fs::remove_file(&journal_path)
        .map_err(|error| format!("Could not clear the recovered deployment journal: {error}"))?;
    tracing::warn!(game = %game.root.display(), "an interrupted profile deployment was rolled back");
    Ok(())
}

fn finish_committed(
    plugins_root: &Path,
    app_data_dir: &Path,
    journal: &DeploymentJournal,
) -> Result<(), String> {
    verify_tree(
        &plugins_root.join(DEPLOYMENT_DIRECTORY),
        &journal.next_manifest.files,
    )?;
    if let Some(name) = &journal.backup_directory {
        let backup = transaction_child(plugins_root, name, ".unknown-cu-backup-")?;
        if backup.exists() {
            if let Some(previous) = &journal.previous_manifest {
                verify_tree(&backup, &previous.files)?;
            } else {
                return Err(
                    "The deployment backup has no ownership record and was preserved.".to_owned(),
                );
            }
        }
        remove_owned_directory(plugins_root, &backup)?;
    }
    let staging = transaction_child(
        plugins_root,
        &journal.staging_directory,
        ".unknown-cu-staging-",
    )?;
    if staging.exists() {
        verify_tree(&staging, &journal.next_manifest.files)?;
    }
    remove_owned_directory(plugins_root, &staging)?;
    let journal_path = deployment_journal_path(app_data_dir);
    let commit_path = deployment_commit_path(app_data_dir);
    fs::remove_file(&journal_path)
        .and_then(|_| fs::remove_file(&commit_path))
        .map_err(|error| {
            format!("Deployment completed, but its recovery record could not be cleared: {error}")
        })
}

fn transaction_child(root: &Path, name: &str, prefix: &str) -> Result<PathBuf, String> {
    let suffix = name
        .strip_prefix(prefix)
        .and_then(|suffix| suffix.strip_prefix("deploy-"));
    if !suffix.is_some_and(|suffix| {
        !suffix.is_empty()
            && suffix
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    }) {
        return Err("A deployment recovery path is invalid.".to_owned());
    }
    Ok(root.join(name))
}

fn remove_owned_directory(root: &Path, directory: &Path) -> Result<(), String> {
    match fs::symlink_metadata(directory) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => Err(
            "A deployment recovery path is not a regular directory; it was preserved.".to_owned(),
        ),
        Ok(_) => {
            let root = root
                .canonicalize()
                .map_err(|error| format!("Could not resolve the plugin folder: {error}"))?;
            let resolved = directory.canonicalize().map_err(|error| {
                format!("Could not resolve the deployment recovery folder: {error}")
            })?;
            if !resolved.starts_with(root) {
                return Err("A deployment recovery folder escaped the plugin folder.".to_owned());
            }
            fs::remove_dir_all(directory)
                .map_err(|error| format!("Could not clean a deployment recovery folder: {error}"))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "Could not inspect a deployment recovery folder: {error}"
        )),
    }
}

fn read_deployment_manifest(
    path: &Path,
    game_root: &Path,
) -> Result<Option<DeploymentManifest>, String> {
    let Some(bytes) = read_regular_file(path, 16 * 1024 * 1024, "applied profile record")? else {
        return Ok(None);
    };
    let manifest: DeploymentManifest = serde_json::from_slice(&bytes)
        .map_err(|error| format!("The applied profile record is invalid: {error}"))?;
    if manifest.game_root != game_root.to_string_lossy() {
        return Err(
            "The applied profile record belongs to a different game installation.".to_owned(),
        );
    }
    Ok(Some(manifest))
}

fn read_regular_file(path: &Path, max_bytes: u64, label: &str) -> Result<Option<Vec<u8>>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Could not inspect the {label}: {error}")),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > max_bytes {
        return Err(format!(
            "The {label} is not a regular file or is too large."
        ));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    File::open(path)
        .and_then(|file| file.take(max_bytes + 1).read_to_end(&mut bytes))
        .map_err(|error| format!("Could not read the {label}: {error}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err(format!("The {label} is too large."));
    }
    Ok(Some(bytes))
}

fn restore_manifest(app_data_dir: &Path, journal: &DeploymentJournal) -> Result<(), String> {
    let path = deployment_manifest_path(app_data_dir);
    match &journal.previous_manifest {
        Some(manifest) => write_json_replace(&path, manifest),
        None => match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!(
                "Could not restore the previous profile record: {error}"
            )),
        },
    }
}

fn write_json_new(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let contents = serde_json::to_vec(value)
        .map_err(|error| format!("Could not encode the deployment recovery record: {error}"))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("Could not create the deployment recovery record: {error}"))?;
    file.write_all(&contents)
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("Could not save the deployment recovery record: {error}"))
}

fn write_json_replace(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let contents = serde_json::to_vec_pretty(value)
        .map_err(|error| format!("Could not encode the applied profile record: {error}"))?;
    let parent = path
        .parent()
        .ok_or_else(|| "The applied profile record has no parent directory.".to_owned())?;
    let temporary = parent.join(format!("{}.tmp", new_id("manifest")));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| format!("Could not create a temporary profile record: {error}"))?;
    file.write_all(&contents)
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("Could not save the temporary profile record: {error}"))?;
    drop(file);
    if path.exists() {
        fs::remove_file(path)
            .map_err(|error| format!("Could not replace the previous profile record: {error}"))?;
    }
    fs::rename(&temporary, path)
        .map_err(|error| format!("Could not commit the applied profile record: {error}"))
}

fn write_commit_marker(path: &Path) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("Could not commit profile deployment: {error}"))?;
    file.write_all(b"committed")
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("Could not persist profile deployment state: {error}"))
}

fn copy_tree(source: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir(destination)
        .map_err(|error| format!("Could not reserve mod profile backup storage: {error}"))?;
    if let Err(error) = copy_directory_contents(source, destination) {
        let _ = fs::remove_dir_all(destination);
        return Err(error);
    }
    Ok(())
}

fn copy_directory_contents(source: &Path, destination: &Path) -> Result<(), String> {
    for entry in fs::read_dir(source)
        .map_err(|error| format!("Could not read the previous mod profile: {error}"))?
    {
        let entry = entry
            .map_err(|error| format!("Could not inspect the previous mod profile: {error}"))?;
        let source_path = entry.path();
        let metadata = fs::symlink_metadata(&source_path)
            .map_err(|error| format!("Could not inspect a previous profile file: {error}"))?;
        if metadata.file_type().is_symlink() {
            return Err(
                "A symbolic link was found in the previous profile; it was preserved.".to_owned(),
            );
        }
        let destination_path = destination.join(entry.file_name());
        if metadata.is_dir() {
            fs::create_dir(&destination_path)
                .map_err(|error| format!("Could not create a profile backup folder: {error}"))?;
            copy_directory_contents(&source_path, &destination_path)?;
        } else if metadata.is_file() {
            fs::copy(&source_path, &destination_path)
                .map_err(|error| format!("Could not back up a previous profile file: {error}"))?;
        } else {
            return Err(
                "The previous profile contains a special file; it was preserved.".to_owned(),
            );
        }
    }
    Ok(())
}

fn hash_file(path: &Path) -> Result<String, String> {
    let mut file =
        File::open(path).map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("Could not verify {}: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(to_hex(&hasher.finalize()))
}

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

fn valid_mod_id(value: &str) -> bool {
    value.strip_prefix("mod-").is_some_and(|suffix| {
        !suffix.is_empty()
            && suffix
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    })
}

fn deployment_manifest_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("mods").join("deployment.json")
}

fn deployment_journal_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir
        .join("mods")
        .join("deployment.transaction.json")
}

fn deployment_commit_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("mods").join("deployment.committed")
}

fn unix_timestamp() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs().to_string())
        .unwrap_or_else(|_| "0".to_owned())
}

#[cfg(test)]
mod tests {
    use super::{to_hex, verify_tree, DeploymentFile};
    use sha2::{Digest, Sha256};
    use std::{fs, path::Path};

    fn fixture_file(root: &Path, relative_path: &str, contents: &[u8]) -> DeploymentFile {
        let target = root.join(relative_path);
        fs::create_dir_all(target.parent().expect("fixture has a parent"))
            .expect("fixture directories should be created");
        fs::write(target, contents).expect("fixture file should be written");
        DeploymentFile {
            relative_path: relative_path.to_owned(),
            sha256: to_hex(&Sha256::digest(contents)),
        }
    }

    #[test]
    fn deployment_verification_accepts_only_manifest_files_with_matching_hashes() {
        let directory =
            tempfile::tempdir().expect("temporary deployment folder should be available");
        let manifest_file = fixture_file(
            directory.path(),
            "mod-1/payload/plugin.dll",
            b"verified plugin",
        );

        assert!(verify_tree(directory.path(), &[manifest_file]).is_ok());
    }

    #[test]
    fn deployment_verification_rejects_modified_and_unlisted_files() {
        let directory =
            tempfile::tempdir().expect("temporary deployment folder should be available");
        let manifest_file = fixture_file(
            directory.path(),
            "mod-1/payload/plugin.dll",
            b"verified plugin",
        );
        fs::write(
            directory.path().join("mod-1/payload/plugin.dll"),
            b"changed plugin",
        )
        .expect("fixture should be modified");
        assert!(verify_tree(directory.path(), &[manifest_file.clone()]).is_err());

        fs::write(
            directory.path().join("mod-1/payload/plugin.dll"),
            b"verified plugin",
        )
        .expect("fixture should be restored");
        fs::write(directory.path().join("extra.dll"), b"unowned")
            .expect("unlisted fixture should be written");
        assert!(verify_tree(directory.path(), &[manifest_file]).is_err());
    }

    #[test]
    fn applies_active_profile_transactionally_and_preserves_modified_deployments() {
        use super::apply_active_profile;
        use crate::{
            game::installation::GAME_EXECUTABLE,
            mods::{
                importer::{ModImportFile, ModManifest},
                manager::{record_import, set_mod_enabled, workspace, DEFAULT_PROFILE_ID},
            },
            storage::database,
        };
        use std::{fs, path::Path};

        let directory =
            tempfile::tempdir().expect("temporary application directory should be available");
        let game_root = directory.path().join("game");
        fs::create_dir_all(&game_root).expect("game folder should be created");

        let mut executable = vec![0_u8; 70];
        executable[0..2].copy_from_slice(b"MZ");
        executable[0x3c..0x40].copy_from_slice(&64_u32.to_le_bytes());
        executable[64..68].copy_from_slice(b"PE\0\0");
        executable[68..70].copy_from_slice(&0x8664_u16.to_le_bytes());
        fs::write(game_root.join(GAME_EXECUTABLE), executable)
            .expect("fake x64 game executable should be written");
        let mono_marker = game_root.join("CasualtiesUnknown_Data/Managed/Assembly-CSharp.dll");
        fs::create_dir_all(mono_marker.parent().expect("Mono marker has a parent"))
            .expect("Mono runtime folder should be created");
        fs::write(&mono_marker, b"mono runtime marker")
            .expect("Mono runtime marker should be written");
        for relative in [
            "BepInEx/core/BepInEx.dll",
            "BepInEx/core/BepInEx.Preloader.dll",
            "doorstop_config.ini",
            "winhttp.dll",
        ] {
            let marker = game_root.join(relative);
            fs::create_dir_all(marker.parent().expect("marker should have a parent"))
                .expect("loader marker directory should be created");
            fs::write(marker, b"loader marker").expect("loader marker should be written");
        }

        let database_path = directory.path().join("unknown.sqlite3");
        database::initialize(&database_path).expect("database should initialize");
        let mut connection = database::open(&database_path).expect("database should open");
        workspace(&connection, None).expect("Vanilla profile should be created");
        database::write_setting(&mut connection, "game_path", &game_root.to_string_lossy())
            .expect("game path should save");

        let mod_id = "mod-a1";
        let mod_root = directory.path().join("mods").join(mod_id).join("payload");
        fs::create_dir_all(&mod_root).expect("mod payload should be created");
        let mod_bytes = b"mod plugin payload";
        fs::write(mod_root.join("plugin.dll"), mod_bytes).expect("mod file should be written");
        let manifest = ModManifest {
            description: String::new(),
            source_archive: "fixture.zip".to_owned(),
            source_sha256: "fixture-hash".to_owned(),
            imported_at: "0".to_owned(),
            unpacked_bytes: mod_bytes.len() as u64,
            files: vec![ModImportFile {
                path: "plugin.dll".to_owned(),
                size: mod_bytes.len() as u64,
                sha256: to_hex(&Sha256::digest(mod_bytes)),
            }],
        };
        let metadata = serde_json::to_string(&manifest).expect("manifest should serialize");
        record_import(
            &mut connection,
            mod_id,
            "Fixture mod",
            None,
            None,
            DEFAULT_PROFILE_ID,
            &metadata,
        )
        .expect("fixture mod should enter the default profile");

        let first = apply_active_profile(&connection, directory.path(), DEFAULT_PROFILE_ID)
            .expect("active profile should apply");
        assert_eq!(first.mod_count, 1);
        assert_eq!(first.file_count, 1);
        let deployed_file = game_root.join("BepInEx/plugins/UNKNOWN-CU/mod-a1/payload/plugin.dll");
        assert_eq!(
            fs::read(&deployed_file).expect("deployed file should exist"),
            mod_bytes
        );

        fs::write(&deployed_file, b"user changed this file").expect("deployed file should change");
        assert!(apply_active_profile(&connection, directory.path(), DEFAULT_PROFILE_ID).is_err());
        assert_eq!(
            fs::read(&deployed_file).expect("modified file should be preserved"),
            b"user changed this file"
        );

        fs::write(&deployed_file, mod_bytes).expect("deployed file should be restored");
        set_mod_enabled(&connection, DEFAULT_PROFILE_ID, mod_id, false)
            .expect("mod should be disabled in the active profile");
        let vanilla = apply_active_profile(&connection, directory.path(), DEFAULT_PROFILE_ID)
            .expect("updated profile should apply");
        assert_eq!(vanilla.mod_count, 0);
        assert_eq!(vanilla.file_count, 0);
        assert!(vanilla.backup_saved);
        assert!(Path::new(&game_root.join("BepInEx/plugins/UNKNOWN-CU")).is_dir());

        let history = directory.path().join("backups/mod-deployments");
        assert!(fs::read_dir(history)
            .expect("backup history should exist")
            .next()
            .is_some());
    }
}

fn is_installer_file(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "exe" | "msi" | "bat" | "cmd" | "ps1" | "com" | "scr" | "vbs"
            )
        })
}
