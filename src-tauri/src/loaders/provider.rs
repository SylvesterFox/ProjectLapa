use std::path::Path;

use serde::Serialize;

use crate::game::installation::ValidatedGameDirectory;

use super::runtime::RuntimeReport;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub id: String,
    pub name: String,
    pub installed: bool,
    pub managed_by_app: bool,
    pub version: Option<String>,
    pub valid: bool,
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderStatus {
    pub game_configured: bool,
    pub game_path: Option<String>,
    pub runtime: Option<RuntimeReport>,
    pub provider: ProviderStatus,
    pub can_install: bool,
    pub can_uninstall: bool,
    pub logs: Vec<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallPlan {
    pub plan_id: String,
    pub provider_id: String,
    pub version: String,
    pub archive_name: String,
    pub sha256: String,
    pub file_count: usize,
    pub unpacked_bytes: u64,
    pub files: Vec<String>,
    pub conflicts: Vec<String>,
    pub is_update: bool,
}

pub trait ModLoaderProvider {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn detect(&self, game: &ValidatedGameDirectory, app_data_dir: &Path) -> ProviderStatus;
    fn get_installed_version(
        &self,
        game: &ValidatedGameDirectory,
        app_data_dir: &Path,
    ) -> Option<String>;
    fn install(
        &self,
        game: &ValidatedGameDirectory,
        archive: &Path,
        app_data_dir: &Path,
    ) -> Result<ProviderStatus, String>;
    fn update(
        &self,
        game: &ValidatedGameDirectory,
        archive: &Path,
        app_data_dir: &Path,
    ) -> Result<ProviderStatus, String>;
    fn uninstall(
        &self,
        game: &ValidatedGameDirectory,
        app_data_dir: &Path,
    ) -> Result<ProviderStatus, String>;
    fn validate(&self, game: &ValidatedGameDirectory, app_data_dir: &Path) -> Vec<String>;
    fn get_logs(&self, game: &ValidatedGameDirectory) -> Vec<String>;
}
