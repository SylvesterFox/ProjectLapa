use std::{
    collections::HashSet,
    io::{Cursor, Read},
    path::Path,
};

use sha2::{Digest, Sha256};
use zip::ZipArchive;

pub const MAX_ARCHIVE_BYTES: usize = 15 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 80 * 1024 * 1024;
const MAX_FILES: usize = 2048;

#[derive(Clone, Debug)]
pub struct ArchiveFile {
    pub relative_path: String,
    pub contents: Vec<u8>,
    pub sha256: String,
}

pub fn extract_archive(bytes: &[u8]) -> Result<Vec<ArchiveFile>, String> {
    if bytes.len() > MAX_ARCHIVE_BYTES {
        return Err("The loader archive exceeds the 15 MiB download limit.".to_owned());
    }

    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| format!("The downloaded loader is not a valid ZIP archive: {error}"))?;
    if archive.len() > MAX_FILES {
        return Err("The loader archive contains too many entries.".to_owned());
    }

    let mut files = Vec::new();
    let mut seen = HashSet::new();
    let mut total_size = 0_u64;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("Could not inspect loader archive entry: {error}"))?;
        let raw_name = std::str::from_utf8(entry.name_raw())
            .map_err(|_| "The loader archive contains a non-UTF-8 path.".to_owned())?
            .to_owned();
        let relative = validate_archive_path(&raw_name)?;

        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(format!(
                "The loader archive contains a symbolic link: {raw_name}"
            ));
        }
        if entry.is_dir() {
            continue;
        }
        if files.len() >= MAX_FILES {
            return Err("The loader archive contains too many files.".to_owned());
        }

        let declared_size = entry.size();
        if declared_size > MAX_FILE_BYTES {
            return Err(format!(
                "The loader archive contains an oversized file: {raw_name}"
            ));
        }
        total_size = total_size
            .checked_add(declared_size)
            .ok_or_else(|| "The loader archive size overflowed.".to_owned())?;
        if total_size > MAX_TOTAL_BYTES {
            return Err("The loader archive expands beyond the 80 MiB safety limit.".to_owned());
        }

        let key = relative.to_ascii_lowercase();
        if !seen.insert(key) {
            return Err(format!(
                "The loader archive contains duplicate paths: {raw_name}"
            ));
        }
        let mut contents = Vec::with_capacity(declared_size as usize);
        entry
            .by_ref()
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut contents)
            .map_err(|error| format!("Could not read loader archive entry {raw_name}: {error}"))?;
        if contents.len() as u64 != declared_size || contents.len() as u64 > MAX_FILE_BYTES {
            return Err(format!(
                "The loader archive entry size did not match: {raw_name}"
            ));
        }
        let digest = Sha256::digest(&contents);
        files.push(ArchiveFile {
            relative_path: relative,
            sha256: to_hex(&digest),
            contents,
        });
    }

    if files.is_empty() {
        return Err("The loader archive does not contain any files.".to_owned());
    }
    Ok(files)
}

pub fn validate_archive_path(name: &str) -> Result<String, String> {
    if name.is_empty()
        || name.starts_with('/')
        || name.starts_with('\\')
        || name.contains('\\')
        || name.contains(':')
        || name.contains('\0')
    {
        return Err(format!(
            "The loader archive contains an unsafe path: {name}"
        ));
    }

    let path = name.strip_suffix('/').unwrap_or(name);
    let parts: Vec<_> = path.split('/').collect();
    if Path::new(name).is_absolute()
        || parts.is_empty()
        || parts
            .iter()
            .any(|part| part.is_empty() || *part == "." || *part == "..")
    {
        return Err(format!(
            "The loader archive contains an unsafe path: {name}"
        ));
    }
    Ok(parts.join("/"))
}

pub fn to_hex(bytes: &[u8]) -> String {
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
    use super::{extract_archive, to_hex, validate_archive_path};
    use std::io::{Cursor, Write};

    #[test]
    fn rejects_zip_slip_and_windows_absolute_paths() {
        for path in [
            "../outside.dll",
            "BepInEx/../../outside",
            "BepInEx/./outside.dll",
            "/absolute.dll",
            "C:/outside.dll",
            "BepInEx\\..\\outside.dll",
        ] {
            assert!(
                validate_archive_path(path).is_err(),
                "accepted unsafe path {path}"
            );
        }
        assert_eq!(
            validate_archive_path("BepInEx/core/BepInEx.dll").unwrap(),
            "BepInEx/core/BepInEx.dll"
        );
    }

    #[test]
    fn renders_sha256_as_lowercase_hex() {
        assert_eq!(to_hex(&[0x01, 0xab, 0xff]), "01abff");
    }

    #[test]
    fn refuses_zip_slip_entries_during_archive_inspection() {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file("../outside.dll", zip::write::SimpleFileOptions::default())
            .expect("ZIP entry should be created");
        writer
            .write_all(b"unsafe")
            .expect("ZIP entry should be written");
        let archive = writer
            .finish()
            .expect("ZIP archive should finish")
            .into_inner();
        assert!(extract_archive(&archive).is_err());
    }
}
