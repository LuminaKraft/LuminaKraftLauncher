use anyhow::{Result, anyhow};
use std::path::PathBuf;
use zip::ZipArchive;

/// Extract a ZIP file using standard Rust zip library
pub fn extract_zip(zip_path: &PathBuf, extract_to: &PathBuf) -> Result<()> {
    // Validate ZIP file exists and is readable
    if !zip_path.exists() {
        return Err(anyhow!("ZIP file not found: {}", zip_path.display()));
    }
    
    let file_size = std::fs::metadata(zip_path)?.len();
    if file_size == 0 {
        return Err(anyhow!("ZIP file is empty: {}", zip_path.display()));
    }
    
    // Create extraction directory
    if let Err(e) = std::fs::create_dir_all(extract_to) {
        return Err(anyhow!("Failed to create extraction directory {}: {}", extract_to.display(), e));
    }
    
    // Test write permissions
    let temp_test_file = extract_to.join("._temp_write_test");
    if let Err(e) = std::fs::write(&temp_test_file, b"write_test") {
        return Err(anyhow!("No write permissions in extraction directory {}: {}", extract_to.display(), e));
    }
    
    if temp_test_file.exists() {
        let _ = std::fs::remove_file(&temp_test_file);
    }
    
    // Parallel extraction
    use rayon::prelude::*;
    let mut archive = ZipArchive::new(std::fs::File::open(zip_path)?)
        .map_err(|e| anyhow!("Failed to read ZIP archive: {}", e))?;
    
    // Collect file info (index and name) to avoid repeated string searches (O(1) lookup vs O(n))
    let file_info: Vec<(usize, String)> = (0..archive.len())
        .filter_map(|i| {
            if let Ok(file) = archive.by_index(i) {
                if let Some(name) = file.enclosed_name() {
                    return Some((i, name.to_string_lossy().into_owned()));
                }
            }
            None
        })
        .collect();
    
    if file_info.is_empty() {
        return Err(anyhow!("No valid files found in ZIP archive"));
    }

    let failures = std::sync::Mutex::new(Vec::<String>::new());
    let record = |msg: String| {
        eprintln!("❌ {}", msg);
        if let Ok(mut f) = failures.lock() { f.push(msg); }
    };

    // One open archive per rayon work unit, not per entry: opening the file and parsing the
    // whole central directory for each of thousands of entries took minutes on big packs
    file_info.into_par_iter().for_each_init(
        || std::fs::File::open(zip_path).map_err(|e| e.to_string()).and_then(|f| ZipArchive::new(f).map_err(|e| e.to_string())),
        |archive, (index, name)| {
            let archive = match archive {
                Ok(archive) => archive,
                Err(e) => {
                    record(format!("{}: could not open ZIP archive: {}", name, e));
                    return;
                }
            };
            // Extract using index for maximum performance
            match archive.by_index(index) {
                Ok(mut file) => {
                    let output_path = extract_to.join(&name);

                    // Defense-in-depth: ensure extracted path stays within target dir
                    // enclosed_name() already strips `..`, but verify anyway
                    if !output_path.starts_with(extract_to) {
                        eprintln!("⚠️ Zip-slip blocked: {} escapes {}", output_path.display(), extract_to.display());
                        return;
                    }

                    if file.is_dir() {
                        if let Err(e) = std::fs::create_dir_all(&output_path) {
                            record(format!("{}: {}", name, e));
                        }
                    } else {
                        if let Some(parent) = output_path.parent() {
                            if let Err(e) = std::fs::create_dir_all(parent) {
                                record(format!("{}: {}", name, e));
                                return;
                            }
                        }

                        match std::fs::File::create(&output_path) {
                            Ok(mut output_file) => {
                                if let Err(e) = std::io::copy(&mut file, &mut output_file) {
                                    drop(output_file);
                                    let _ = std::fs::remove_file(&output_path);
                                    record(format!("{}: {}", name, e));
                                }
                            }
                            Err(e) => record(format!("{}: {}", name, e)),
                        }
                    }
                },
                Err(e) => record(format!("{} (index {}): {}", name, index, e)),
            }
        },
    );

    // A file that failed to extract would leave the modpack incomplete with no warning
    let failures = failures.into_inner().unwrap_or_default();
    if !failures.is_empty() {
        return Err(anyhow!(
            "Failed to extract {} modpack file(s) (antivirus or full disk?): {}",
            failures.len(),
            failures.iter().take(5).cloned().collect::<Vec<_>>().join("; ")
        ));
    }

    // Verify extraction worked
    match std::fs::read_dir(extract_to) {
        Ok(entries) => {
            let file_count = entries.count();
            if file_count == 0 {
                return Err(anyhow!("Extraction completed but no files were extracted"));
            }
        },
        Err(e) => {
            return Err(anyhow!("Cannot verify extraction - unable to read directory {}: {}", extract_to.display(), e));
        }
    }
    
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn make_zip(path: &PathBuf, files: &[(&str, &[u8])]) {
        let file = std::fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        for (name, data) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    /// A pack with thousands of small override files (configs, scripts, textures)
    fn make_big_zip(path: &PathBuf, entries: usize) -> Vec<(String, Vec<u8>)> {
        let file = std::fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let mut expected = Vec::new();
        zip.add_directory("overrides/empty-folder/", zip::write::SimpleFileOptions::default()).unwrap();
        for i in 0..entries {
            let name = format!("overrides/config/group-{}/file-{}.toml", i % 50, i);
            let data = format!("value = {}
", i).into_bytes();
            zip.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(&data).unwrap();
            expected.push((name, data));
        }
        zip.finish().unwrap();
        expected
    }

    #[test]
    fn many_entries_extract_to_exactly_the_same_bytes() {
        let dir = std::env::temp_dir().join(format!("lk-extract-many-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("pack.zip");
        let expected = make_big_zip(&zip_path, 1500);
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();

        extract_zip(&zip_path, &out).unwrap();

        for (name, data) in &expected {
            assert_eq!(&std::fs::read(out.join(name)).unwrap(), data, "{}", name);
        }
        assert!(out.join("overrides/empty-folder").is_dir(), "empty folders are kept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Timing, not a pass/fail check: `cargo test bench_extraction -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_extraction_of_5000_entries() {
        let dir = std::env::temp_dir().join(format!("lk-extract-bench-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("pack.zip");
        make_big_zip(&zip_path, 5000);
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();

        let started = std::time::Instant::now();
        extract_zip(&zip_path, &out).unwrap();
        println!("BENCH extract 5000 entries: {:?}", started.elapsed());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extracts_nested_files() {
        let dir = std::env::temp_dir().join(format!("lk-extract-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("pack.zip");
        make_zip(&zip_path, &[("manifest.json", b"{}"), ("overrides/config/a.toml", b"x=1")]);
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();

        extract_zip(&zip_path, &out).unwrap();

        assert_eq!(std::fs::read(out.join("overrides/config/a.toml")).unwrap(), b"x=1");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unwritable_target_fails_instead_of_reporting_success() {
        let dir = std::env::temp_dir().join(format!("lk-extract-fail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("pack.zip");
        make_zip(&zip_path, &[("manifest.json", b"{}"), ("overrides/config/a.toml", b"x=1")]);
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        // A *file* named "overrides" makes creating overrides/config impossible,
        // the same way an antivirus lock or a full disk would make a write fail.
        std::fs::write(out.join("overrides"), b"blocker").unwrap();

        let result = extract_zip(&zip_path, &out);

        assert!(result.is_err(), "extraction must fail when a file can't be written");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
