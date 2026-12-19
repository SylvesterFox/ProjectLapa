use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::Write,
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    archive::{self, ArchiveFile},
    provider::InstallPlan,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedManifest {
    pub provider_id: String,
    pub game_root: String,
    pub version: String,
    pub files: Vec<ManagedFile>,
    pub created_directories: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedFile {
    pub relative_path: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TransactionJournal {
    previous_manifest: Option<ManagedManifest>,
    operations: Vec<JournalOperation>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JournalOperation {
    relative_path: String,
    old_sha256: Option<String>,
    new_sha256: Option<String>,
    backup_path: Option<String>,
}

pub fn manifest_path(app_data_dir: &Path, game_root: &Path) -> PathBuf {
    app_data_dir
        .join("loaders")
        .join("bepinex")
        .join(game_key(game_root))
        .join("manifest.json")
}

pub fn read_manifest(
    app_data_dir: &Path,
    game_root: &Path,
) -> Result<Option<ManagedManifest>, String> {
    let path = manifest_path(app_data_dir, game_root);
    if !path.is_file() {
        return Ok(None);
    }
    let contents = fs::read(&path)
        .map_err(|error| format!("Could not read the managed loader manifest: {error}"))?;
    let manifest: ManagedManifest = serde_json::from_slice(&contents)
        .map_err(|error| format!("The managed loader manifest is invalid: {error}"))?;
    if manifest.provider_id != "bepinex" || manifest.game_root != game_root.to_string_lossy() {
        return Err(
            "The managed loader manifest does not match the selected game folder.".to_owned(),
        );
    }
    Ok(Some(manifest))
}

pub fn plan(
    game_root: &Path,
    app_data_dir: &Path,
    files: &[ArchiveFile],
    version: &str,
    archive_name: &str,
    sha256: &str,
) -> Result<InstallPlan, String> {
    let manifest = read_manifest(app_data_dir, game_root)?;
    let old_files: HashMap<_, _> = manifest
        .as_ref()
        .into_iter()
        .flat_map(|manifest| manifest.files.iter())
        .map(|file| (file.relative_path.as_str(), file.sha256.as_str()))
        .collect();
    let mut conflicts = Vec::new();
    let mut unpacked_bytes = 0_u64;
    for file in files {
        unpacked_bytes = unpacked_bytes.saturating_add(file.contents.len() as u64);
        let target = safe_game_path(game_root, &file.relative_path)?;
        match fs::symlink_metadata(&target) {
            Ok(metadata) => {
                if !metadata.file_type().is_file() {
                    conflicts.push(format!("{} (not a regular file)", file.relative_path));
                    continue;
                }
                if let Some(expected_hash) = old_files.get(file.relative_path.as_str()) {
                    let current_hash = hash_file(&target)?;
                    if current_hash != *expected_hash {
                        conflicts.push(format!(
                            "{} (managed file was modified)",
                            file.relative_path
                        ));
                    }
                } else {
                    conflicts.push(file.relative_path.clone());
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("Could not inspect {}: {error}", file.relative_path)),
        }
    }
    for managed in manifest.iter().flat_map(|manifest| manifest.files.iter()) {
        if files.iter().any(|file| {
            file.relative_path
                .eq_ignore_ascii_case(&managed.relative_path)
        }) {
            continue;
        }
        let target = safe_game_path(game_root, &managed.relative_path)?;
        match fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.file_type().is_file() => {
                if hash_file(&target)? != managed.sha256 {
                    conflicts.push(format!(
                        "{} (managed file was modified)",
                        managed.relative_path
                    ));
                }
            }
            Ok(_) => conflicts.push(format!("{} (not a regular file)", managed.relative_path)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "Could not inspect {}: {error}",
                    managed.relative_path
                ));
            }
        }
    }

    Ok(InstallPlan {
        plan_id: operation_id(),
        provider_id: "bepinex".to_owned(),
        version: version.to_owned(),
        archive_name: archive_name.to_owned(),
        sha256: sha256.to_owned(),
        file_count: files.len(),
        unpacked_bytes,
        files: files
            .iter()
            .map(|file| file.relative_path.clone())
            .collect(),
        conflicts,
        is_update: manifest.is_some(),
    })
}

pub fn install_or_update(
    game_root: &Path,
    app_data_dir: &Path,
    files: &[ArchiveFile],
    version: &str,
) -> Result<ManagedManifest, String> {
    recover_pending(game_root, app_data_dir)?;
    let previous_manifest = read_manifest(app_data_dir, game_root)?;
    let old_files: HashMap<_, _> = previous_manifest
        .as_ref()
        .into_iter()
        .flat_map(|manifest| manifest.files.iter())
        .map(|file| (file.relative_path.as_str(), file.sha256.as_str()))
        .collect();
    let new_files: HashMap<_, _> = files
        .iter()
        .map(|file| (file.relative_path.as_str(), file))
        .collect();
    let mut all_paths = HashSet::new();
    all_paths.extend(old_files.keys().copied());
    all_paths.extend(new_files.keys().copied());

    let operation_id = operation_id();
    let backup_prefix = format!(
        "backups/loaders/bepinex/{}/{operation_id}",
        game_key(game_root)
    );
    let mut operations = Vec::new();
    for relative_path in all_paths {
        let target = safe_game_path(game_root, relative_path)?;
        let old_sha256 = old_files
            .get(relative_path)
            .map(|value| (*value).to_owned());
        let new_sha256 = new_files.get(relative_path).map(|file| file.sha256.clone());
        let backup_path = match fs::symlink_metadata(&target) {
            Ok(metadata) => {
                if !metadata.file_type().is_file() {
                    return Err(format!(
                        "Refusing to replace non-file path: {relative_path}"
                    ));
                }
                let expected_old = old_sha256.as_deref().ok_or_else(|| {
                    format!("Refusing to overwrite an unmanaged game file: {relative_path}")
                })?;
                let actual = hash_file(&target)?;
                if actual != expected_old {
                    return Err(format!(
                        "Managed file changed since installation: {relative_path}"
                    ));
                }
                let backup = format!("{backup_prefix}/{relative_path}");
                let backup_file = app_data_path(app_data_dir, &backup)?;
                if let Some(parent) = backup_file.parent() {
                    fs::create_dir_all(parent).map_err(|error| {
                        format!("Could not create loader backup directory: {error}")
                    })?;
                }
                fs::copy(&target, &backup_file)
                    .map_err(|error| format!("Could not back up {relative_path}: {error}"))?;
                if hash_file(&backup_file)? != expected_old {
                    return Err(format!("Backup verification failed for {relative_path}"));
                }
                Some(backup)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(format!("Could not inspect {relative_path}: {error}")),
        };
        operations.push(JournalOperation {
            relative_path: relative_path.to_owned(),
            old_sha256,
            new_sha256,
            backup_path,
        });
    }

    let mut created_directories = previous_manifest
        .as_ref()
        .map(|manifest| manifest.created_directories.clone())
        .unwrap_or_default();
    let mut created_seen: HashSet<String> = created_directories.iter().cloned().collect();
    for file in files {
        collect_missing_directories(
            game_root,
            &file.relative_path,
            &mut created_directories,
            &mut created_seen,
        )?;
    }

    let next_manifest = ManagedManifest {
        provider_id: "bepinex".to_owned(),
        game_root: game_root.to_string_lossy().into_owned(),
        version: version.to_owned(),
        files: files
            .iter()
            .map(|file| ManagedFile {
                relative_path: file.relative_path.clone(),
                sha256: file.sha256.clone(),
            })
            .collect(),
        created_directories,
    };
    let journal = TransactionJournal {
        previous_manifest,
        operations,
    };

    run_transaction(
        game_root,
        app_data_dir,
        journal,
        Some(&next_manifest),
        files,
    )?;
    Ok(next_manifest)
}

pub fn uninstall(game_root: &Path, app_data_dir: &Path) -> Result<(), String> {
    recover_pending(game_root, app_data_dir)?;
    let manifest = read_manifest(app_data_dir, game_root)?.ok_or_else(|| {
        "BepInEx was not installed by UNKNOWN, so it cannot be safely removed.".to_owned()
    })?;
    let operation_id = operation_id();
    let backup_prefix = format!(
        "backups/loaders/bepinex/{}/{operation_id}",
        game_key(game_root)
    );
    let mut operations = Vec::new();
    for file in &manifest.files {
        let target = safe_game_path(game_root, &file.relative_path)?;
        let metadata = fs::symlink_metadata(&target).map_err(|error| {
            format!(
                "Could not inspect managed file {}: {error}",
                file.relative_path
            )
        })?;
        if !metadata.file_type().is_file() {
            return Err(format!(
                "Refusing to remove non-file path: {}",
                file.relative_path
            ));
        }
        if hash_file(&target)? != file.sha256 {
            return Err(format!(
                "Managed file changed since installation; it was preserved: {}",
                file.relative_path
            ));
        }
        let backup = format!("{backup_prefix}/{}", file.relative_path);
        let backup_file = app_data_path(app_data_dir, &backup)?;
        if let Some(parent) = backup_file.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("Could not create loader backup directory: {error}"))?;
        }
        fs::copy(&target, &backup_file)
            .map_err(|error| format!("Could not back up {}: {error}", file.relative_path))?;
        if hash_file(&backup_file)? != file.sha256 {
            return Err(format!(
                "Backup verification failed for {}",
                file.relative_path
            ));
        }
        operations.push(JournalOperation {
            relative_path: file.relative_path.clone(),
            old_sha256: Some(file.sha256.clone()),
            new_sha256: None,
            backup_path: Some(backup),
        });
    }

    let journal = TransactionJournal {
        previous_manifest: Some(manifest.clone()),
        operations,
    };
    run_transaction(game_root, app_data_dir, journal, None, &[])?;
    for directory in manifest.created_directories.iter().rev() {
        if let Ok(path) = safe_game_path(game_root, directory) {
            let _ = fs::remove_dir(path);
        }
    }
    Ok(())
}

pub fn validate_manifest(
    game_root: &Path,
    app_data_dir: &Path,
    manifest: &ManagedManifest,
) -> Vec<String> {
    let mut issues = Vec::new();
    for file in &manifest.files {
        match safe_game_path(game_root, &file.relative_path) {
            Ok(path) => match hash_file(&path) {
                Ok(hash) if hash == file.sha256 => {}
                Ok(_) => issues.push(format!(
                    "Managed loader file was modified: {}",
                    file.relative_path
                )),
                Err(error) => issues.push(error),
            },
            Err(error) => issues.push(error),
        }
    }
    if issues.is_empty() {
        if let Err(error) = read_manifest(app_data_dir, game_root) {
            issues.push(error);
        }
    }
    issues
}

pub fn recover_pending(game_root: &Path, app_data_dir: &Path) -> Result<(), String> {
    let directory = manifest_path(app_data_dir, game_root)
        .parent()
        .ok_or_else(|| "Could not resolve the loader state directory.".to_owned())?
        .to_path_buf();
    let journal_path = directory.join("transaction.json");
    let committed_path = directory.join("transaction.committed");
    if committed_path.is_file() {
        let _ = fs::remove_file(&journal_path);
        fs::remove_file(&committed_path)
            .map_err(|error| format!("Could not finalize loader transaction: {error}"))?;
        return Ok(());
    }
    if !journal_path.is_file() {
        return Ok(());
    }

    let contents = fs::read(&journal_path)
        .map_err(|error| format!("Could not read loader recovery journal: {error}"))?;
    let journal: TransactionJournal = serde_json::from_slice(&contents)
        .map_err(|error| format!("Loader recovery journal is invalid: {error}"))?;
    rollback_transaction(game_root, app_data_dir, &journal)?;
    restore_manifest(app_data_dir, game_root, journal.previous_manifest.as_ref())?;
    fs::remove_file(&journal_path)
        .map_err(|error| format!("Could not clear recovered loader journal: {error}"))?;
    tracing::warn!(game = %game_root.display(), "an interrupted loader file transaction was rolled back");
    Ok(())
}

fn run_transaction(
    game_root: &Path,
    app_data_dir: &Path,
    journal: TransactionJournal,
    next_manifest: Option<&ManagedManifest>,
    files: &[ArchiveFile],
) -> Result<(), String> {
    let manifest_path = manifest_path(app_data_dir, game_root);
    let transaction_dir = manifest_path
        .parent()
        .ok_or_else(|| "Could not resolve the loader state directory.".to_owned())?;
    fs::create_dir_all(transaction_dir)
        .map_err(|error| format!("Could not create loader state directory: {error}"))?;
    let journal_path = transaction_dir.join("transaction.json");
    let committed_path = transaction_dir.join("transaction.committed");
    write_json_new(&journal_path, &journal)?;

    let file_by_path: HashMap<_, _> = files
        .iter()
        .map(|file| (file.relative_path.as_str(), file))
        .collect();
    let operation_result = (|| {
        for operation in &journal.operations {
            let target = safe_game_path(game_root, &operation.relative_path)?;
            if let Some(new_hash) = &operation.new_sha256 {
                let file = file_by_path
                    .get(operation.relative_path.as_str())
                    .ok_or_else(|| {
                        format!("Missing staged loader file: {}", operation.relative_path)
                    })?;
                if &file.sha256 != new_hash {
                    return Err(format!(
                        "Staged file hash changed: {}",
                        operation.relative_path
                    ));
                }
                let parents = ensure_safe_parent(game_root, &operation.relative_path)?;
                for parent in parents {
                    let relative = parent
                        .strip_prefix(game_root)
                        .map_err(|_| "Created game directory escaped the game root.".to_owned())?
                        .to_string_lossy()
                        .replace('\\', "/");
                    if let Some(manifest) = next_manifest {
                        if !manifest.created_directories.contains(&relative) {
                            return Err("Created directory was missing from the loader manifest."
                                .to_owned());
                        }
                    }
                }
                if target.exists() {
                    fs::remove_file(&target).map_err(|error| {
                        format!(
                            "Could not replace managed loader file {}: {error}",
                            operation.relative_path
                        )
                    })?;
                }
                write_file_atomically(&target, &file.contents)?;
                if hash_file(&target)? != *new_hash {
                    return Err(format!(
                        "Installed file integrity check failed: {}",
                        operation.relative_path
                    ));
                }
            } else if target.exists() {
                fs::remove_file(&target).map_err(|error| {
                    format!(
                        "Could not remove obsolete loader file {}: {error}",
                        operation.relative_path
                    )
                })?;
            }
        }

        match next_manifest {
            Some(manifest) => write_json_replace(&manifest_path, manifest)?,
            None => {
                if manifest_path.exists() {
                    fs::remove_file(&manifest_path)
                        .map_err(|error| format!("Could not remove loader manifest: {error}"))?;
                }
            }
        }

        let mut marker = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&committed_path)
            .map_err(|error| format!("Could not commit loader transaction: {error}"))?;
        marker
            .write_all(b"committed")
            .and_then(|_| marker.sync_all())
            .map_err(|error| format!("Could not persist loader transaction state: {error}"))?;
        Ok(())
    })();

    if let Err(error) = operation_result {
        match recover_pending(game_root, app_data_dir) {
            Ok(()) => return Err(error),
            Err(recovery_error) => {
                return Err(format!(
                    "{error}. Automatic rollback is pending: {recovery_error}"
                ));
            }
        }
    }

    fs::remove_file(&journal_path).map_err(|error| {
        format!("Loader changes were committed but the journal remains: {error}")
    })?;
    fs::remove_file(&committed_path).map_err(|error| {
        format!("Loader changes were committed but the commit marker remains: {error}")
    })?;
    Ok(())
}

fn rollback_transaction(
    game_root: &Path,
    app_data_dir: &Path,
    journal: &TransactionJournal,
) -> Result<(), String> {
    for operation in journal.operations.iter().rev() {
        let target = safe_game_path(game_root, &operation.relative_path)?;
        let backup = operation
            .backup_path
            .as_deref()
            .map(|path| app_data_path(app_data_dir, path))
            .transpose()?;

        if let Some(backup) = backup.filter(|path| path.is_file()) {
            let backup_hash = hash_file(&backup)?;
            if Some(backup_hash.as_str()) != operation.old_sha256.as_deref() {
                return Err(format!(
                    "Loader backup failed integrity validation: {}",
                    operation.relative_path
                ));
            }
            if target.exists() {
                let current = hash_file(&target)?;
                let is_known_state = Some(current.as_str()) == operation.old_sha256.as_deref()
                    || Some(current.as_str()) == operation.new_sha256.as_deref();
                if !is_known_state {
                    return Err(format!(
                        "Recovery preserved a modified file: {}",
                        operation.relative_path
                    ));
                }
            }
            ensure_safe_parent(game_root, &operation.relative_path)?;
            write_file_atomically(
                &target,
                &fs::read(&backup).map_err(|error| {
                    format!(
                        "Could not read loader backup for {}: {error}",
                        operation.relative_path
                    )
                })?,
            )?;
        } else if target.exists() {
            let current = hash_file(&target)?;
            if Some(current.as_str()) == operation.new_sha256.as_deref() {
                fs::remove_file(&target).map_err(|error| {
                    format!(
                        "Could not remove partial loader file {}: {error}",
                        operation.relative_path
                    )
                })?;
            } else if Some(current.as_str()) != operation.old_sha256.as_deref() {
                return Err(format!(
                    "Recovery preserved a modified file: {}",
                    operation.relative_path
                ));
            }
        }
    }
    Ok(())
}

fn restore_manifest(
    app_data_dir: &Path,
    game_root: &Path,
    previous: Option<&ManagedManifest>,
) -> Result<(), String> {
    let path = manifest_path(app_data_dir, game_root);
    match previous {
        Some(manifest) => write_json_replace(&path, manifest),
        None => {
            if path.exists() {
                fs::remove_file(path)
                    .map_err(|error| format!("Could not restore loader manifest state: {error}"))?;
            }
            Ok(())
        }
    }
}

fn safe_game_path(game_root: &Path, relative_path: &str) -> Result<PathBuf, String> {
    let normalized = archive::validate_archive_path(relative_path)?;
    let root = game_root
        .canonicalize()
        .map_err(|error| format!("Could not resolve game installation root: {error}"))?;
    let target = root.join(&normalized);
    let mut current = root.clone();
    let parts: Vec<_> = Path::new(&normalized).components().collect();
    for (index, part) in parts.iter().enumerate() {
        let Component::Normal(part) = part else {
            return Err(format!("Unsafe loader path: {relative_path}"));
        };
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(format!(
                        "Refusing to follow a symbolic link: {relative_path}"
                    ));
                }
                if index + 1 < parts.len() && !metadata.is_dir() {
                    return Err(format!(
                        "Loader path crosses a non-directory: {relative_path}"
                    ));
                }
                let resolved = current.canonicalize().map_err(|error| {
                    format!("Could not resolve loader path {relative_path}: {error}")
                })?;
                if !resolved.starts_with(&root) {
                    return Err(format!(
                        "Loader path escapes the game folder: {relative_path}"
                    ));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "Could not inspect loader path {relative_path}: {error}"
                ))
            }
        }
    }
    Ok(target)
}

fn ensure_safe_parent(game_root: &Path, relative_path: &str) -> Result<Vec<PathBuf>, String> {
    let target = safe_game_path(game_root, relative_path)?;
    let parent = target
        .parent()
        .ok_or_else(|| format!("Loader path has no parent: {relative_path}"))?;
    let root = game_root
        .canonicalize()
        .map_err(|error| format!("Could not resolve game installation root: {error}"))?;
    let relative_parent = parent
        .strip_prefix(&root)
        .map_err(|_| format!("Loader path escapes the game folder: {relative_path}"))?;
    let mut current = root;
    let mut created = Vec::new();
    for part in relative_parent.components() {
        let Component::Normal(part) = part else {
            return Err(format!("Unsafe loader directory: {relative_path}"));
        };
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(format!(
                    "Refusing to use unsafe directory: {}",
                    current.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|error| {
                    format!(
                        "Could not create game folder {}: {error}",
                        current.display()
                    )
                })?;
                created.push(current.clone());
            }
            Err(error) => {
                return Err(format!(
                    "Could not inspect game folder {}: {error}",
                    current.display()
                ))
            }
        }
    }
    Ok(created)
}

fn collect_missing_directories(
    game_root: &Path,
    relative_path: &str,
    created: &mut Vec<String>,
    seen: &mut HashSet<String>,
) -> Result<(), String> {
    let target = safe_game_path(game_root, relative_path)?;
    let parent = target
        .parent()
        .ok_or_else(|| "Loader file has no parent directory.".to_owned())?;
    let mut current = game_root.to_path_buf();
    for part in parent
        .strip_prefix(game_root)
        .map_err(|_| format!("Loader path escapes the game folder: {relative_path}"))?
        .components()
    {
        let Component::Normal(part) = part else {
            return Err(format!("Unsafe loader directory: {relative_path}"));
        };
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err(format!(
                    "Refusing to use unsafe directory: {}",
                    current.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let value = current
                    .strip_prefix(game_root)
                    .map_err(|_| "Loader directory escaped the game root.".to_owned())?
                    .to_string_lossy()
                    .replace('\\', "/");
                if seen.insert(value.clone()) {
                    created.push(value);
                }
            }
            Err(error) => {
                return Err(format!(
                    "Could not inspect game folder {}: {error}",
                    current.display()
                ))
            }
        }
    }
    Ok(())
}

fn app_data_path(app_data_dir: &Path, relative: &str) -> Result<PathBuf, String> {
    let path = Path::new(relative);
    if path.is_absolute()
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
        || relative.contains('\\')
        || relative.contains(':')
    {
        return Err("Loader state contains an unsafe application data path.".to_owned());
    }
    Ok(app_data_dir.join(path))
}

fn write_file_atomically(path: &Path, contents: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "File path has no parent directory.".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create file directory: {error}"))?;
    let temporary = parent.join(format!(".unknown-loader-{}.tmp", operation_id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| format!("Could not create temporary loader file: {error}"))?;
    if let Err(error) = file.write_all(contents).and_then(|_| file.sync_all()) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("Could not write temporary loader file: {error}"));
    }
    drop(file);
    if path.exists() {
        fs::remove_file(path).map_err(|error| format!("Could not replace loader file: {error}"))?;
    }
    fs::rename(&temporary, path).map_err(|error| {
        let _ = fs::remove_file(&temporary);
        format!("Could not commit loader file: {error}")
    })
}

fn write_json_new<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let contents = serde_json::to_vec_pretty(value)
        .map_err(|error| format!("Could not serialize loader transaction: {error}"))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("Could not start loader transaction: {error}"))?;
    if let Err(error) = file.write_all(&contents).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(format!("Could not persist loader transaction: {error}"));
    }
    Ok(())
}

fn write_json_replace<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let contents = serde_json::to_vec_pretty(value)
        .map_err(|error| format!("Could not serialize loader state: {error}"))?;
    let temporary = path.with_extension(format!("{}.tmp", operation_id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| format!("Could not create temporary loader state: {error}"))?;
    file.write_all(&contents)
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("Could not write temporary loader state: {error}"))?;
    drop(file);
    if path.exists() {
        fs::remove_file(path)
            .map_err(|error| format!("Could not replace loader state: {error}"))?;
    }
    fs::rename(&temporary, path).map_err(|error| {
        let _ = fs::remove_file(&temporary);
        format!("Could not commit loader state: {error}")
    })
}

fn hash_file(path: &Path) -> Result<String, String> {
    let contents =
        fs::read(path).map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    Ok(archive::to_hex(&Sha256::digest(contents)))
}

fn game_key(game_root: &Path) -> String {
    archive::to_hex(&Sha256::digest(game_root.to_string_lossy().as_bytes()))
}

fn operation_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    format!("{}-{nanos}", std::process::id())
}

#[cfg(test)]
mod tests {
    use super::{install_or_update, plan, uninstall};
    use crate::loaders::{
        archive::{to_hex, ArchiveFile},
        transaction,
    };
    use sha2::{Digest, Sha256};
    use std::{fs, path::Path};

    fn archive_file(relative_path: &str, contents: &[u8]) -> ArchiveFile {
        ArchiveFile {
            relative_path: relative_path.to_owned(),
            contents: contents.to_vec(),
            sha256: to_hex(&Sha256::digest(contents)),
        }
    }

    fn all_files_under(path: &Path) -> Vec<std::path::PathBuf> {
        let mut files = Vec::new();
        if !path.exists() {
            return files;
        }
        for entry in fs::read_dir(path).expect("backup directory should be readable") {
            let entry = entry.expect("backup entry should be readable");
            if entry.path().is_dir() {
                files.extend(all_files_under(&entry.path()));
            } else {
                files.push(entry.path());
            }
        }
        files
    }

    #[test]
    fn installs_updates_and_removes_only_managed_files_with_backups() {
        let game_temp = tempfile::tempdir().expect("game folder should be available");
        let data_temp = tempfile::tempdir().expect("application data should be available");
        let game = game_temp
            .path()
            .canonicalize()
            .expect("game folder canonicalizes");
        let first = vec![
            archive_file("BepInEx/core/BepInEx.dll", b"loader-v1"),
            archive_file("winhttp.dll", b"doorstop-v1"),
        ];
        install_or_update(&game, data_temp.path(), &first, "5.4.23.5")
            .expect("initial loader install should succeed");
        let unrelated = game.join("unmanaged-mod.dll");
        fs::write(&unrelated, b"leave this file alone").expect("unmanaged file should be written");

        let update = vec![
            archive_file("BepInEx/core/BepInEx.dll", b"loader-v2"),
            archive_file("winhttp.dll", b"doorstop-v2"),
        ];
        let review = plan(
            &game,
            data_temp.path(),
            &update,
            "5.4.23.6",
            "loader.zip",
            "verified",
        )
        .expect("managed update should be reviewable");
        assert!(review.is_update);
        assert!(review.conflicts.is_empty());
        install_or_update(&game, data_temp.path(), &update, "5.4.23.6")
            .expect("managed update should succeed");
        assert_eq!(fs::read(game.join("winhttp.dll")).unwrap(), b"doorstop-v2");

        uninstall(&game, data_temp.path()).expect("managed files should uninstall");
        assert!(!game.join("winhttp.dll").exists());
        assert!(!game.join("BepInEx/core/BepInEx.dll").exists());
        assert_eq!(fs::read(unrelated).unwrap(), b"leave this file alone");

        let backups = all_files_under(&data_temp.path().join("backups/loaders/bepinex"));
        assert!(
            backups.len() >= 4,
            "update and uninstall snapshots should be retained"
        );
        assert!(backups
            .iter()
            .any(|path| fs::read(path).is_ok_and(|bytes| bytes == b"loader-v1")));
    }

    #[test]
    fn refuses_unmanaged_collisions_and_preserves_modified_managed_files() {
        let game_temp = tempfile::tempdir().expect("game folder should be available");
        let data_temp = tempfile::tempdir().expect("application data should be available");
        let game = game_temp
            .path()
            .canonicalize()
            .expect("game folder canonicalizes");
        fs::write(game.join("winhttp.dll"), b"not managed").expect("collision should be written");
        let files = vec![archive_file("winhttp.dll", b"loader")];
        let review = plan(&game, data_temp.path(), &files, "1", "loader.zip", "hash")
            .expect("collision review should complete");
        assert_eq!(review.conflicts, vec!["winhttp.dll"]);
        assert!(install_or_update(&game, data_temp.path(), &files, "1").is_err());
        assert_eq!(fs::read(game.join("winhttp.dll")).unwrap(), b"not managed");

        let fresh_game_temp = tempfile::tempdir().expect("second game folder should be available");
        let fresh_game = fresh_game_temp
            .path()
            .canonicalize()
            .expect("game folder canonicalizes");
        install_or_update(&fresh_game, data_temp.path(), &files, "1")
            .expect("loader should install in an empty folder");
        fs::write(fresh_game.join("winhttp.dll"), b"user edit")
            .expect("modified file should be written");
        assert!(uninstall(&fresh_game, data_temp.path()).is_err());
        assert_eq!(
            fs::read(fresh_game.join("winhttp.dll")).unwrap(),
            b"user edit"
        );
    }

    #[test]
    fn retains_the_previous_manifest_when_file_install_is_blocked() {
        let game_temp = tempfile::tempdir().expect("game folder should be available");
        let data_temp = tempfile::tempdir().expect("application data should be available");
        let game = game_temp
            .path()
            .canonicalize()
            .expect("game folder canonicalizes");
        let original = vec![archive_file("BepInEx/core/BepInEx.dll", b"known loader")];
        let manifest = install_or_update(&game, data_temp.path(), &original, "1")
            .expect("initial install should succeed");
        fs::remove_file(game.join("BepInEx/core/BepInEx.dll"))
            .expect("managed DLL should be removed");
        fs::create_dir(game.join("BepInEx/core/BepInEx.dll"))
            .expect("conflicting directory should be created");

        let update = vec![archive_file("BepInEx/core/BepInEx.dll", b"updated loader")];
        assert!(install_or_update(&game, data_temp.path(), &update, "2").is_err());
        let stored = transaction::read_manifest(data_temp.path(), &game)
            .expect("manifest should remain readable")
            .expect("previous installation should remain managed");
        assert_eq!(stored.version, manifest.version);
    }
}
