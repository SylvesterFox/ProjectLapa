use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct ApplicationState {
    pub app_data_dir: PathBuf,
    pub database_path: PathBuf,
}
