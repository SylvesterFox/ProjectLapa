use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::Read,
    path::Path,
};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::{importer::ModManifest, new_id};
use crate::loaders::archive;

pub const DEFAULT_PROFILE_ID: &str = "vanilla";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModRecord {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub author: Option<String>,
    pub description: String,
    pub source: String,
    pub source_archive: Option<String>,
    pub file_count: usize,
    pub unpacked_bytes: u64,
    pub imported_at: Option<String>,
    pub enabled: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileRecord {
    pub id: String,
    pub name: String,
    pub description: String,
    pub created_at: String,
    pub updated_at: String,
    pub mod_count: usize,
    pub enabled_mod_count: usize,
    pub active: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModWorkspace {
    pub active_profile_id: String,
    pub selected_profile_id: String,
    pub profiles: Vec<ProfileRecord>,
    pub mods: Vec<ModRecord>,
}

pub fn workspace(
    connection: &Connection,
    selected_profile_id: Option<&str>,
) -> Result<ModWorkspace, String> {
    ensure_default_profile(connection)?;
    let active_profile_id = active_profile(connection)?;
    let selected_profile_id = selected_profile_id
        .filter(|id| profile_exists(connection, id).unwrap_or(false))
        .unwrap_or(&active_profile_id)
        .to_owned();
    let profiles = list_profiles(connection, &active_profile_id)?;
    let mods = list_mods(connection, &selected_profile_id)?;
    Ok(ModWorkspace {
        active_profile_id,
        selected_profile_id,
        profiles,
        mods,
    })
}

pub fn create_profile(
    connection: &mut Connection,
    name: &str,
    description: &str,
    copy_from: Option<&str>,
) -> Result<String, String> {
    ensure_default_profile(connection)?;
    let name = clean_text(name, "Profile name", 48, true)?;
    let description = clean_text(description, "Profile description", 500, false)?;
    let id = new_id("profile");
    let transaction = connection
        .transaction()
        .map_err(|error| format!("Could not begin the profile transaction: {error}"))?;
    if let Some(copy_from) = copy_from {
        let exists: bool = transaction
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM profiles WHERE id = ?1)",
                [copy_from],
                |row| row.get(0),
            )
            .map_err(|error| format!("Could not validate the source profile: {error}"))?;
        if !exists {
            return Err("The profile selected for copying no longer exists.".to_owned());
        }
    }
    transaction
        .execute(
            "INSERT INTO profiles (id, name, description) VALUES (?1, ?2, ?3)",
            params![id, name, description],
        )
        .map_err(|error| format!("Could not create the profile: {error}"))?;
    if let Some(copy_from) = copy_from {
        transaction
            .execute(
                "INSERT INTO profile_mods (profile_id, mod_id, enabled)
                 SELECT ?1, mod_id, enabled FROM profile_mods WHERE profile_id = ?2",
                params![id, copy_from],
            )
            .map_err(|error| format!("Could not copy the source profile's mods: {error}"))?;
    }
    transaction
        .commit()
        .map_err(|error| format!("Could not save the new profile: {error}"))?;
    log_activity(
        connection,
        "profile.create",
        &format!("Created profile {name}"),
    );
    Ok(id)
}

pub fn update_profile(
    connection: &Connection,
    profile_id: &str,
    name: &str,
    description: &str,
) -> Result<(), String> {
    let name = clean_text(name, "Profile name", 48, true)?;
    let description = clean_text(description, "Profile description", 500, false)?;
    let changed = connection
        .execute(
            "UPDATE profiles SET name = ?1, description = ?2, updated_at = CURRENT_TIMESTAMP WHERE id = ?3",
            params![name, description, profile_id],
        )
        .map_err(|error| format!("Could not update the profile: {error}"))?;
    if changed == 0 {
        return Err("The profile no longer exists.".to_owned());
    }
    log_activity(
        connection,
        "profile.update",
        &format!("Updated profile {name}"),
    );
    Ok(())
}

pub fn activate_profile(connection: &mut Connection, profile_id: &str) -> Result<(), String> {
    let transaction = connection
        .transaction()
        .map_err(|error| format!("Could not begin the profile switch: {error}"))?;
    let name: Option<String> = transaction
        .query_row(
            "SELECT name FROM profiles WHERE id = ?1",
            [profile_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| format!("Could not find the selected profile: {error}"))?;
    let name = name.ok_or_else(|| "The selected profile no longer exists.".to_owned())?;
    transaction
        .execute(
            "INSERT INTO settings (key, value, updated_at) VALUES ('active_profile_id', ?1, CURRENT_TIMESTAMP)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = CURRENT_TIMESTAMP",
            [profile_id],
        )
        .map_err(|error| format!("Could not save the active profile: {error}"))?;
    transaction
        .commit()
        .map_err(|error| format!("Could not commit the profile switch: {error}"))?;
    log_activity(
        connection,
        "profile.activate",
        &format!("Activated profile {name}"),
    );
    Ok(())
}

pub fn delete_profile(connection: &mut Connection, profile_id: &str) -> Result<(), String> {
    if profile_id == DEFAULT_PROFILE_ID {
        return Err("The Vanilla profile is protected and cannot be deleted.".to_owned());
    }
    let transaction = connection
        .transaction()
        .map_err(|error| format!("Could not begin profile removal: {error}"))?;
    let changed = transaction
        .execute("DELETE FROM profiles WHERE id = ?1", [profile_id])
        .map_err(|error| format!("Could not remove the profile: {error}"))?;
    if changed == 0 {
        return Err("The profile no longer exists.".to_owned());
    }
    let active = setting(&transaction, "active_profile_id")?;
    if active.as_deref() == Some(profile_id) {
        transaction
            .execute(
                "INSERT INTO settings (key, value, updated_at) VALUES ('active_profile_id', ?1, CURRENT_TIMESTAMP)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = CURRENT_TIMESTAMP",
                [DEFAULT_PROFILE_ID],
            )
            .map_err(|error| format!("Could not select the fallback profile: {error}"))?;
    }
    transaction
        .commit()
        .map_err(|error| format!("Could not commit profile removal: {error}"))?;
    log_activity(connection, "profile.delete", "Deleted a mod profile");
    Ok(())
}

pub fn set_mod_enabled(
    connection: &Connection,
    profile_id: &str,
    mod_id: &str,
    enabled: bool,
) -> Result<(), String> {
    let profile_exists = profile_exists(connection, profile_id)?;
    if !profile_exists {
        return Err("The selected profile no longer exists.".to_owned());
    }
    let mod_exists: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM mods WHERE id = ?1)",
            [mod_id],
            |row| row.get(0),
        )
        .map_err(|error| format!("Could not verify the mod: {error}"))?;
    if !mod_exists {
        return Err("The selected mod no longer exists.".to_owned());
    }
    connection
        .execute(
            "INSERT INTO profile_mods (profile_id, mod_id, enabled) VALUES (?1, ?2, ?3)
             ON CONFLICT(profile_id, mod_id) DO UPDATE SET enabled = excluded.enabled",
            params![profile_id, mod_id, enabled],
        )
        .map_err(|error| format!("Could not update the mod state: {error}"))?;
    Ok(())
}

pub fn remove_mod(
    connection: &mut Connection,
    app_data_dir: &Path,
    mod_id: &str,
) -> Result<(), String> {
    if !valid_mod_id(mod_id) {
        return Err("The mod identifier is invalid.".to_owned());
    }
    let metadata_json: Option<String> = connection
        .query_row(
            "SELECT metadata_json FROM mods WHERE id = ?1",
            [mod_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| format!("Could not verify the mod before removal: {error}"))?;
    let Some(metadata_json) = metadata_json else {
        return Err("The selected mod no longer exists.".to_owned());
    };

    let mods_root = app_data_dir.join("mods");
    let source = mods_root.join(mod_id);
    let trash_root = mods_root.join(".trash");
    let app_data_root = app_data_dir
        .canonicalize()
        .map_err(|error| format!("Could not resolve application data: {error}"))?;
    let canonical_mods_root = ensure_directory(&mods_root)?;
    if !canonical_mods_root.starts_with(&app_data_root) {
        return Err(
            "The local mod library is not a regular application data directory.".to_owned(),
        );
    }
    let canonical_trash_root = ensure_directory(&trash_root)?;
    if !canonical_trash_root.starts_with(&canonical_mods_root) {
        return Err("The mod removal folder resolves outside the local library.".to_owned());
    }
    let trash = trash_root.join(new_id("removed"));
    let moved = match fs::symlink_metadata(&source) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err("The mod storage is not a regular application-owned folder.".to_owned())
        }
        Ok(_) => {
            let canonical_source = source.canonicalize().map_err(|error| {
                format!("Could not resolve mod storage before removal: {error}")
            })?;
            if !canonical_source.starts_with(&canonical_mods_root) {
                return Err(
                    "The mod storage resolves outside the local library; its files were preserved."
                        .to_owned(),
                );
            }
            verify_mod_storage(&source, &metadata_json)?;
            fs::rename(&source, &trash)
                .map_err(|error| format!("Could not stage mod removal: {error}"))?;
            if let Err(error) = verify_mod_storage(&trash, &metadata_json) {
                let _ = fs::rename(&trash, &source);
                return Err(error);
            }
            true
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(format!("Could not inspect mod storage: {error}")),
    };

    let transaction = match connection.transaction() {
        Ok(transaction) => transaction,
        Err(error) => {
            if moved {
                let _ = fs::rename(&trash, &source);
            }
            return Err(format!("Could not begin mod removal: {error}"));
        }
    };
    if let Err(error) = transaction.execute("DELETE FROM mods WHERE id = ?1", [mod_id]) {
        drop(transaction);
        if moved {
            let _ = fs::rename(&trash, &source);
        }
        return Err(format!("Could not remove the mod record: {error}"));
    }
    if let Err(error) = transaction.commit() {
        if moved {
            let _ = fs::rename(&trash, &source);
        }
        return Err(format!("Could not commit mod removal: {error}"));
    }
    if moved {
        if let Err(error) = verify_mod_storage(&trash, &metadata_json) {
            tracing::warn!(path = %trash.display(), %error, "changed mod data remains in the private trash folder");
        } else if let Err(error) = fs::remove_dir_all(&trash) {
            tracing::warn!(path = %trash.display(), %error, "removed mod data remains in the private trash folder");
        }
    }
    log_activity(
        connection,
        "mod.remove",
        "Removed a mod from the local library",
    );
    Ok(())
}

fn ensure_directory(path: &Path) -> Result<std::path::PathBuf, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            return Err(format!("{} is not a regular directory.", path.display()));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(path)
                .map_err(|error| format!("Could not create {}: {error}", path.display()))?;
        }
        Err(error) => return Err(format!("Could not inspect {}: {error}", path.display())),
    }
    path.canonicalize()
        .map_err(|error| format!("Could not resolve {}: {error}", path.display()))
}

fn verify_mod_storage(root: &Path, metadata_json: &str) -> Result<(), String> {
    if metadata_json.len() > 4 * 1024 * 1024 {
        return Err("The mod ownership record is too large; its files were preserved.".to_owned());
    }
    let manifest: ModManifest = serde_json::from_str(metadata_json).map_err(|error| {
        format!("The mod ownership record is invalid; its files were preserved: {error}")
    })?;
    let root_metadata = fs::symlink_metadata(root)
        .map_err(|error| format!("Could not inspect the mod storage before removal: {error}"))?;
    if root_metadata.file_type().is_symlink() || !root_metadata.is_dir() {
        return Err(
            "The mod storage is not a regular directory; its files were preserved.".to_owned(),
        );
    }
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("Could not resolve mod storage before removal: {error}"))?;
    let manifest_path = canonical_root.join("manifest.json");
    let manifest_metadata = fs::symlink_metadata(&manifest_path).map_err(|error| {
        format!("The mod ownership file is missing; its files were preserved: {error}")
    })?;
    if manifest_metadata.file_type().is_symlink() || !manifest_metadata.is_file() {
        return Err("The mod ownership file is not regular; its files were preserved.".to_owned());
    }
    if manifest_metadata.len() > 4 * 1024 * 1024 {
        return Err("The mod ownership file is too large; its files were preserved.".to_owned());
    }
    let expected_manifest = serde_json::to_vec_pretty(&manifest)
        .map_err(|error| format!("Could not verify the mod ownership file: {error}"))?;
    let stored_manifest = fs::read(&manifest_path)
        .map_err(|error| format!("Could not read the mod ownership file: {error}"))?;
    if stored_manifest != expected_manifest {
        return Err(
            "The mod ownership file changed after import; its files were preserved.".to_owned(),
        );
    }

    let mut expected = HashMap::new();
    expected.insert(
        "manifest.json".to_owned(),
        (
            "manifest.json".to_owned(),
            to_hex(&Sha256::digest(&expected_manifest)),
            expected_manifest.len() as u64,
        ),
    );
    for file in &manifest.files {
        let relative = archive::validate_archive_path(&file.path)?;
        let managed_path = format!("payload/{relative}");
        if expected
            .insert(
                managed_path.to_ascii_lowercase(),
                (managed_path, file.sha256.clone(), file.size),
            )
            .is_some()
        {
            return Err(
                "The mod ownership record contains duplicate paths; its files were preserved."
                    .to_owned(),
            );
        }
    }
    let mut seen = HashSet::new();
    verify_mod_directory(&canonical_root, &canonical_root, &expected, &mut seen)?;
    if seen.len() != expected.len() {
        return Err(
            "A file from the imported mod is missing; remaining files were preserved.".to_owned(),
        );
    }
    Ok(())
}

fn verify_mod_directory(
    root: &Path,
    directory: &Path,
    expected: &HashMap<String, (String, String, u64)>,
    seen: &mut HashSet<String>,
) -> Result<(), String> {
    for entry in fs::read_dir(directory)
        .map_err(|error| format!("Could not scan mod files before removal: {error}"))?
    {
        let entry = entry
            .map_err(|error| format!("Could not inspect mod files before removal: {error}"))?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("Could not inspect mod files before removal: {error}"))?;
        if metadata.file_type().is_symlink() {
            return Err(
                "A symbolic link was added to mod storage; its files were preserved.".to_owned(),
            );
        }
        if metadata.is_dir() {
            if path != root {
                let relative = path
                    .strip_prefix(root)
                    .map_err(|_| {
                        "A mod folder escaped its storage directory; files were preserved."
                            .to_owned()
                    })?
                    .to_string_lossy()
                    .replace('\\', "/")
                    .to_ascii_lowercase();
                let expected_prefix = format!("{relative}/");
                if !expected
                    .keys()
                    .any(|managed| managed.starts_with(&expected_prefix))
                {
                    return Err(format!(
                        "An unrecognized mod folder was added and was preserved: {relative}"
                    ));
                }
            }
            verify_mod_directory(root, &path, expected, seen)?;
            continue;
        }
        if !metadata.is_file() {
            return Err(
                "A special file was added to mod storage; its files were preserved.".to_owned(),
            );
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| {
                "A mod file escaped its storage directory; files were preserved.".to_owned()
            })?
            .to_string_lossy()
            .replace('\\', "/");
        let key = relative.to_ascii_lowercase();
        let Some((_, expected_hash, expected_size)) = expected.get(&key) else {
            return Err(format!(
                "An unrecognized mod file was added and was preserved: {relative}"
            ));
        };
        if metadata.len() != *expected_size || hash_file(&path)? != *expected_hash {
            return Err(format!(
                "An imported mod file changed and was preserved: {relative}"
            ));
        }
        seen.insert(key);
    }
    Ok(())
}

fn hash_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path)
        .map_err(|error| format!("Could not verify mod file {}: {error}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let bytes = file
            .read(&mut buffer)
            .map_err(|error| format!("Could not verify mod file {}: {error}", path.display()))?;
        if bytes == 0 {
            break;
        }
        hasher.update(&buffer[..bytes]);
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

#[cfg(test)]
pub fn record_import(
    connection: &mut Connection,
    mod_id: &str,
    name: &str,
    version: Option<&str>,
    author: Option<&str>,
    profile_id: &str,
    metadata_json: &str,
) -> Result<(), String> {
    record_import_with_source(
        connection,
        mod_id,
        name,
        version,
        author,
        profile_id,
        metadata_json,
        "local",
    )
}

pub fn record_import_with_source(
    connection: &mut Connection,
    mod_id: &str,
    name: &str,
    version: Option<&str>,
    author: Option<&str>,
    profile_id: &str,
    metadata_json: &str,
    source: &str,
) -> Result<(), String> {
    if !matches!(source, "local" | "github") {
        return Err("The mod source is not supported.".to_owned());
    }
    let transaction = connection
        .transaction()
        .map_err(|error| format!("Could not begin the mod database transaction: {error}"))?;
    let profile_exists: bool = transaction
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM profiles WHERE id = ?1)",
            [profile_id],
            |row| row.get(0),
        )
        .map_err(|error| format!("Could not validate the target profile: {error}"))?;
    if !profile_exists {
        return Err("The selected mod profile no longer exists.".to_owned());
    }
    transaction
        .execute(
            "INSERT INTO mods (id, name, version, author, source, metadata_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![mod_id, name, version, author, source, metadata_json],
        )
        .map_err(|error| format!("Could not save the imported mod: {error}"))?;
    transaction
        .execute(
            "INSERT INTO profile_mods (profile_id, mod_id, enabled) VALUES (?1, ?2, 1)",
            params![profile_id, mod_id],
        )
        .map_err(|error| format!("Could not add the mod to the selected profile: {error}"))?;
    transaction
        .commit()
        .map_err(|error| format!("Could not commit the imported mod: {error}"))?;
    log_activity(connection, "mod.import", &format!("Imported mod {name}"));
    Ok(())
}

fn ensure_default_profile(connection: &Connection) -> Result<(), String> {
    connection
        .execute(
            "INSERT OR IGNORE INTO profiles (id, name, description) VALUES (?1, 'Vanilla', 'No mods enabled by default.')",
            [DEFAULT_PROFILE_ID],
        )
        .map_err(|error| format!("Could not initialize the Vanilla profile: {error}"))?;
    let active = setting(connection, "active_profile_id")?;
    if !active
        .as_deref()
        .is_some_and(|id| profile_exists(connection, id).unwrap_or(false))
    {
        connection
            .execute(
                "INSERT INTO settings (key, value, updated_at) VALUES ('active_profile_id', ?1, CURRENT_TIMESTAMP)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = CURRENT_TIMESTAMP",
                [DEFAULT_PROFILE_ID],
            )
            .map_err(|error| format!("Could not initialize the active profile: {error}"))?;
    }
    Ok(())
}

fn active_profile(connection: &Connection) -> Result<String, String> {
    Ok(setting(connection, "active_profile_id")?.unwrap_or_else(|| DEFAULT_PROFILE_ID.to_owned()))
}

fn setting(connection: &Connection, key: &str) -> Result<Option<String>, String> {
    connection
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()
        .map_err(|error| format!("Could not read setting {key}: {error}"))
}

fn profile_exists(connection: &Connection, profile_id: &str) -> Result<bool, String> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM profiles WHERE id = ?1)",
            [profile_id],
            |row| row.get(0),
        )
        .map_err(|error| format!("Could not verify profile: {error}"))
}

fn list_profiles(connection: &Connection, active_id: &str) -> Result<Vec<ProfileRecord>, String> {
    let mut statement = connection
        .prepare(
            "SELECT p.id, p.name, p.description, p.created_at, p.updated_at,
                    COUNT(pm.mod_id), COALESCE(SUM(pm.enabled), 0)
             FROM profiles p
             LEFT JOIN profile_mods pm ON pm.profile_id = p.id
             GROUP BY p.id
             ORDER BY p.created_at, p.name COLLATE NOCASE",
        )
        .map_err(|error| format!("Could not query mod profiles: {error}"))?;
    let rows = statement
        .query_map([], |row| {
            Ok(ProfileRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                description: row.get(2)?,
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
                mod_count: row.get::<_, i64>(5)?.max(0) as usize,
                enabled_mod_count: row.get::<_, i64>(6)?.max(0) as usize,
                active: false,
            })
        })
        .map_err(|error| format!("Could not read mod profiles: {error}"))?;
    let mut profiles = rows
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("Could not read a mod profile: {error}"))?;
    for profile in &mut profiles {
        profile.active = profile.id == active_id;
    }
    Ok(profiles)
}

fn list_mods(connection: &Connection, profile_id: &str) -> Result<Vec<ModRecord>, String> {
    let mut statement = connection
        .prepare(
            "SELECT m.id, m.name, m.version, m.author, m.source, m.metadata_json,
                    m.installed_at, COALESCE(pm.enabled, 0)
             FROM mods m
             LEFT JOIN profile_mods pm ON pm.mod_id = m.id AND pm.profile_id = ?1
             ORDER BY m.name COLLATE NOCASE",
        )
        .map_err(|error| format!("Could not query the mod library: {error}"))?;
    let rows = statement
        .query_map([profile_id], |row| {
            let metadata: String = row.get(5)?;
            let manifest = serde_json::from_str::<ModManifest>(&metadata).ok();
            Ok(ModRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                version: row.get(2)?,
                author: row.get(3)?,
                description: manifest
                    .as_ref()
                    .map_or_else(String::new, |value| value.description.clone()),
                source: row.get(4)?,
                source_archive: manifest.as_ref().map(|value| value.source_archive.clone()),
                file_count: manifest.as_ref().map_or(0, |value| value.files.len()),
                unpacked_bytes: manifest.as_ref().map_or(0, |value| value.unpacked_bytes),
                imported_at: manifest.map(|value| value.imported_at),
                enabled: row.get::<_, i64>(7)? != 0,
            })
        })
        .map_err(|error| format!("Could not read the mod library: {error}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("Could not read a mod record: {error}"))
}

fn clean_text(
    value: &str,
    label: &str,
    max_chars: usize,
    required: bool,
) -> Result<String, String> {
    let value = value.trim();
    if (required && value.is_empty()) || value.chars().count() > max_chars {
        return Err(format!(
            "{label} must contain at most {max_chars} characters and cannot be empty."
        ));
    }
    Ok(value.to_owned())
}

fn valid_mod_id(value: &str) -> bool {
    value.strip_prefix("mod-").is_some_and(|suffix| {
        !suffix.is_empty()
            && suffix
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    })
}

fn log_activity(connection: &Connection, operation: &str, message: &str) {
    if let Err(error) = connection.execute(
        "INSERT INTO activity_log (operation, outcome, message) VALUES (?1, 'success', ?2)",
        params![operation, message],
    ) {
        tracing::warn!(%error, "could not write activity history entry");
    }
}

pub fn log_deployment(connection: &Connection, profile_name: &str, mods: usize, files: usize) {
    log_activity(
        connection,
        "profile.apply",
        &format!("Applied profile {profile_name} ({mods} mods, {files} files)"),
    );
}

#[cfg(test)]
mod tests {
    use super::{
        activate_profile, create_profile, delete_profile, record_import, remove_mod,
        set_mod_enabled, workspace, DEFAULT_PROFILE_ID,
    };
    use crate::mods::importer::{ModImportFile, ModManifest};
    use crate::storage::database;
    use sha2::{Digest, Sha256};
    use std::fs;

    #[test]
    fn profile_copies_keep_independent_mod_states_and_active_delete_falls_back() {
        let directory = tempfile::tempdir().expect("temporary data folder should be available");
        let database_path = directory.path().join("mods.sqlite3");
        database::initialize(&database_path).expect("initial database schema should be created");
        let mut connection = database::open(&database_path).expect("database should open");
        let initial = workspace(&connection, None).expect("default profile should be created");
        assert_eq!(initial.active_profile_id, DEFAULT_PROFILE_ID);

        record_import(
            &mut connection,
            "mod-test-1",
            "Fixture mod",
            Some("1.0"),
            None,
            DEFAULT_PROFILE_ID,
            "{}",
        )
        .expect("fixture mod should be added to the vanilla profile");
        let copied_id = create_profile(
            &mut connection,
            "Hardcore",
            "Copied build",
            Some(DEFAULT_PROFILE_ID),
        )
        .expect("profile should copy the current mod set");
        set_mod_enabled(&connection, &copied_id, "mod-test-1", false)
            .expect("mod should be disabled in the copy");

        let vanilla = workspace(&connection, Some(DEFAULT_PROFILE_ID))
            .expect("vanilla profile should remain readable");
        let copied = workspace(&connection, Some(&copied_id))
            .expect("copied profile should remain readable");
        assert!(vanilla.mods[0].enabled);
        assert!(!copied.mods[0].enabled);

        activate_profile(&mut connection, &copied_id).expect("profile should become active");
        assert_eq!(
            workspace(&connection, None)
                .expect("active profile should be readable")
                .active_profile_id,
            copied_id
        );
        delete_profile(&mut connection, &copied_id).expect("profile should be deleted");
        let fallback = workspace(&connection, None).expect("fallback profile should be readable");
        assert_eq!(fallback.active_profile_id, DEFAULT_PROFILE_ID);
        assert_eq!(fallback.profiles.len(), 1);
    }

    #[test]
    fn vanilla_profile_cannot_be_deleted() {
        let directory = tempfile::tempdir().expect("temporary data folder should be available");
        let database_path = directory.path().join("mods.sqlite3");
        database::initialize(&database_path).expect("initial database schema should be created");
        let mut connection = database::open(&database_path).expect("database should open");
        workspace(&connection, None).expect("default profile should be created");
        assert!(delete_profile(&mut connection, DEFAULT_PROFILE_ID).is_err());
    }

    #[test]
    fn mod_removal_preserves_changed_files_and_removes_verified_imports() {
        let directory = tempfile::tempdir().expect("temporary data folder should be available");
        let database_path = directory.path().join("mods.sqlite3");
        database::initialize(&database_path).expect("initial database schema should be created");
        let mut connection = database::open(&database_path).expect("database should open");
        workspace(&connection, None).expect("default profile should be created");

        let mod_id = "mod-a1";
        let payload = b"original plugin";
        let manifest = ModManifest {
            description: String::new(),
            source_archive: "fixture.zip".to_owned(),
            source_sha256: "archive-hash".to_owned(),
            imported_at: "0".to_owned(),
            unpacked_bytes: payload.len() as u64,
            files: vec![ModImportFile {
                path: "plugin.dll".to_owned(),
                size: payload.len() as u64,
                sha256: super::to_hex(&Sha256::digest(payload)),
            }],
        };
        let mod_root = directory.path().join("mods").join(mod_id);
        let payload_root = mod_root.join("payload");
        fs::create_dir_all(&payload_root).expect("fixture mod folder should be created");
        fs::write(payload_root.join("plugin.dll"), payload).expect("fixture mod should be written");
        fs::write(
            mod_root.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).expect("manifest should serialize"),
        )
        .expect("fixture ownership file should be written");
        record_import(
            &mut connection,
            mod_id,
            "Fixture mod",
            None,
            None,
            DEFAULT_PROFILE_ID,
            &serde_json::to_string(&manifest).expect("metadata should serialize"),
        )
        .expect("fixture mod should be recorded");

        fs::write(payload_root.join("plugin.dll"), b"modified by user")
            .expect("fixture should be modified");
        assert!(remove_mod(&mut connection, directory.path(), mod_id).is_err());
        assert!(payload_root.join("plugin.dll").exists());

        fs::write(payload_root.join("plugin.dll"), payload).expect("fixture should be restored");
        remove_mod(&mut connection, directory.path(), mod_id)
            .expect("verified imported mod should be removable");
        assert!(!mod_root.exists());
        assert!(workspace(&connection, None)
            .expect("workspace should remain readable")
            .mods
            .is_empty());
    }
}
