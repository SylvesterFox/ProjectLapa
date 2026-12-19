use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{game::installation::ValidatedGameDirectory, loaders::archive};

use super::{
    provider::{InstallPlan, LoaderStatus, ModLoaderProvider, ProviderStatus},
    runtime::{self, ExecutableArchitecture, RuntimeReport, UnityRuntime},
    transaction,
};

pub const PROVIDER_ID: &str = "bepinex";
pub const PROVIDER_NAME: &str = "BepInEx";
pub const RELEASE_VERSION: &str = "5.4.23.6";
pub const RELEASE_URL: &str =
    "https://github.com/BepInEx/BepInEx/releases/download/v5.4.23.6/BepInEx_win_x64_5.4.23.6.zip";
pub const RELEASE_SHA256: &str = "6c57a714a892efb4e9e1fef63d608a3391f30ec984031c465404e4ee381a0755";
const ARCHIVE_NAME: &str = "BepInEx_win_x64_5.4.23.6.zip";
const MAX_LOG_BYTES: u64 = 512 * 1024;
const INSTALL_PLAN_TTL_SECONDS: u64 = 15 * 60;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PendingInstallPlan {
    plan_id: String,
    game_root: String,
    sha256: String,
    created_at: u64,
}

pub type LoaderOverview = LoaderStatus;

pub struct BepInExProvider;

impl ModLoaderProvider for BepInExProvider {
    fn id(&self) -> &'static str {
        PROVIDER_ID
    }

    fn name(&self) -> &'static str {
        PROVIDER_NAME
    }

    fn detect(&self, game: &ValidatedGameDirectory, app_data_dir: &Path) -> ProviderStatus {
        let issues = self.validate(game, app_data_dir);
        let installed = loader_markers_present(&game.root);
        let managed_by_app = transaction::read_manifest(app_data_dir, &game.root)
            .ok()
            .flatten()
            .is_some();
        ProviderStatus {
            id: self.id().to_owned(),
            name: self.name().to_owned(),
            installed,
            managed_by_app,
            version: self.get_installed_version(game, app_data_dir),
            valid: installed && issues.is_empty(),
            issues,
        }
    }

    fn get_installed_version(
        &self,
        game: &ValidatedGameDirectory,
        app_data_dir: &Path,
    ) -> Option<String> {
        transaction::read_manifest(app_data_dir, &game.root)
            .ok()
            .flatten()
            .map(|manifest| manifest.version)
            .or_else(|| version_from_logs(&game.root))
    }

    fn install(
        &self,
        game: &ValidatedGameDirectory,
        archive_path: &Path,
        app_data_dir: &Path,
    ) -> Result<ProviderStatus, String> {
        install_or_update(game, archive_path, app_data_dir)
    }

    fn update(
        &self,
        game: &ValidatedGameDirectory,
        archive_path: &Path,
        app_data_dir: &Path,
    ) -> Result<ProviderStatus, String> {
        install_or_update(game, archive_path, app_data_dir)
    }

    fn uninstall(
        &self,
        game: &ValidatedGameDirectory,
        app_data_dir: &Path,
    ) -> Result<ProviderStatus, String> {
        transaction::uninstall(&game.root, app_data_dir)?;
        Ok(self.detect(game, app_data_dir))
    }

    fn validate(&self, game: &ValidatedGameDirectory, app_data_dir: &Path) -> Vec<String> {
        validate_installation(game, app_data_dir)
    }

    fn get_logs(&self, game: &ValidatedGameDirectory) -> Vec<String> {
        read_logs(&game.root)
    }
}

pub fn inspect(game: &ValidatedGameDirectory, app_data_dir: &Path) -> LoaderOverview {
    if let Err(error) = transaction::recover_pending(&game.root, app_data_dir) {
        return LoaderOverview {
            game_configured: true,
            game_path: Some(game.root.to_string_lossy().into_owned()),
            runtime: Some(runtime::detect(game)),
            provider: empty_provider_status(vec![error.clone()]),
            can_install: false,
            can_uninstall: false,
            logs: Vec::new(),
            error: Some(error),
        };
    }

    let runtime_report = runtime::detect(game);
    let provider = BepInExProvider.detect(game, app_data_dir);
    let can_install = supported_for_release(&runtime_report)
        && (!provider.installed || (provider.managed_by_app && provider.valid));
    let logs = BepInExProvider.get_logs(game);

    LoaderOverview {
        game_configured: true,
        game_path: Some(game.root.to_string_lossy().into_owned()),
        runtime: Some(runtime_report),
        can_install,
        can_uninstall: provider.managed_by_app && provider.valid,
        provider,
        logs,
        error: None,
    }
}

pub fn empty_overview() -> LoaderOverview {
    LoaderOverview {
        game_configured: false,
        game_path: None,
        runtime: None,
        provider: empty_provider_status(Vec::new()),
        can_install: false,
        can_uninstall: false,
        logs: Vec::new(),
        error: None,
    }
}

pub fn prepare_install(
    game: &ValidatedGameDirectory,
    app_data_dir: &Path,
) -> Result<InstallPlan, String> {
    transaction::recover_pending(&game.root, app_data_dir)?;
    let runtime_report = runtime::detect(game);
    ensure_compatible(&runtime_report)?;

    let client = Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(90))
        .user_agent(concat!(
            "UNKNOWN-CU-Mod-Manager/",
            env!("CARGO_PKG_VERSION")
        ))
        .build()
        .map_err(|error| format!("Could not initialize the secure download client: {error}"))?;
    let response = client
        .get(RELEASE_URL)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(|error| format!("Could not download the official BepInEx release: {error}"))?;
    let final_host = response.url().host_str().unwrap_or_default();
    if !matches!(
        final_host,
        "github.com" | "release-assets.githubusercontent.com" | "objects.githubusercontent.com"
    ) {
        return Err("The BepInEx download redirected to an untrusted host.".to_owned());
    }
    if response
        .content_length()
        .is_some_and(|length| length > archive::MAX_ARCHIVE_BYTES as u64)
    {
        return Err("The official BepInEx archive exceeds the download size limit.".to_owned());
    }
    let mut bytes = Vec::new();
    response
        .take((archive::MAX_ARCHIVE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Could not read the BepInEx download: {error}"))?;
    if bytes.len() > archive::MAX_ARCHIVE_BYTES {
        return Err("The official BepInEx archive exceeds the download size limit.".to_owned());
    }
    let digest = archive::to_hex(&Sha256::digest(&bytes));
    if digest != RELEASE_SHA256 {
        return Err(format!(
            "BepInEx checksum verification failed. Expected {RELEASE_SHA256}, received {digest}."
        ));
    }

    let files = archive::extract_archive(&bytes)?;
    validate_release_contents(&files)?;
    let plan = transaction::plan(
        &game.root,
        app_data_dir,
        &files,
        RELEASE_VERSION,
        ARCHIVE_NAME,
        &digest,
    )?;

    let cache_path = archive_cache_path(app_data_dir);
    write_cache(&cache_path, &bytes)?;
    write_pending_plan(
        app_data_dir,
        &PendingInstallPlan {
            plan_id: plan.plan_id.clone(),
            game_root: game.root.to_string_lossy().into_owned(),
            sha256: digest.clone(),
            created_at: unix_seconds(),
        },
    )?;
    tracing::info!(version = RELEASE_VERSION, sha256 = %digest, "verified official BepInEx archive prepared for review");
    Ok(plan)
}

pub fn install_prepared(
    game: &ValidatedGameDirectory,
    app_data_dir: &Path,
    plan_id: &str,
) -> Result<ProviderStatus, String> {
    let cache_path = archive_cache_path(app_data_dir);
    let pending = read_pending_plan(app_data_dir)?
        .ok_or_else(|| "Prepare and review the loader installation plan first.".to_owned())?;
    if pending.plan_id != plan_id {
        return Err("The loader installation review expired or no longer matches. Prepare the package again.".to_owned());
    }
    if pending.game_root != game.root.to_string_lossy() {
        return Err(
            "The selected game folder changed after review. Prepare the package again.".to_owned(),
        );
    }
    if unix_seconds().saturating_sub(pending.created_at) > INSTALL_PLAN_TTL_SECONDS {
        return Err(
            "The loader installation review expired. Prepare the package again.".to_owned(),
        );
    }
    if pending.sha256 != RELEASE_SHA256 {
        return Err(
            "The reviewed package hash does not match the pinned official release.".to_owned(),
        );
    }
    if !cache_path.is_file() {
        return Err("Prepare and review the official loader package first.".to_owned());
    }
    let provider = BepInExProvider;
    let status = if transaction::read_manifest(app_data_dir, &game.root)?.is_some() {
        provider.update(game, &cache_path, app_data_dir)?
    } else {
        provider.install(game, &cache_path, app_data_dir)?
    };
    fs::remove_file(pending_plan_path(app_data_dir)).map_err(|error| {
        format!("BepInEx was installed but its review record could not be cleared: {error}")
    })?;
    Ok(status)
}

pub fn uninstall(
    game: &ValidatedGameDirectory,
    app_data_dir: &Path,
) -> Result<ProviderStatus, String> {
    let status = BepInExProvider.uninstall(game, app_data_dir)?;
    let pending_path = pending_plan_path(app_data_dir);
    if pending_path.is_file() {
        fs::remove_file(pending_path).map_err(|error| {
            format!("BepInEx was removed but the pending plan could not be cleared: {error}")
        })?;
    }
    Ok(status)
}

fn install_or_update(
    game: &ValidatedGameDirectory,
    archive_path: &Path,
    app_data_dir: &Path,
) -> Result<ProviderStatus, String> {
    transaction::recover_pending(&game.root, app_data_dir)?;
    if archive_path != archive_cache_path(app_data_dir) {
        return Err("Only the prepared official BepInEx package can be installed.".to_owned());
    }
    ensure_compatible(&runtime::detect(game))?;
    let bytes = fs::read(archive_path)
        .map_err(|error| format!("Could not read the prepared BepInEx archive: {error}"))?;
    if bytes.len() > archive::MAX_ARCHIVE_BYTES {
        return Err("The prepared loader archive exceeds the size limit.".to_owned());
    }
    let digest = archive::to_hex(&Sha256::digest(&bytes));
    if digest != RELEASE_SHA256 {
        return Err("The prepared BepInEx archive failed its SHA-256 integrity check.".to_owned());
    }
    let files = archive::extract_archive(&bytes)?;
    validate_release_contents(&files)?;
    let plan = transaction::plan(
        &game.root,
        app_data_dir,
        &files,
        RELEASE_VERSION,
        ARCHIVE_NAME,
        &digest,
    )?;
    if !plan.conflicts.is_empty() {
        return Err(format!(
            "Installation stopped because these files are not owned by UNKNOWN: {}",
            plan.conflicts.join(", ")
        ));
    }

    let manifest =
        transaction::install_or_update(&game.root, app_data_dir, &files, RELEASE_VERSION)?;
    tracing::info!(version = %manifest.version, files = manifest.files.len(), game = %game.root.display(), "BepInEx installation transaction completed");
    Ok(BepInExProvider.detect(game, app_data_dir))
}

fn validate_installation(game: &ValidatedGameDirectory, app_data_dir: &Path) -> Vec<String> {
    let mut issues = Vec::new();
    let core = find_relative_path(&game.root, "BepInEx/core/BepInEx.dll");
    let preloader = find_relative_path(&game.root, "BepInEx/core/BepInEx.Preloader.dll");
    let doorstop = find_relative_path(&game.root, "doorstop_config.ini");
    let winhttp = find_relative_path(&game.root, "winhttp.dll");
    let loader_directory = find_relative_entry(&game.root, "BepInEx");
    let has_any_marker = core.is_some()
        || preloader.is_some()
        || doorstop.is_some()
        || winhttp.is_some()
        || loader_directory.is_some();

    if has_any_marker {
        if core.is_none() {
            issues.push("BepInEx/core/BepInEx.dll is missing.".to_owned());
        }
        if preloader.is_none() {
            issues.push("BepInEx/core/BepInEx.Preloader.dll is missing.".to_owned());
        }
        if doorstop.is_none() {
            issues.push("doorstop_config.ini is missing from the game folder.".to_owned());
        }
        if winhttp.is_none() {
            issues.push("winhttp.dll is missing from the game folder.".to_owned());
        }
    }

    match transaction::read_manifest(app_data_dir, &game.root) {
        Ok(Some(manifest)) => {
            issues.extend(transaction::validate_manifest(
                &game.root,
                app_data_dir,
                &manifest,
            ));
        }
        Ok(None) => {}
        Err(error) => issues.push(error),
    }
    issues
}

fn loader_markers_present(game_root: &Path) -> bool {
    [
        "BepInEx/core/BepInEx.dll",
        "BepInEx/core/BepInEx.Preloader.dll",
        "doorstop_config.ini",
        "winhttp.dll",
    ]
    .iter()
    .any(|path| find_relative_path(game_root, path).is_some())
}

fn find_relative_path(game_root: &Path, relative_path: &str) -> Option<PathBuf> {
    let path = find_relative_entry(game_root, relative_path)?;
    path.is_file().then_some(path)
}

fn find_relative_entry(game_root: &Path, relative_path: &str) -> Option<PathBuf> {
    let mut current = game_root.to_path_buf();
    for part in relative_path.split('/') {
        let entries = fs::read_dir(&current).ok()?;
        let found = entries.flatten().find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(part)
        })?;
        let metadata = fs::symlink_metadata(found.path()).ok()?;
        if metadata.file_type().is_symlink() {
            return None;
        }
        current = found.path();
        let root = game_root.canonicalize().ok()?;
        let resolved = current.canonicalize().ok()?;
        if !resolved.starts_with(root) {
            return None;
        }
    }
    Some(current)
}

fn read_logs(game_root: &Path) -> Vec<String> {
    let Some(path) = find_relative_path(game_root, "BepInEx/LogOutput.log")
        .or_else(|| find_relative_path(game_root, "BepInEx/LogOutput.txt"))
    else {
        return Vec::new();
    };
    let Ok(metadata) = fs::metadata(&path) else {
        return Vec::new();
    };
    if metadata.len() > MAX_LOG_BYTES {
        return vec![format!(
            "Loader log is larger than {} KiB and was not loaded.",
            MAX_LOG_BYTES / 1024
        )];
    }
    let Ok(contents) = fs::read_to_string(path) else {
        return Vec::new();
    };
    contents
        .lines()
        .rev()
        .take(400)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(ToOwned::to_owned)
        .collect()
}

fn version_from_logs(game_root: &Path) -> Option<String> {
    read_logs(game_root).into_iter().find_map(|line| {
        let lower = line.to_ascii_lowercase();
        if !lower.contains("bepinex") {
            return None;
        }
        line.split(|character: char| !character.is_ascii_digit() && character != '.')
            .find(|token| token.starts_with("5.") && token.split('.').count() >= 3)
            .map(ToOwned::to_owned)
    })
}

fn supported_for_release(report: &RuntimeReport) -> bool {
    report.runtime == UnityRuntime::Mono && report.architecture == ExecutableArchitecture::X64
}

fn ensure_compatible(report: &RuntimeReport) -> Result<(), String> {
    match (report.runtime, report.architecture) {
        (UnityRuntime::Mono, ExecutableArchitecture::X64) => Ok(()),
        (UnityRuntime::Il2cpp, _) => Err(
            "This game uses Unity IL2CPP. The currently verified Casualties: Unknown package supports Mono only; installation was stopped.".to_owned(),
        ),
        (UnityRuntime::Ambiguous, _) => Err(
            "The game folder contains both Mono and IL2CPP indicators. Runtime is ambiguous, so loader installation was stopped.".to_owned(),
        ),
        (UnityRuntime::Unknown, _) => Err(
            "The Unity runtime could not be determined from the selected game files. Loader installation was stopped.".to_owned(),
        ),
        (UnityRuntime::Mono, ExecutableArchitecture::X86) => Err(
            "The game executable is 32-bit. Only the verified 64-bit BepInEx package is available.".to_owned(),
        ),
        (UnityRuntime::Mono, ExecutableArchitecture::Arm64 | ExecutableArchitecture::Unknown) => Err(
            "The game executable architecture could not be matched to the verified BepInEx x64 package.".to_owned(),
        ),
    }
}

fn validate_release_contents(files: &[archive::ArchiveFile]) -> Result<(), String> {
    for required in [
        "BepInEx/core/BepInEx.dll",
        "BepInEx/core/BepInEx.Preloader.dll",
        "doorstop_config.ini",
        "winhttp.dll",
    ] {
        if !files
            .iter()
            .any(|file| file.relative_path.eq_ignore_ascii_case(required))
        {
            return Err(format!(
                "The verified BepInEx archive is missing {required}."
            ));
        }
    }
    Ok(())
}

fn archive_cache_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("cache").join(ARCHIVE_NAME)
}

fn write_cache(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "Could not resolve the loader cache directory.".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create loader cache directory: {error}"))?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let temporary = parent.join(format!("{ARCHIVE_NAME}.{nanos}.tmp"));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| format!("Could not create temporary loader download: {error}"))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("Could not save loader download: {error}"))?;
    drop(file);
    if path.exists() {
        fs::remove_file(path)
            .map_err(|error| format!("Could not replace the cached BepInEx archive: {error}"))?;
    }
    fs::rename(&temporary, path)
        .map_err(|error| format!("Could not save the verified BepInEx archive: {error}"))
}

fn pending_plan_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("cache").join("bepinex-install-plan.json")
}

fn write_pending_plan(app_data_dir: &Path, plan: &PendingInstallPlan) -> Result<(), String> {
    let contents = serde_json::to_vec(plan)
        .map_err(|error| format!("Could not save loader review state: {error}"))?;
    write_cache(&pending_plan_path(app_data_dir), &contents)
}

fn read_pending_plan(app_data_dir: &Path) -> Result<Option<PendingInstallPlan>, String> {
    let path = pending_plan_path(app_data_dir);
    if !path.is_file() {
        return Ok(None);
    }
    let contents = fs::read(path)
        .map_err(|error| format!("Could not read the loader review state: {error}"))?;
    serde_json::from_slice(&contents)
        .map(Some)
        .map_err(|error| format!("Loader review state is invalid: {error}"))
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

fn empty_provider_status(issues: Vec<String>) -> ProviderStatus {
    ProviderStatus {
        id: PROVIDER_ID.to_owned(),
        name: PROVIDER_NAME.to_owned(),
        installed: false,
        managed_by_app: false,
        version: None,
        valid: false,
        issues,
    }
}

#[cfg(test)]
mod tests {
    use super::loader_markers_present;
    use std::{fs, path::Path};

    #[test]
    fn leftover_bepinex_data_directory_is_not_mistaken_for_an_installed_loader() {
        let directory = tempfile::tempdir().expect("temporary game folder should be available");
        fs::create_dir_all(directory.path().join("BepInEx/config"))
            .expect("leftover data directory should be created");
        fs::write(
            directory.path().join("BepInEx/config/settings.cfg"),
            b"user data",
        )
        .expect("leftover user file should be written");

        assert!(!loader_markers_present(directory.path()));

        fs::write(directory.path().join("winhttp.dll"), b"loader marker")
            .expect("loader marker should be written");
        assert!(loader_markers_present(directory.path()));
        assert!(!loader_markers_present(Path::new("missing-game-folder")));
    }
}
