use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::{loaders::archive, mods::new_id};

const MAX_ARCHIVE_BYTES: usize = 128 * 1024 * 1024;
const MAX_SINGLE_FILE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 512 * 1024 * 1024;
const MAX_FILES: usize = 2048;
const PLAN_TTL_SECONDS: u64 = 30 * 60;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModImportFile {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModImportPlanPreview {
    pub plan_id: String,
    pub archive_name: String,
    pub default_name: String,
    pub archive_sha256: String,
    pub file_count: usize,
    pub unpacked_bytes: u64,
    pub files: Vec<String>,
    pub files_truncated: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModManifest {
    #[serde(default)]
    pub description: String,
    pub source_archive: String,
    pub source_sha256: String,
    pub imported_at: String,
    pub unpacked_bytes: u64,
    pub files: Vec<ModImportFile>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PendingImport {
    plan_id: String,
    archive_name: String,
    default_name: String,
    archive_sha256: String,
    #[serde(default)]
    source_sha256: String,
    created_at: u64,
    unpacked_bytes: u64,
    files: Vec<ModImportFile>,
}

pub fn prepare(archive_path: &str, app_data_dir: &Path) -> Result<ModImportPlanPreview, String> {
    let app_data_dir = app_data_dir
        .canonicalize()
        .map_err(|error| format!("Could not resolve application data: {error}"))?;
    let selected = Path::new(archive_path);
    if !selected
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
    {
        return Err("Choose a ZIP archive to import.".to_owned());
    }
    let source = selected
        .canonicalize()
        .map_err(|error| format!("Could not open the selected archive: {error}"))?;
    let metadata = fs::metadata(&source)
        .map_err(|error| format!("Could not inspect the selected archive: {error}"))?;
    if !metadata.is_file() {
        return Err("The selected path is not a regular file.".to_owned());
    }
    if metadata.len() > MAX_ARCHIVE_BYTES as u64 {
        return Err("The archive exceeds the 128 MiB import limit.".to_owned());
    }
    let bytes = read_bounded(&source, MAX_ARCHIVE_BYTES)?;
    let archive_name = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "The archive filename is not valid UTF-8.".to_owned())?
        .to_owned();
    let default_name = source
        .file_stem()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("Imported mod")
        .trim()
        .to_owned();
    let archive_sha256 = to_hex(&Sha256::digest(&bytes));
    prepare_bytes(
        &bytes,
        &archive_name,
        &default_name,
        &archive_sha256,
        &app_data_dir,
    )
}

pub fn prepare_bytes(
    bytes: &[u8],
    archive_name: &str,
    default_name: &str,
    source_sha256: &str,
    app_data_dir: &Path,
) -> Result<ModImportPlanPreview, String> {
    let app_data_dir = app_data_dir
        .canonicalize()
        .map_err(|error| format!("Could not resolve application data: {error}"))?;
    if bytes.len() > MAX_ARCHIVE_BYTES {
        return Err("The archive exceeds the 128 MiB import limit.".to_owned());
    }
    let archive_name = Path::new(archive_name)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| "The archive filename is invalid.".to_owned())?
        .to_owned();
    let default_name = clean_text(default_name, "Mod name", 80, true)?;
    if source_sha256.len() != 64 || !source_sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("The source archive SHA-256 value is invalid.".to_owned());
    }
    let archive_sha256 = to_hex(&Sha256::digest(bytes));
    let (files, unpacked_bytes) = scan_archive(&bytes)?;
    let plan_id = new_id("import");
    let pending = PendingImport {
        plan_id: plan_id.clone(),
        archive_name: archive_name.clone(),
        default_name: default_name.clone(),
        archive_sha256: archive_sha256.clone(),
        source_sha256: source_sha256.to_ascii_lowercase(),
        created_at: unix_seconds(),
        unpacked_bytes,
        files: files.clone(),
    };
    let plan_directory = ensure_app_directory(&app_data_dir, &["cache", "mod-imports"])?;
    write_new(&plan_directory.join(format!("{plan_id}.zip")), bytes)?;
    let pending_bytes = serde_json::to_vec(&pending)
        .map_err(|error| format!("Could not encode the import review: {error}"))?;
    if let Err(error) = write_new(
        &plan_directory.join(format!("{plan_id}.json")),
        &pending_bytes,
    ) {
        let _ = fs::remove_file(plan_directory.join(format!("{plan_id}.zip")));
        return Err(error);
    }

    tracing::info!(archive = %archive_name, files = files.len(), size = unpacked_bytes, "local mod archive inspected for review");
    Ok(ModImportPlanPreview {
        plan_id,
        archive_name,
        default_name,
        archive_sha256: source_sha256.to_ascii_lowercase(),
        file_count: files.len(),
        unpacked_bytes,
        files: files
            .iter()
            .take(80)
            .map(|file| file.path.clone())
            .collect(),
        files_truncated: files.len() > 80,
    })
}

pub fn install(
    connection: &mut Connection,
    app_data_dir: &Path,
    plan_id: &str,
    profile_id: &str,
    name: &str,
    version: Option<&str>,
    author: Option<&str>,
    description: &str,
) -> Result<(), String> {
    install_with_source(
        connection,
        app_data_dir,
        plan_id,
        profile_id,
        name,
        version,
        author,
        description,
        "local",
    )
}

pub fn install_with_source(
    connection: &mut Connection,
    app_data_dir: &Path,
    plan_id: &str,
    profile_id: &str,
    name: &str,
    version: Option<&str>,
    author: Option<&str>,
    description: &str,
    source: &str,
) -> Result<(), String> {
    let app_data_dir = app_data_dir
        .canonicalize()
        .map_err(|error| format!("Could not resolve application data: {error}"))?;
    ensure_app_directory(&app_data_dir, &["cache", "mod-imports"])?;
    let mods_root = ensure_app_directory(&app_data_dir, &["mods"])?;
    let name = clean_text(name, "Mod name", 80, true)?;
    let description = clean_text(description, "Mod description", 1000, false)?;
    let version = clean_optional_text(version, "Mod version", 64)?;
    let author = clean_optional_text(author, "Mod author", 80)?;
    let pending = read_pending(&app_data_dir, plan_id)?;
    if unix_seconds().saturating_sub(pending.created_at) > PLAN_TTL_SECONDS {
        return Err(
            "The archive review expired. Select the ZIP again to prepare a new review.".to_owned(),
        );
    }
    let archive_path = plan_archive_path(&app_data_dir, plan_id);
    let bytes = read_bounded(&archive_path, MAX_ARCHIVE_BYTES)?;
    if to_hex(&Sha256::digest(&bytes)) != pending.archive_sha256 {
        return Err("The reviewed archive changed after inspection.".to_owned());
    }
    let (verified_files, unpacked_bytes) = scan_archive(&bytes)?;
    if verified_files.len() != pending.files.len()
        || verified_files
            .iter()
            .zip(&pending.files)
            .any(|(actual, reviewed)| {
                actual.path != reviewed.path
                    || actual.size != reviewed.size
                    || actual.sha256 != reviewed.sha256
            })
    {
        return Err("The archive contents no longer match the reviewed file list.".to_owned());
    }

    let mod_id = new_id("mod");
    let staging_root = ensure_app_directory(&mods_root, &[".staging"])?;
    let staging = staging_root.join(&mod_id);
    let destination = mods_root.join(&mod_id);
    fs::create_dir(&staging).map_err(|error| format!("Could not reserve mod storage: {error}"))?;
    let payload = staging.join("payload");

    let mut destination_committed = false;
    let result = (|| {
        extract_archive(&bytes, &payload, &pending.files)?;
        let imported_at = chrono_like_timestamp();
        let manifest = ModManifest {
            description: description.clone(),
            source_archive: pending.archive_name.clone(),
            source_sha256: if pending.source_sha256.is_empty() {
                pending.archive_sha256.clone()
            } else {
                pending.source_sha256.clone()
            },
            imported_at: imported_at.clone(),
            unpacked_bytes,
            files: pending.files.clone(),
        };
        let manifest_path = staging.join("manifest.json");
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)
            .map_err(|error| format!("Could not encode mod metadata: {error}"))?;
        write_new(&manifest_path, &manifest_bytes)?;
        fs::rename(&staging, &destination)
            .map_err(|error| format!("Could not commit mod files to the local library: {error}"))?;
        destination_committed = true;

        let metadata_json = serde_json::to_string(&manifest)
            .map_err(|error| format!("Could not encode mod metadata for SQLite: {error}"))?;
        crate::mods::manager::record_import_with_source(
            connection,
            &mod_id,
            &name,
            version.as_deref(),
            author.as_deref(),
            profile_id,
            &metadata_json,
            source,
        )?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
        if destination_committed {
            tracing::warn!(path = %destination.display(), "an imported mod folder was preserved after its database transaction failed");
        }
        return result;
    }

    let _ = fs::remove_file(plan_archive_path(&app_data_dir, plan_id));
    let _ = fs::remove_file(plan_json_path(&app_data_dir, plan_id));
    tracing::info!(mod_id, profile_id, archive = %pending.archive_name, "mod archive imported to the application library");
    Ok(())
}

fn scan_archive(bytes: &[u8]) -> Result<(Vec<ModImportFile>, u64), String> {
    if bytes.len() > MAX_ARCHIVE_BYTES {
        return Err("The archive exceeds the 128 MiB import limit.".to_owned());
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| format!("The selected file is not a readable ZIP archive: {error}"))?;
    if archive.len() > MAX_FILES {
        return Err("The archive contains too many entries.".to_owned());
    }
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    let mut total_size = 0_u64;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("Could not inspect archive entry: {error}"))?;
        let raw_path = std::str::from_utf8(entry.name_raw())
            .map_err(|_| "The archive has a filename that is not valid UTF-8.".to_owned())?;
        let relative = archive::validate_archive_path(raw_path)?;
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(format!("The archive contains a symbolic link: {raw_path}"));
        }
        let key = relative.to_ascii_lowercase();
        if !seen.insert(key) {
            return Err(format!("The archive contains duplicate paths: {raw_path}"));
        }
        if entry.is_dir() {
            continue;
        }
        if files.len() >= MAX_FILES {
            return Err("The archive contains too many files.".to_owned());
        }
        let declared_size = entry.size();
        if declared_size > MAX_SINGLE_FILE_BYTES {
            return Err(format!("The archive has an oversized file: {relative}"));
        }
        total_size = total_size
            .checked_add(declared_size)
            .ok_or_else(|| "The expanded archive size overflowed.".to_owned())?;
        if total_size > MAX_TOTAL_BYTES {
            return Err("The archive expands beyond the 512 MiB safety limit.".to_owned());
        }
        let mut contents = Vec::with_capacity(declared_size as usize);
        entry
            .by_ref()
            .take(MAX_SINGLE_FILE_BYTES + 1)
            .read_to_end(&mut contents)
            .map_err(|error| format!("Could not read archive file {relative}: {error}"))?;
        if contents.len() as u64 != declared_size {
            return Err(format!("The archive file size did not match: {relative}"));
        }
        files.push(ModImportFile {
            path: relative,
            size: declared_size,
            sha256: to_hex(&Sha256::digest(&contents)),
        });
    }
    if files.is_empty() {
        return Err("The ZIP archive does not contain any files.".to_owned());
    }
    Ok((files, total_size))
}

fn extract_archive(
    bytes: &[u8],
    destination: &Path,
    reviewed: &[ModImportFile],
) -> Result<(), String> {
    fs::create_dir_all(destination)
        .map_err(|error| format!("Could not create isolated mod storage: {error}"))?;
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| format!("The reviewed ZIP archive could not be reopened: {error}"))?;
    let expected: std::collections::HashMap<_, _> = reviewed
        .iter()
        .map(|file| (file.path.as_str(), file))
        .collect();
    let mut extracted = HashSet::new();
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("Could not open archive entry: {error}"))?;
        let raw_path = std::str::from_utf8(entry.name_raw())
            .map_err(|_| "The archive has a filename that is not valid UTF-8.".to_owned())?;
        let relative = archive::validate_archive_path(raw_path)?;
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(format!("The archive contains a symbolic link: {raw_path}"));
        }
        if entry.is_dir() {
            continue;
        }
        let reviewed_file = expected
            .get(relative.as_str())
            .ok_or_else(|| format!("An unreviewed archive file was found: {relative}"))?;
        let mut contents = Vec::with_capacity(reviewed_file.size as usize);
        entry
            .by_ref()
            .take(MAX_SINGLE_FILE_BYTES + 1)
            .read_to_end(&mut contents)
            .map_err(|error| format!("Could not extract {relative}: {error}"))?;
        if contents.len() as u64 != reviewed_file.size
            || to_hex(&Sha256::digest(&contents)) != reviewed_file.sha256
        {
            return Err(format!("Archive file changed after review: {relative}"));
        }
        let target = safe_payload_path(destination, &relative)?;
        let parent = target
            .parent()
            .ok_or_else(|| format!("Archive path has no parent: {relative}"))?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("Could not create mod subfolder: {error}"))?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|error| format!("Could not save mod file {relative}: {error}"))?;
        output
            .write_all(&contents)
            .and_then(|_| output.sync_all())
            .map_err(|error| format!("Could not finish saving mod file {relative}: {error}"))?;
        extracted.insert(relative);
    }
    if extracted.len() != reviewed.len() {
        return Err("Not all reviewed archive files were extracted.".to_owned());
    }
    Ok(())
}

fn safe_payload_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let normalized = archive::validate_archive_path(relative)?;
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("Could not resolve isolated mod storage: {error}"))?;
    let target = canonical_root.join(normalized);
    let parent = target
        .parent()
        .ok_or_else(|| "Archive target has no parent directory.".to_owned())?;
    let relative_parent = parent
        .strip_prefix(&canonical_root)
        .map_err(|_| "Archive path escaped isolated mod storage.".to_owned())?;
    let mut current = canonical_root;
    for component in relative_parent.components() {
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
                return Err("Archive path crosses an unsafe directory.".to_owned())
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("Could not inspect mod directory: {error}")),
        }
    }
    Ok(target)
}

fn read_pending(app_data_dir: &Path, plan_id: &str) -> Result<PendingImport, String> {
    if !valid_plan_id(plan_id) {
        return Err("The archive review identifier is invalid.".to_owned());
    }
    let bytes = read_bounded(&plan_json_path(app_data_dir, plan_id), 1024 * 1024)?;
    let pending: PendingImport = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Could not read the archive review: {error}"))?;
    if pending.plan_id != plan_id {
        return Err("The archive review identifier does not match.".to_owned());
    }
    Ok(pending)
}

fn valid_plan_id(value: &str) -> bool {
    value.strip_prefix("import-").is_some_and(|suffix| {
        !suffix.is_empty()
            && suffix
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    })
}

fn import_cache_dir(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("cache").join("mod-imports")
}

fn plan_archive_path(app_data_dir: &Path, plan_id: &str) -> PathBuf {
    import_cache_dir(app_data_dir).join(format!("{plan_id}.zip"))
}

fn plan_json_path(app_data_dir: &Path, plan_id: &str) -> PathBuf {
    import_cache_dir(app_data_dir).join(format!("{plan_id}.json"))
}

fn read_bounded(path: &Path, maximum: usize) -> Result<Vec<u8>, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not access the reviewed archive: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > maximum as u64 {
        return Err(
            "The reviewed archive is not a regular file or exceeds the size limit.".to_owned(),
        );
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    File::open(path)
        .and_then(|file| file.take(maximum as u64 + 1).read_to_end(&mut bytes))
        .map_err(|error| format!("Could not read the reviewed archive: {error}"))?;
    if bytes.len() > maximum {
        return Err("The reviewed file exceeds the size limit.".to_owned());
    }
    Ok(bytes)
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

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("Could not create import review data: {error}"))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("Could not save import review data: {error}"))
}

fn clean_text(value: &str, label: &str, maximum: usize, required: bool) -> Result<String, String> {
    let cleaned = value.trim();
    if (required && cleaned.is_empty()) || cleaned.chars().count() > maximum {
        return Err(format!("{label} must contain 1 to {maximum} characters."));
    }
    Ok(cleaned.to_owned())
}

fn clean_optional_text(
    value: Option<&str>,
    label: &str,
    maximum: usize,
) -> Result<Option<String>, String> {
    value
        .map(|value| clean_text(value, label, maximum, false))
        .transpose()
        .map(|value| value.filter(|value| !value.is_empty()))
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

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

fn chrono_like_timestamp() -> String {
    unix_seconds().to_string()
}

#[cfg(test)]
mod tests {
    use super::{extract_archive, install, prepare, scan_archive, valid_plan_id, ModImportFile};
    use crate::{mods::manager, storage::database};
    use sha2::{Digest, Sha256};
    use std::io::{Cursor, Write};

    #[test]
    fn generated_import_plan_ids_pass_validation() {
        assert!(valid_plan_id(&crate::mods::new_id("import")));
        assert!(!valid_plan_id("import-../outside"));
        assert!(!valid_plan_id("import-"));
    }

    #[test]
    fn reviewed_zip_is_imported_into_the_private_library_and_selected_profile() {
        let directory =
            tempfile::tempdir().expect("temporary application directory should be available");
        let archive_path = directory.path().join("fixture.zip");
        let mut writer = zip::ZipWriter::new(
            std::fs::File::create(&archive_path).expect("ZIP should be created"),
        );
        writer
            .start_file(
                "plugins/Fixture.dll",
                zip::write::SimpleFileOptions::default(),
            )
            .expect("ZIP entry should be created");
        writer
            .write_all(b"fixture plugin")
            .expect("ZIP entry should be written");
        writer.finish().expect("ZIP archive should finish");

        let database_path = directory.path().join("unknown.sqlite3");
        database::initialize(&database_path).expect("database should initialize");
        let mut connection = database::open(&database_path).expect("database should open");
        manager::workspace(&connection, None).expect("Vanilla profile should be created");

        let plan = prepare(
            archive_path
                .to_str()
                .expect("temporary path should be UTF-8"),
            directory.path(),
        )
        .expect("ZIP archive should pass review");
        assert_eq!(plan.file_count, 1);
        install(
            &mut connection,
            directory.path(),
            &plan.plan_id,
            manager::DEFAULT_PROFILE_ID,
            "Fixture mod",
            Some("1.0"),
            Some("Test author"),
            "Imported through a reviewed archive.",
        )
        .expect("reviewed archive should import");

        let workspace = manager::workspace(&connection, None).expect("workspace should reload");
        assert_eq!(workspace.mods.len(), 1);
        assert!(workspace.mods[0].enabled);
        assert_eq!(
            std::fs::read(
                directory
                    .path()
                    .join("mods")
                    .join(&workspace.mods[0].id)
                    .join("payload/plugins/Fixture.dll")
            )
            .expect("imported mod file should exist"),
            b"fixture plugin"
        );
    }

    #[test]
    fn refuses_zip_slip_before_import() {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file("../outside.dll", zip::write::SimpleFileOptions::default())
            .expect("ZIP entry should be created");
        writer
            .write_all(b"unsafe")
            .expect("ZIP entry should be written");
        let bytes = writer
            .finish()
            .expect("ZIP archive should finish")
            .into_inner();
        assert!(scan_archive(&bytes).is_err());
    }

    #[test]
    fn extracts_only_the_files_recorded_in_the_review() {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file(
                "SampleMod/plugin.dll",
                zip::write::SimpleFileOptions::default(),
            )
            .expect("ZIP entry should be created");
        writer
            .write_all(b"plugin payload")
            .expect("ZIP entry should be written");
        let bytes = writer
            .finish()
            .expect("ZIP archive should finish")
            .into_inner();
        let digest = Sha256::digest(b"plugin payload");
        let expected = vec![ModImportFile {
            path: "SampleMod/plugin.dll".to_owned(),
            size: 14,
            sha256: digest
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<Vec<_>>()
                .join(""),
        }];
        let directory = tempfile::tempdir().expect("temporary library should be available");
        let target = directory.path().join("payload");
        extract_archive(&bytes, &target, &expected).expect("reviewed archive should extract");
        assert_eq!(
            std::fs::read(target.join("SampleMod/plugin.dll")).expect("payload should exist"),
            b"plugin payload"
        );
    }
}
