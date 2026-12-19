use std::path::{Path, PathBuf};

use thiserror::Error;

pub const GAME_EXECUTABLE: &str = "CasualtiesUnknown.exe";

#[derive(Debug, Error)]
pub enum GamePathError {
    #[error("the selected path does not exist or cannot be accessed")]
    NotAccessible,
    #[error("the selected path is not a directory")]
    NotDirectory,
    #[error("CasualtiesUnknown.exe was not found in the selected directory")]
    ExecutableMissing,
    #[error("the game executable resolves outside the selected directory")]
    ExecutableOutsideDirectory,
    #[error("the Steam manifest contains an invalid install directory")]
    InvalidInstallDirectory,
}

#[derive(Clone, Debug)]
pub struct ValidatedGameDirectory {
    pub root: PathBuf,
    pub executable: PathBuf,
}

pub fn validate_directory(path: &Path) -> Result<ValidatedGameDirectory, GamePathError> {
    let root = path
        .canonicalize()
        .map_err(|_| GamePathError::NotAccessible)?;
    if !root.is_dir() {
        return Err(GamePathError::NotDirectory);
    }

    let executable = root
        .join(GAME_EXECUTABLE)
        .canonicalize()
        .map_err(|_| GamePathError::ExecutableMissing)?;
    if !executable.is_file() {
        return Err(GamePathError::ExecutableMissing);
    }
    if !executable.starts_with(&root) {
        return Err(GamePathError::ExecutableOutsideDirectory);
    }

    Ok(ValidatedGameDirectory { root, executable })
}

pub fn validate_install_directory(value: &str) -> Result<&str, GamePathError> {
    if value.is_empty()
        || value == "."
        || value == ".."
        || value.contains('/')
        || value.contains('\\')
        || value.contains(':')
    {
        return Err(GamePathError::InvalidInstallDirectory);
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{validate_directory, validate_install_directory, GamePathError, GAME_EXECUTABLE};

    #[test]
    fn validates_only_a_folder_with_the_game_executable() {
        let directory = tempfile::tempdir().expect("temporary directory should be available");
        assert!(matches!(
            validate_directory(directory.path()),
            Err(GamePathError::ExecutableMissing)
        ));

        let executable = directory.path().join(GAME_EXECUTABLE);
        fs::write(&executable, b"fixture").expect("fixture executable should be created");
        let result = validate_directory(directory.path()).expect("game directory should validate");

        assert_eq!(
            result.root,
            directory
                .path()
                .canonicalize()
                .expect("directory canonicalizes")
        );
        assert_eq!(
            result.executable,
            executable.canonicalize().expect("executable canonicalizes")
        );
    }

    #[test]
    fn rejects_manifest_install_directory_traversal() {
        assert!(validate_install_directory("Casualties Unknown").is_ok());
        assert!(matches!(
            validate_install_directory("../outside"),
            Err(GamePathError::InvalidInstallDirectory)
        ));
        assert!(matches!(
            validate_install_directory("C:\\outside"),
            Err(GamePathError::InvalidInstallDirectory)
        ));
    }
}
