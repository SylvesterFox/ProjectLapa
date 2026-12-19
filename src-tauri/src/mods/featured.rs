use std::io::{Cursor, Read};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

use super::{importer, manager};
use crate::loaders::archive;

const RELEASE_API: &str =
    "https://api.github.com/repos/creaturefeaturelarry/casualties-together/releases/latest";
const MAX_RELEASE_BYTES: usize = 128 * 1024 * 1024;
const MAX_ARCHIVE_ENTRIES: usize = 2048;
const MAX_PLUGIN_BYTES: u64 = 512 * 1024 * 1024;
const MAX_PLUGIN_FILES: usize = 256;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeaturedModRelease {
    pub version: String,
    pub tag: String,
    pub asset_name: String,
    pub size: u64,
    pub sha256: String,
    pub release_url: String,
    pub compatibility: String,
    pub published_at: String,
}

/// A source adapter for release lookup, verified downloads, and safe package selection.
/// Each mod source should own its URL allowlist and archive layout rules.
pub trait ModRepositoryProvider {
    fn latest_release(&self) -> Result<FeaturedModRelease, String>;
    fn download_archive(&self, release: &FeaturedModRelease) -> Result<Vec<u8>, String>;
    fn prepare_plugin_files(&self, archive: &[u8]) -> Result<Vec<u8>, String>;
}

pub struct CasualtiesTogetherGitHubProvider;

impl ModRepositoryProvider for CasualtiesTogetherGitHubProvider {
    fn latest_release(&self) -> Result<FeaturedModRelease, String> {
        fetch_latest_release()
    }

    fn download_archive(&self, release: &FeaturedModRelease) -> Result<Vec<u8>, String> {
        download_verified(release)
    }

    fn prepare_plugin_files(&self, archive: &[u8]) -> Result<Vec<u8>, String> {
        extract_plugin_files(archive)
    }
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
    published_at: String,
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    size: u64,
    browser_download_url: String,
    digest: Option<String>,
}

pub fn latest_release() -> Result<FeaturedModRelease, String> {
    CasualtiesTogetherGitHubProvider.latest_release()
}

fn fetch_latest_release() -> Result<FeaturedModRelease, String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent("UNKNOWN-CU-Mod-Manager")
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|error| format!("Could not prepare GitHub connection: {error}"))?;
    let response = client
        .get(RELEASE_API)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .map_err(|error| {
            format!("Could not reach the Casualties Together release page: {error}")
        })?;
    if !response.status().is_success() {
        return Err(format!(
            "GitHub returned {} while checking the Casualties Together release.",
            response.status()
        ));
    }
    if response
        .content_length()
        .is_some_and(|length| length > 1024 * 1024)
    {
        return Err("GitHub release metadata is unexpectedly large.".to_owned());
    }
    let mut body = Vec::new();
    response
        .take(1024 * 1024 + 1)
        .read_to_end(&mut body)
        .map_err(|error| format!("Could not read GitHub release metadata: {error}"))?;
    if body.len() > 1024 * 1024 {
        return Err("GitHub release metadata is unexpectedly large.".to_owned());
    }
    let release: GitHubRelease = serde_json::from_slice(&body)
        .map_err(|error| format!("GitHub returned invalid release metadata: {error}"))?;
    release_info(release)
}

pub fn install_latest(
    connection: &mut Connection,
    app_data_dir: &std::path::Path,
    profile_id: &str,
    expected_tag: &str,
    expected_sha256: &str,
) -> Result<manager::ModWorkspace, String> {
    let provider = CasualtiesTogetherGitHubProvider;
    let release = provider.latest_release()?;
    if release.tag != expected_tag || release.sha256 != expected_sha256.to_ascii_lowercase() {
        return Err(
            "The GitHub release changed since it was shown. Refresh the catalogue and review the new version.".to_owned(),
        );
    }
    let source_zip = provider.download_archive(&release)?;
    let plugin_zip = provider.prepare_plugin_files(&source_zip)?;
    let plan = importer::prepare_bytes(
        &plugin_zip,
        &release.asset_name,
        "Casualties Together",
        &release.sha256,
        app_data_dir,
    )?;
    importer::install_with_source(
        connection,
        app_data_dir,
        &plan.plan_id,
        profile_id,
        "Casualties Together",
        Some(&release.version),
        Some("Casualties Together Team"),
        "Online co-op mod for Casualties: Unknown. The verified GitHub release was added to this profile. The release's BepInEx patcher for the mod auto-updater is not included in the managed plugin profile.",
        "github",
    )?;
    manager::workspace(connection, Some(profile_id))
}

fn release_info(release: GitHubRelease) -> Result<FeaturedModRelease, String> {
    if !release
        .html_url
        .starts_with("https://github.com/creaturefeaturelarry/casualties-together/releases/")
    {
        return Err("GitHub returned an unexpected release URL.".to_owned());
    }
    if !safe_component(&release.tag_name) {
        return Err("GitHub returned an invalid release tag.".to_owned());
    }
    let mut matching_assets = release.assets.into_iter().filter(|asset| {
        asset.name.starts_with("MPMod_")
            && asset.name.ends_with(".zip")
            && asset.name.contains("_fullgame")
            && asset.name.contains("_bepinex")
    });
    let asset = matching_assets.next().ok_or_else(|| {
        "The latest release does not contain a supported full-game ZIP.".to_owned()
    })?;
    if matching_assets.next().is_some() {
        return Err("The latest release contains multiple matching mod archives.".to_owned());
    }
    if !safe_component(&asset.name) || asset.size == 0 || asset.size > MAX_RELEASE_BYTES as u64 {
        return Err("The latest release archive has an invalid name or size.".to_owned());
    }
    let download_url = reqwest::Url::parse(&asset.browser_download_url)
        .map_err(|_| "GitHub returned an invalid download URL.".to_owned())?;
    let expected_path = format!(
        "/creaturefeaturelarry/casualties-together/releases/download/{}/{}",
        release.tag_name, asset.name
    );
    if download_url.scheme() != "https"
        || download_url.host_str() != Some("github.com")
        || download_url.path() != expected_path
    {
        return Err("The mod archive URL does not match the official GitHub release.".to_owned());
    }
    let digest = asset
        .digest
        .as_deref()
        .and_then(|value| value.strip_prefix("sha256:"))
        .filter(|value| value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or_else(|| {
            "GitHub has not published a usable SHA-256 digest for this release.".to_owned()
        })?
        .to_ascii_lowercase();
    let version = release
        .tag_name
        .strip_prefix('v')
        .unwrap_or(&release.tag_name)
        .to_owned();
    let compatibility = compatibility_from_asset(&asset.name);
    Ok(FeaturedModRelease {
        version,
        tag: release.tag_name,
        asset_name: asset.name,
        size: asset.size,
        sha256: digest,
        release_url: release.html_url,
        compatibility,
        published_at: release.published_at,
    })
}

fn download_verified(release: &FeaturedModRelease) -> Result<Vec<u8>, String> {
    let url = format!(
        "https://github.com/creaturefeaturelarry/casualties-together/releases/download/{}/{}",
        release.tag, release.asset_name
    );
    let client = reqwest::blocking::Client::builder()
        .user_agent("UNKNOWN-CU-Mod-Manager")
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .map_err(|error| format!("Could not prepare the mod download: {error}"))?;
    let response = client
        .get(url)
        .send()
        .map_err(|error| format!("Could not download the mod archive: {error}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "GitHub returned {} while downloading the mod archive.",
            response.status()
        ));
    }
    if let Some(length) = response.content_length() {
        if length > MAX_RELEASE_BYTES as u64 {
            return Err("The mod archive exceeds the 128 MiB download limit.".to_owned());
        }
    }
    let host = response.url().host_str().unwrap_or_default();
    if host != "github.com" && !host.ends_with(".githubusercontent.com") {
        return Err("The mod download redirected to an untrusted host.".to_owned());
    }
    let mut bytes = Vec::new();
    response
        .take(MAX_RELEASE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Could not read the mod archive: {error}"))?;
    if bytes.len() > MAX_RELEASE_BYTES {
        return Err("The mod archive exceeds the 128 MiB download limit.".to_owned());
    }
    let actual = to_hex(&Sha256::digest(&bytes));
    if actual != release.sha256 {
        return Err("The downloaded mod archive failed its SHA-256 check.".to_owned());
    }
    Ok(bytes)
}

fn extract_plugin_files(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut source = ZipArchive::new(Cursor::new(bytes)).map_err(|error| {
        format!("The downloaded GitHub file is not a valid ZIP archive: {error}")
    })?;
    if source.len() > MAX_ARCHIVE_ENTRIES {
        return Err("The mod archive contains too many entries.".to_owned());
    }
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut selected_files = 0_usize;
    let mut selected_bytes = 0_u64;
    let mut has_main_plugin = false;
    for index in 0..source.len() {
        let entry = source
            .by_index(index)
            .map_err(|error| format!("Could not inspect a mod archive entry: {error}"))?;
        let name = std::str::from_utf8(entry.name_raw()).map_err(|_| {
            "The mod archive contains a filename that is not valid UTF-8.".to_owned()
        })?;
        let path = archive::validate_archive_path(name)?;
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(format!("The mod archive contains a symbolic link: {name}"));
        }
        if entry.is_dir() || !path.starts_with("mod/BepInEx/plugins/Together/") {
            continue;
        }
        if !path.to_ascii_lowercase().ends_with(".dll") {
            continue;
        }
        let relative = &path["mod/BepInEx/plugins/Together/".len()..];
        let relative = archive::validate_archive_path(relative)?;
        if relative.is_empty() {
            continue;
        }
        if entry.size() > MAX_PLUGIN_BYTES {
            return Err(format!(
                "The mod archive contains an oversized plugin: {relative}"
            ));
        }
        selected_bytes = selected_bytes
            .checked_add(entry.size())
            .ok_or_else(|| "The mod archive size overflowed.".to_owned())?;
        if selected_bytes > MAX_PLUGIN_BYTES || selected_files >= MAX_PLUGIN_FILES {
            return Err(
                "The mod contains too many plugin files or exceeds the size limit.".to_owned(),
            );
        }
        let destination = format!("Together/{relative}");
        if destination.eq_ignore_ascii_case("Together/CasualtiesMP.dll") {
            has_main_plugin = true;
        }
        output
            .start_file(destination, options)
            .map_err(|error| format!("Could not prepare the verified mod files: {error}"))?;
        let declared_size = entry.size();
        let mut bounded_entry = entry.take(declared_size + 1);
        let copied = std::io::copy(&mut bounded_entry, &mut output).map_err(|error| {
            format!("Could not read a plugin file from the mod archive: {error}")
        })?;
        if copied != declared_size {
            return Err(format!(
                "The plugin file size did not match the ZIP directory: {relative}"
            ));
        }
        selected_files += 1;
    }
    if !has_main_plugin || selected_files == 0 {
        return Err(
            "The release does not contain the expected Casualties Together plugin files."
                .to_owned(),
        );
    }
    let cursor = output
        .finish()
        .map_err(|error| format!("Could not finish preparing the mod files: {error}"))?;
    let packaged = cursor.into_inner();
    if packaged.len() > MAX_RELEASE_BYTES {
        return Err("The prepared plugin package exceeds the 128 MiB limit.".to_owned());
    }
    Ok(packaged)
}

fn safe_component(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 180
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn compatibility_from_asset(name: &str) -> String {
    let Some((_, rest)) = name.split_once("_fullgame") else {
        return "Not declared by the release".to_owned();
    };
    let Some((game_version, _)) = rest.split_once("_bepinex") else {
        return "Not declared by the release".to_owned();
    };
    format!("Casualties: Unknown {game_version}")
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
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn release_compatibility_is_read_from_asset_name() {
        assert_eq!(
            compatibility_from_asset("MPMod_5.5.9_fullgame1.1.0_bepinex5.4.23.5.zip"),
            "Casualties: Unknown 1.1.0"
        );
        assert_eq!(
            compatibility_from_asset("MPMod_5.5.9.zip"),
            "Not declared by the release"
        );
    }

    #[test]
    fn release_metadata_accepts_only_the_expected_github_asset_and_digest() {
        let release = GitHubRelease {
            tag_name: "v5.5.9".to_owned(),
            html_url: "https://github.com/creaturefeaturelarry/casualties-together/releases/tag/v5.5.9".to_owned(),
            published_at: "2026-12-15T00:37:53Z".to_owned(),
            assets: vec![GitHubAsset {
                name: "MPMod_5.5.9_fullgame1.1.0_bepinex5.4.23.5.zip".to_owned(),
                size: 3_748_838,
                browser_download_url: "https://github.com/creaturefeaturelarry/casualties-together/releases/download/v5.5.9/MPMod_5.5.9_fullgame1.1.0_bepinex5.4.23.5.zip".to_owned(),
                digest: Some("sha256:b9eff131e80820c8bce69efb63ddf509d8c8ac281164df09faa0801969bc92e9".to_owned()),
            }],
        };
        let info = release_info(release).expect("verify official release metadata");
        assert_eq!(info.version, "5.5.9");
        assert_eq!(info.compatibility, "Casualties: Unknown 1.1.0");
        assert_eq!(
            info.sha256,
            "b9eff131e80820c8bce69efb63ddf509d8c8ac281164df09faa0801969bc92e9"
        );
    }

    #[test]
    fn release_metadata_rejects_a_download_from_another_host() {
        let release = GitHubRelease {
            tag_name: "v5.5.9".to_owned(),
            html_url:
                "https://github.com/creaturefeaturelarry/casualties-together/releases/tag/v5.5.9"
                    .to_owned(),
            published_at: "2026-12-15T00:37:53Z".to_owned(),
            assets: vec![GitHubAsset {
                name: "MPMod_5.5.9_fullgame1.1.0_bepinex5.4.23.5.zip".to_owned(),
                size: 100,
                browser_download_url: "https://example.invalid/release.zip".to_owned(),
                digest: Some(format!("sha256:{}", "a".repeat(64))),
            }],
        };
        assert!(release_info(release).is_err());
    }

    #[test]
    fn plugin_package_skips_patchers_and_non_dll_files() {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default();
        writer
            .start_file("mod/BepInEx/plugins/Together/CasualtiesMP.dll", options)
            .expect("add main plugin");
        writer.write_all(b"main").expect("write main plugin");
        writer
            .start_file("mod/BepInEx/plugins/Together/dep.dll", options)
            .expect("add dependency");
        writer.write_all(b"dependency").expect("write dependency");
        writer
            .start_file("mod/BepInEx/plugins/Together/readme.txt", options)
            .expect("add text file");
        writer.write_all(b"ignored").expect("write text file");
        writer
            .start_file("mod/BepInEx/patchers/AutoUpdater.dll", options)
            .expect("add patcher");
        writer.write_all(b"ignored").expect("write patcher");
        let source = writer.finish().expect("finish source zip").into_inner();

        let packaged = extract_plugin_files(&source).expect("filter plugin files");
        let mut archive = ZipArchive::new(Cursor::new(packaged)).expect("open filtered zip");
        let mut names = (0..archive.len())
            .map(|index| {
                archive
                    .by_index(index)
                    .expect("read output entry")
                    .name()
                    .to_owned()
            })
            .collect::<Vec<_>>();
        names.sort();
        assert_eq!(names, ["Together/CasualtiesMP.dll", "Together/dep.dll"]);
    }

    #[test]
    fn plugin_package_rejects_zip_slip_even_outside_selected_plugin_paths() {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file(
                "mod/BepInEx/plugins/Together/../outside.dll",
                SimpleFileOptions::default(),
            )
            .expect("add malicious entry");
        writer.write_all(b"bad").expect("write malicious entry");
        let source = writer.finish().expect("finish source zip").into_inner();
        assert!(extract_plugin_files(&source).is_err());
    }
}
