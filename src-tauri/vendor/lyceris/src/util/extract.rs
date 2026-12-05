use std::{fs::{create_dir_all, File}, io::Read, path::{Path, PathBuf}};
use zip::read::ZipArchive;

/// Extracts all files from a ZIP archive to the specified output directory.
///
/// # Parameters
/// - `zip_path`: The path to the ZIP file to extract.
/// - `output_dir`: The directory where the files should be extracted.
///
/// # Returns
/// A result indicating success or failure of the extraction operation.
pub fn extract_file<P: AsRef<Path>>(zip_path: &P, output_dir: &P) -> crate::Result<()> {
    let file = File::open(zip_path)?;

    create_dir_all(output_dir)?;

    let mut archive = ZipArchive::new(file)?;

    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let file_path = file.mangled_name()?;

        if file.is_dir() {
            let directory_path = &output_dir.as_ref().join(file_path);
            std::fs::create_dir_all(directory_path)?;
        } else {
            let mut file_buffer = File::create(output_dir.as_ref().join(file_path))?;
            std::io::copy(&mut file, &mut file_buffer)?;
        }
    }

    Ok(())
}

/// Extracts a specific file from a ZIP archive.
///
/// # Parameters
/// - `zip_path`: The path to the ZIP file.
/// - `file_name`: The name of the file to extract.
/// - `output_file`: The path where the extracted file should be saved.
///
/// # Returns
/// A result indicating success or failure of the extraction operation.
pub fn extract_specific_file<P: AsRef<Path>>(
    zip_path: &P,
    file_name: &str,
    output_file: &P,
) -> crate::Result<()> {
    checked_relative(file_name)?;
    let mut archive = ZipArchive::new(File::open(zip_path)?)?;
    let entry = archive.by_name(file_name)?;
    write_checked_file(output_file.as_ref(), entry)
}


/// Extracts the optional Maven tree from a verified loader installer.
pub fn extract_specific_directory<P: AsRef<Path>>(
    zip_path: &P,
    dir_name: &str,
    output_dir: &P,
) -> crate::Result<()> {
    let mut archive = ZipArchive::new(File::open(zip_path)?)?;
    let prefix = format!("{}/", dir_name.trim_matches('/'));
    let mut plan = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut total = 0u64;
    const MAX_EXTRACTED: u64 = 512 * 1024 * 1024;

    for index in 0..archive.len() {
        let entry = archive.by_index(index)?;
        let entry_name = entry.name()?;
        let Some(name) = entry_name.strip_prefix(&prefix) else { continue };
        if name.is_empty() && entry.is_dir() {
            continue;
        }
        let relative = checked_relative(name.trim_end_matches('/'))?;
        if entry.is_symlink() || (!entry.is_dir() && !entry.is_file())
            || !seen.insert(relative.to_string_lossy().to_lowercase())
        {
            return Err(crate::Error::Fail(format!("Invalid or duplicate loader entry: {name}")));
        }
        if entry.is_dir() {
            continue;
        }
        total = total.checked_add(entry.size()).filter(|total| *total <= MAX_EXTRACTED)
            .ok_or_else(|| crate::Error::Fail("Loader archive exceeds extraction limit".into()))?;
        plan.push((index, relative));
    }

    // Some loader installers obtain every library remotely and have no embedded Maven tree.
    if plan.is_empty() {
        return Ok(());
    }

    let stage = tempfile::tempdir()?;
    // macOS may expose the system temporary directory through /var -> /private/var.
    // Resolve the freshly created private directory, then check every archive-controlled child.
    let staging_root = stage.path().canonicalize()?;
    for (index, relative) in &plan {
        let entry = archive.by_index(*index)?;
        write_checked_file(staging_root.join(relative).as_path(), entry)?;
    }

    for (_, relative) in plan {
        let destination = output_dir.as_ref().join(&relative);
        let source = staging_root.join(relative);
        let size = source.metadata()?.len();
        publish_file(&destination, File::open(source)?, size)?;
    }
    Ok(())
}

fn checked_relative(name: &str) -> crate::Result<PathBuf> {
    let invalid = name.is_empty() || name.split('/').any(|part| {
        let device = part.split('.').next().unwrap_or("").to_ascii_uppercase();
        part.is_empty() || part.ends_with(['.', ' '])
            || part.chars().any(|c| c.is_control() || matches!(c, '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*'))
            || matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (device.starts_with("COM") || device.starts_with("LPT")) && device.len() == 4
                && device.as_bytes()[3].is_ascii_digit()
    });
    if invalid {
        return Err(crate::Error::Fail(format!("Unsafe loader entry: {name}")));
    }
    Ok(PathBuf::from(name))
}

fn is_link(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT also covers junctions.
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn ensure_real_dir(path: &Path) -> std::io::Result<()> {
    if path.as_os_str().is_empty() {
        return Ok(());
    }
    if let Some(parent) = path.parent().filter(|_| path.file_name().is_some()) {
        ensure_real_dir(parent)?;
    }
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() && !is_link(&meta) => Ok(()),
        Ok(_) => Err(std::io::Error::other("Loader destination is not a regular directory")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            match std::fs::create_dir(path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => ensure_real_dir(path),
                Err(error) => Err(error),
            }
        }
        Err(error) => Err(error),
    }
}

fn write_checked_file(path: &Path, entry: zip::read::ZipFile<'_, File>) -> crate::Result<()> {
    if !entry.is_file() || entry.is_symlink() || entry.size() > 512 * 1024 * 1024 {
        return Err(crate::Error::Fail("Invalid loader archive file".into()));
    }
    let size = entry.size();
    publish_file(path, entry, size)
}

fn publish_file(path: &Path, reader: impl Read, size: u64) -> crate::Result<()> {
    let parent = path.parent().ok_or_else(|| crate::Error::Fail("Missing loader destination".into()))?;
    ensure_real_dir(parent)?;
    match std::fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() || is_link(&meta) => {
            return Err(crate::Error::Fail("Loader destination is not a regular file".into()));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }

    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    if std::io::copy(&mut reader.take(size + 1), &mut temporary)? != size {
        return Err(crate::Error::Fail("Loader archive entry size mismatch".into()));
    }
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    Ok(())
}

/// Reads a specific file from a JAR (ZIP) archive.
///
/// # Parameters
/// - `zip_path`: The path to the ZIP file.
/// - `file_name`: The name of the file to read.
///
/// # Returns
/// A result containing the file's contents as a string or an error if the file is not found.
pub fn read_file_from_jar<P: AsRef<Path>>(
    zip_path: &P,
    file_name: &str,
) -> crate::Result<String> {
    let file = File::open(zip_path)?;
    let mut archive = ZipArchive::new(file)?;

    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        if file.name()? == file_name {
            let mut buffer = String::new();
            file.read_to_string(&mut buffer)?;
            return Ok(buffer);
        }
    }

    Err(crate::Error::NotFound(format!(
        "File '{}' in the ZIP archive",
        file_name
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn extracts_the_optional_maven_tree_and_skips_unrelated_entries() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("installer.jar");
        let mut zip = zip::ZipWriter::new(File::create(&archive).unwrap());
        zip.start_file("maven/example/library.jar", SimpleFileOptions::default()).unwrap();
        zip.write_all(b"library").unwrap();
        zip.start_file("unrelated.txt", SimpleFileOptions::default()).unwrap();
        zip.finish().unwrap();

        let out = dir.path().canonicalize().unwrap().join("out");
        extract_specific_directory(&archive, "maven", &out).unwrap();
        assert_eq!(std::fs::read(out.join("example/library.jar")).unwrap(), b"library");
        assert!(!out.join("unrelated.txt").exists());
        extract_specific_directory(&archive, "optional", &out).unwrap();
    }
}
