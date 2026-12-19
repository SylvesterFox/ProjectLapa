use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use serde::Serialize;

use crate::game::installation::ValidatedGameDirectory;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnityRuntime {
    Mono,
    Il2cpp,
    Unknown,
    Ambiguous,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutableArchitecture {
    X64,
    X86,
    Arm64,
    Unknown,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeReport {
    pub runtime: UnityRuntime,
    pub architecture: ExecutableArchitecture,
    pub unity_version: Option<String>,
    pub evidence: Vec<String>,
}

pub fn detect(game: &ValidatedGameDirectory) -> RuntimeReport {
    let data_directories = unity_data_directories(&game.root);
    let mut mono_evidence = Vec::new();
    let mut il2cpp_evidence = Vec::new();
    let mut unity_version = None;

    for data in &data_directories {
        if find_child(data, "Managed")
            .is_some_and(|managed| find_child(&managed, "Assembly-CSharp.dll").is_some())
        {
            mono_evidence.push(format!(
                "{} contains Managed/Assembly-CSharp.dll",
                data.display()
            ));
        }
        if let Some(global_managers) = find_child(data, "globalgamemanagers") {
            if unity_version.is_none() {
                unity_version = read_unity_version(&global_managers);
            }
        }
        if find_child(data, "il2cpp_data")
            .and_then(|directory| find_child(&directory, "Metadata"))
            .and_then(|directory| find_child(&directory, "global-metadata.dat"))
            .is_some()
        {
            il2cpp_evidence.push(format!(
                "{} contains il2cpp_data/Metadata/global-metadata.dat",
                data.display()
            ));
        }
    }

    if find_child(&game.root, "MonoBleedingEdge").is_some() && mono_evidence.is_empty() {
        mono_evidence.push("game root contains MonoBleedingEdge".to_owned());
    }
    if find_child(&game.root, "GameAssembly.dll").is_some() {
        il2cpp_evidence.push("game root contains GameAssembly.dll".to_owned());
    }

    let runtime = match (mono_evidence.is_empty(), il2cpp_evidence.is_empty()) {
        (false, true) => UnityRuntime::Mono,
        (true, false) => UnityRuntime::Il2cpp,
        (false, false) => UnityRuntime::Ambiguous,
        (true, true) => UnityRuntime::Unknown,
    };
    let evidence = mono_evidence.into_iter().chain(il2cpp_evidence).collect();

    RuntimeReport {
        runtime,
        architecture: read_pe_architecture(&game.executable),
        unity_version,
        evidence,
    }
}

fn unity_data_directories(game_root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(game_root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            (path.is_dir()
                && path.file_name().is_some_and(|name| {
                    name.to_string_lossy()
                        .to_ascii_lowercase()
                        .ends_with("_data")
                }))
            .then_some(path)
        })
        .collect()
}

fn find_child(parent: &Path, name: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(parent).ok()?;
    entries.flatten().find_map(|entry| {
        entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(name)
            .then(|| entry.path())
    })
}

fn read_pe_architecture(executable: &Path) -> ExecutableArchitecture {
    let Ok(mut file) = File::open(executable) else {
        return ExecutableArchitecture::Unknown;
    };
    let mut dos_header = [0_u8; 64];
    if file.read_exact(&mut dos_header).is_err() || &dos_header[..2] != b"MZ" {
        return ExecutableArchitecture::Unknown;
    }
    let pe_offset = u32::from_le_bytes([
        dos_header[0x3c],
        dos_header[0x3d],
        dos_header[0x3e],
        dos_header[0x3f],
    ]) as u64;
    if pe_offset > 16 * 1024 * 1024 || file.seek(SeekFrom::Start(pe_offset)).is_err() {
        return ExecutableArchitecture::Unknown;
    }
    let mut signature_and_machine = [0_u8; 6];
    if file.read_exact(&mut signature_and_machine).is_err()
        || &signature_and_machine[..4] != b"PE\0\0"
    {
        return ExecutableArchitecture::Unknown;
    }
    match u16::from_le_bytes([signature_and_machine[4], signature_and_machine[5]]) {
        0x8664 => ExecutableArchitecture::X64,
        0x014c => ExecutableArchitecture::X86,
        0xaa64 => ExecutableArchitecture::Arm64,
        _ => ExecutableArchitecture::Unknown,
    }
}

fn read_unity_version(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if metadata.len() > 8 * 1024 * 1024 {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    find_unity_version(&bytes)
}

fn find_unity_version(bytes: &[u8]) -> Option<String> {
    for start in 0..bytes.len().saturating_sub(10) {
        if bytes.get(start..start + 2) != Some(b"20") {
            continue;
        }
        let mut end = start;
        while end < bytes.len() && end - start < 24 {
            let byte = bytes[end];
            if !byte.is_ascii_digit()
                && byte != b'.'
                && byte != b'f'
                && byte != b'b'
                && byte != b'a'
            {
                break;
            }
            end += 1;
        }
        let candidate = std::str::from_utf8(&bytes[start..end]).ok()?;
        if valid_unity_version(candidate) {
            return Some(candidate.to_owned());
        }
    }
    None
}

fn valid_unity_version(value: &str) -> bool {
    let Some((before_suffix, suffix)) = value
        .split_once('f')
        .or_else(|| value.split_once('b'))
        .or_else(|| value.split_once('a'))
    else {
        return false;
    };
    let mut components = before_suffix.split('.');
    let year = components.next().and_then(|part| part.parse::<u16>().ok());
    let major = components.next().and_then(|part| part.parse::<u16>().ok());
    let patch = components.next().and_then(|part| part.parse::<u16>().ok());
    year.is_some_and(|year| (2000..=2100).contains(&year))
        && major.is_some()
        && patch.is_some()
        && components.next().is_none()
        && !suffix.is_empty()
        && suffix.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::{
        detect, find_unity_version, read_pe_architecture, ExecutableArchitecture, UnityRuntime,
    };
    use crate::game::installation::ValidatedGameDirectory;
    use std::{fs, path::Path};

    #[test]
    fn reads_unity_version_from_binary_data() {
        assert_eq!(
            find_unity_version(b"header\x002022.3.62f3\0tail"),
            Some("2022.3.62f3".to_owned())
        );
        assert_eq!(find_unity_version(b"2022.3.62x3"), None);
    }

    #[test]
    fn detects_pe_architecture_and_rejects_non_pe_files() {
        let directory = tempfile::tempdir().expect("temporary directory should be available");
        let executable = directory.path().join("game.exe");
        let mut pe = vec![0_u8; 0x80];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3c..0x40].copy_from_slice(&0x40_u32.to_le_bytes());
        pe[0x40..0x44].copy_from_slice(b"PE\0\0");
        pe[0x44..0x46].copy_from_slice(&0x8664_u16.to_le_bytes());
        fs::write(&executable, pe).expect("PE fixture should be written");
        assert_eq!(
            read_pe_architecture(&executable),
            ExecutableArchitecture::X64
        );
        assert_eq!(
            read_pe_architecture(Path::new("missing.exe")),
            ExecutableArchitecture::Unknown
        );
    }

    #[test]
    fn detects_unity_mono_and_il2cpp_from_installation_files() {
        let directory = tempfile::tempdir().expect("game folder should be available");
        let executable_path = directory.path().join("CasualtiesUnknown.exe");
        let mut pe = vec![0_u8; 0x80];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3c..0x40].copy_from_slice(&0x40_u32.to_le_bytes());
        pe[0x40..0x44].copy_from_slice(b"PE\0\0");
        pe[0x44..0x46].copy_from_slice(&0x8664_u16.to_le_bytes());
        fs::write(&executable_path, pe).expect("game executable fixture should be written");
        let data = directory.path().join("CasualtiesUnknown_Data");
        fs::create_dir_all(data.join("Managed")).expect("Mono data folder should be created");
        fs::write(data.join("Managed/Assembly-CSharp.dll"), b"assembly")
            .expect("Mono assembly should be written");
        fs::write(data.join("globalgamemanagers"), b"Unity 2022.3.62f3\0")
            .expect("Unity metadata should be written");
        let root = directory
            .path()
            .canonicalize()
            .expect("game folder canonicalizes");
        let game = ValidatedGameDirectory {
            root: root.clone(),
            executable: executable_path
                .canonicalize()
                .expect("executable canonicalizes"),
        };

        let report = detect(&game);
        assert_eq!(report.runtime, UnityRuntime::Mono);
        assert_eq!(report.architecture, ExecutableArchitecture::X64);
        assert_eq!(report.unity_version.as_deref(), Some("2022.3.62f3"));

        fs::write(root.join("GameAssembly.dll"), b"native runtime")
            .expect("IL2CPP runtime marker should be written");
        fs::create_dir_all(data.join("il2cpp_data/Metadata"))
            .expect("IL2CPP metadata folder should be created");
        fs::write(
            data.join("il2cpp_data/Metadata/global-metadata.dat"),
            b"metadata",
        )
        .expect("IL2CPP metadata should be written");
        assert_eq!(detect(&game).runtime, UnityRuntime::Ambiguous);
    }
}
