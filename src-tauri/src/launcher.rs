use crate::{Modpack, InstanceMetadata, UserSettings, filesystem, minecraft, meta::{MetaDirectories, InstanceDirectories}};
use tauri::AppHandle;
use crate::modpack::{extract_zip, curseforge, modrinth};
use crate::utils::{cleanup_temp_file, download_file};
use std::collections::HashSet;
use anyhow::{Result, anyhow};
use dirs::data_dir;

use serde_json;

/// Install a modpack to the instances directory
pub async fn install_modpack(modpack: Modpack) -> Result<()> {
    let app_data_dir = data_dir()
        .ok_or_else(|| anyhow!("Failed to get app data directory"))?
        .join("LKLauncher");

    // Generate a unique, human-readable folder name based on the modpack name
    let folder_name = filesystem::generate_instance_folder_name(&modpack.name)?;
    let instance_dir = app_data_dir.join("instances").join(&folder_name);
    
    // Create instance directory
    if instance_dir.exists() {
        std::fs::remove_dir_all(&instance_dir)?;
    }
    std::fs::create_dir_all(&instance_dir)?;
    
    // Download modpack
    let temp_zip_path = app_data_dir.join("temp").join(format!("{}.zip", modpack.id));
    std::fs::create_dir_all(temp_zip_path.parent().unwrap())?;
    
    println!("Downloading instance files from: {}", modpack.url_modpack_zip);
    download_file(&modpack.url_modpack_zip, &temp_zip_path).await?;
    
    // Extract modpack
    println!("Extracting instance to: {}", instance_dir.display());
    extract_zip(&temp_zip_path, &instance_dir)?;
    
    // Clean up temporary file
    if temp_zip_path.exists() {
        std::fs::remove_file(&temp_zip_path)?;
    }
    
    // Create instance metadata
    let metadata = InstanceMetadata {
        id: modpack.id.clone(),
        name: modpack.name.clone(),
        version: modpack.version.clone(),
        installed_at: chrono::Utc::now().to_rfc3339(),
        modloader: modpack.modloader.clone(),
        modloader_version: modpack.modloader_version.clone(),
        minecraft_version: modpack.minecraft_version.clone(),
        recommended_ram: None,
        ram_allocation: Some("global".to_string()), // Use global RAM by default
        custom_ram: None,
        integrity: None, // No integrity tracking for this simple path
        category: None,  // No category for basic installs
        allow_custom_mods: Some(true),  // Allow custom mods by default for basic installs
        allow_custom_resourcepacks: Some(true),  // Allow custom resourcepacks by default for basic installs
        custom_protected_paths: None,
    };
    
    filesystem::save_instance_metadata(&metadata).await?;
    
    println!("Instance installation completed successfully!");
    Ok(())
}

/// Validate modpack configuration before installation
pub fn validate_modpack(modpack: &Modpack) -> Result<()> {
    // Check if mod loader is supported
    if !modpack.modloader.is_empty() && !minecraft::is_loader_supported(&modpack.modloader) {
        return Err(anyhow!("Unsupported mod loader: {}", modpack.modloader));
    }
    
    // Check if Minecraft version is supported for the mod loader
    if !modpack.modloader.is_empty() {
        if !minecraft::is_version_supported(&modpack.minecraft_version, &modpack.modloader) {
            return Err(anyhow!(
                "Minecraft version {} is not supported for {} (minimum version: {})",
                modpack.minecraft_version,
                modpack.modloader,
                minecraft::get_min_forge_version()
            ));
        }
    }
    
    // Validate that required fields are not empty
    if modpack.id.is_empty() {
        return Err(anyhow!("Modpack ID cannot be empty"));
    }

    if modpack.minecraft_version.is_empty() {
        return Err(anyhow!("Minecraft version cannot be empty"));
    }

    Ok(())
}

/// Install a modpack (always uses meta storage like Modrinth)
pub async fn install_modpack_with_shared_storage<F>(
    modpack: Modpack,
    settings: UserSettings,
    emit_progress: F,
    force_clean_install: bool,
) -> Result<Vec<serde_json::Value>>
where
    F: Fn(String, f32, String) + Send + Sync + 'static + Clone,
{
    // Validate URL is present for installation
    if modpack.url_modpack_zip.is_empty() {
        return Err(anyhow!("Modpack download URL cannot be empty for installation"));
    }

    let app_data_dir = data_dir()
        .ok_or_else(|| anyhow!("Failed to get app data directory"))?
        .join("LKLauncher");

    // Initialize meta and instance directories
    let meta_dirs = MetaDirectories::init().await?;
    let instance_dirs = InstanceDirectories::new(&modpack.id)?;

    emit_progress("progress.initializing".to_string(), 5.0, "initializing".to_string());

    // Check if instance already exists
    let is_update = instance_dirs.instance_dir.exists();

    // For updates/reinstalls, read existing metadata to get old installed files and detect if aggressive cleanup needed
    // Aggressive cleanup (disk vs manifest) happens when:
    // 1. force_clean_install=true (user explicitly wants reset via reinstall), OR
    // 2. Legacy instance (integrity.version < 2)
    let (old_installed_files, do_aggressive_cleanup) = if is_update {
        emit_progress("progress.checking".to_string(), 10.0, "checking".to_string());
        
        match filesystem::get_instance_metadata(&modpack.id).await {
            Ok(Some(existing_metadata)) => {
                // Check if this is a legacy instance (integrity version < 2)
                let is_legacy = existing_metadata.integrity
                    .as_ref()
                    .map(|i| i.version < 2)
                    .unwrap_or(true); // No integrity = legacy
                
                // Get old installed files from integrity data
                let old_files: HashSet<String> = existing_metadata.integrity
                    .as_ref()
                    .map(|i| i.file_hashes.keys().cloned().collect())
                    .unwrap_or_default();
                
                // Force aggressive cleanup for reinstall OR legacy migration
                let aggressive = force_clean_install || is_legacy;
                
                if force_clean_install {
                    println!("🔄 Reinstall mode: will perform aggressive cleanup (reset to clean state)");
                } else if is_legacy {
                    println!("🔄 Detected legacy instance (integrity v{}) - will perform migration cleanup", 
                        existing_metadata.integrity.as_ref().map(|i| i.version).unwrap_or(0));
                } else {
                    println!("📋 Update flow: {} files tracked from previous version", old_files.len());
                }
                
                (Some(old_files), aggressive)
            },
            _ => {
                println!("⚠️ Could not read existing metadata, treating as fresh install");
                (None, false)
            }
        }
    } else {
        // Fresh install - no old files, not legacy
        instance_dirs.ensure_directories().await?;
        (None, false)
    };

    emit_progress("progress.installingMinecraft".to_string(), 15.0, "installing_minecraft".to_string());

    // Install Minecraft to meta storage if not already installed
    if !meta_dirs.is_version_installed(&modpack.minecraft_version).await {
        emit_progress("progress.downloadingMinecraft".to_string(), 20.0, "downloading_minecraft".to_string());
        
        // Bounded retry loop for Minecraft installation (libraries/assets).
        // Max 20 attempts (~100s with 5s sleep) prevents indefinite hang on degraded networks.
        const MAX_NETWORK_RETRIES: u32 = 20;
        let mut attempt: u32 = 0;
        loop {
            match minecraft::install_minecraft_with_lyceris_progress(&modpack, &settings, meta_dirs.meta_dir.clone(), {
                let emit_progress = emit_progress.clone();
                move |message: String, percentage: f32, step: String| {
                    let final_percentage = 20.0 + (percentage * 0.4); // 40% del total para Minecraft
                    emit_progress(message, final_percentage, step);
                }
            }).await {
                Ok(_) => break, // Success
                Err(e) => {
                    let error_msg = e.to_string();
                    println!("DEBUG: Minecraft Install error: {:?}", e); // Debug log

                    // Check for network error - Bounded retry
                    if error_msg.contains("Error de red") || error_msg.contains("TIMEDOUT") || error_msg.contains("unreachable") || error_msg.to_lowercase().contains("offline")
                        || error_msg.contains("dns") || error_msg.contains("connection closed") || error_msg.contains("hyper::Error") {

                        attempt += 1;
                        if attempt >= MAX_NETWORK_RETRIES {
                            println!("❌ Max network retries ({}) exceeded installing Minecraft", MAX_NETWORK_RETRIES);
                            return Err(anyhow::anyhow!(
                                "Network error installing Minecraft after {} attempts: {}",
                                MAX_NETWORK_RETRIES, error_msg
                            ));
                        }

                        emit_progress("progress.waitingForNetwork".to_string(), 20.0, "waiting_for_network".to_string());
                        println!("⚠️ Network error installing Minecraft (attempt {}/{}), waiting...", attempt, MAX_NETWORK_RETRIES);
                        tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
                        continue;
                    }

                    return Err(e); // Fatal error
                }
            }
        }

        // Mark version as installed
        meta_dirs.mark_libraries_installed(&modpack.minecraft_version).await?;
    } else {
        emit_progress("Minecraft ya instalado".to_string(), 60.0, "minecraft_already_installed".to_string());
    }

    // Previously we created symlinks/junctions from the instance to the shared meta storage.
    // That logic has been removed: Lyceris is now configured to read libraries/assets directly
    // from the meta directory, so no additional linking or copying is necessary here.

    // Install modpack files
    emit_progress("progress.installingModpackFiles".to_string(), 70.0, "installing_modpack_files".to_string());
    
    // Variable to store recommended RAM from manifest
    // Variable to store recommended RAM from manifest
    let mut recommended_ram_from_manifest: Option<u32> = None;
    
    // Variables to store modpack processing results
    let mut zip_hash_calculated: Option<String> = None;
    let mut managed_files_set = HashSet::new();
    let (failed_mods, zip_hash) = if !modpack.url_modpack_zip.is_empty() {
        // Download and extract modpack
        let temp_zip_path = app_data_dir.join("temp").join(format!("{}.zip", modpack.id));
        std::fs::create_dir_all(temp_zip_path.parent().unwrap())?;

        // Check if it's a local file path or remote URL
        let is_local_file = !modpack.url_modpack_zip.starts_with("http://") &&
                           !modpack.url_modpack_zip.starts_with("https://");

        if is_local_file {
            // It's a local file, just copy it
            emit_progress("progress.copyingModpack".to_string(), 75.0, "copying_modpack".to_string());
            std::fs::copy(&modpack.url_modpack_zip, &temp_zip_path)?;
        } else {
            // It's a remote URL, download it with retry logic
            let max_download_retries = 3;
            let mut failed_attempts = 0;
            let mut total_attempts = 0;
            
            loop {
                total_attempts += 1;
                
                if total_attempts > 1 {
                     // Determine message based on why we are retrying?
                     // For now just generic retry message unless we are in network wait
                     // Actually, if we just came from network wait, we might want to say "Resuming..."
                     // But emit_progress is transient.
                     
                     // Only show "Retrying" if it's NOT just a network blip that we handled silently?
                     // No, let's simple logic:
                     emit_progress(
                        format!("progress.retryingDownload|{}/{}", failed_attempts + 1, max_download_retries),
                        75.0,
                        "retrying_download".to_string()
                    );
                } else {
                    emit_progress("progress.downloadingModpackFiles".to_string(), 75.0, "downloading_modpack".to_string());
                }
                
                // Attempt download
                match download_file(&modpack.url_modpack_zip, &temp_zip_path).await {
                    Ok(()) => {
                        // Verify ZIP SHA256 if expected hash is provided
                        if let Some(expected_sha256) = &modpack.file_sha256 {
                            emit_progress("progress.verifyingDownload".to_string(), 78.0, "verifying_download".to_string());
                            
                            // Use spawn_blocking for CPU-intensive hashing
                            let zip_path = temp_zip_path.clone();
                            let hash_result = tokio::task::spawn_blocking(move || {
                                crate::modpack::integrity::hash_file(&zip_path)
                            }).await?;

                            match hash_result {
                                Ok(actual_sha256) => {
                                    if actual_sha256 != *expected_sha256 {
                                        // Clean up the corrupted file
                                        let _ = std::fs::remove_file(&temp_zip_path);
                                        
                                        failed_attempts += 1;
                                        if failed_attempts >= max_download_retries {
                                            return Err(anyhow!(
                                                "Descarga corrupta: el hash SHA256 no coincide después de {} intentos.\nEsperado: {}...\nRecibido: {}...",
                                                max_download_retries,
                                                &expected_sha256[..16.min(expected_sha256.len())],
                                                &actual_sha256[..16.min(actual_sha256.len())]
                                            ));
                                        }
                                        
                                        println!("⚠️ SHA256 mismatch, retrying download (attempt {}/{})", failed_attempts, max_download_retries);
                                        tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;
                                        continue; // Retry
                                    }
                                    println!("✅ ZIP SHA256 verified: {}...", &actual_sha256[..16.min(actual_sha256.len())]);
                                    
                                    // Store the hash to avoid re-calculating it later
                                    zip_hash_calculated = Some(actual_sha256);
                                }
                                Err(e) => {
                                    eprintln!("⚠️ Could not verify ZIP SHA256: {}", e);
                                    // Continue anyway - don't block installation for verification failures
                                }
                            }
                        }
                        break; // Download successful
                    }
                    Err(e) => {
                        let _ = std::fs::remove_file(&temp_zip_path);
                        let error_msg = e.to_string();
                        println!("DEBUG: Modpack Zip Download error caught: {:?}", e); // Debug log
                        
                        // Check for network error - Infinite Retry
                        if error_msg.contains("Error de red") || error_msg.contains("TIMEDOUT") || error_msg.contains("unreachable") || error_msg.to_lowercase().contains("offline") {
                             emit_progress("progress.waitingForNetwork".to_string(), 75.0, "waiting_for_network".to_string());
                             println!("⚠️ Network error downloading ZIP, waiting for connection...");
                             tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
                             // Do not increment failed_attempts
                             continue;
                        }
                        
                        failed_attempts += 1;
                        if failed_attempts >= max_download_retries {
                            return Err(anyhow!("Error al descargar el modpack después de {} intentos: {}", max_download_retries, e));
                        }
                        
                        println!("⚠️ Download failed, retrying (attempt {}/{}): {}", failed_attempts, max_download_retries, e);
                        tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;
                        continue; // Retry
                    }
                }
            }
        }
        
        

        // Calculate ZIP hash for integrity data if not already done
        let calculated_zip_hash = if modpack.category.as_ref().map(|c| c == "official" || c == "partner").unwrap_or(false) {
            if let Some(hash) = zip_hash_calculated {
                println!("🔐 Using already verified ZIP hash: {}...", &hash[0..8.min(hash.len())]);
                Some(hash)
            } else {
                let zip_path = temp_zip_path.clone();
                let hash_result = tokio::task::spawn_blocking(move || {
                    crate::modpack::integrity::hash_file(&zip_path)
                }).await?;

                match hash_result {
                    Ok(hash) => {
                        println!("🔐 Calculated ZIP hash: {}...", &hash[0..8.min(hash.len())]);
                        Some(hash)
                    },
                    Err(e) => {
                        eprintln!("⚠️ Warning: Failed to calculate ZIP hash: {}", e);
                        None
                    }
                }
            }
        } else {
            None
        };

        // Check if it's a CurseForge modpack (manifest.json) or Modrinth modpack (modrinth.index.json)
        let is_modrinth_modpack = match lyceris::util::extract::read_file_from_jar(&temp_zip_path, "modrinth.index.json") {
            Ok(_) => true,
            Err(_) => false,
        };
        
        let is_curseforge_modpack = match lyceris::util::extract::read_file_from_jar(&temp_zip_path, "manifest.json") {
            Ok(_) => true,
            Err(_) => false,
        };

        let result_failed_mods = if is_modrinth_modpack {
            // Process as Modrinth modpack (.mrpack)
            emit_progress("progress.processingModrinth".to_string(), 70.0, "processing_modrinth".to_string());
            
            let (_mr_modloader, _mr_loader_version, _mr_mc_version, recommended_ram, failed_mods, managed_files) = modrinth::process_modrinth_modpack_with_failed_tracking(
                &temp_zip_path,
                &instance_dirs.instance_dir,
                {
                    let emit_progress = emit_progress.clone();
                    move |message: String, percentage: f32, step: String| {
                        let final_percentage = 70.0 + (percentage * 0.30);
                        emit_progress(message, final_percentage, step);
                    }
                },
                modpack.category.as_deref(),
                modpack.allow_custom_mods.unwrap_or(true),
                modpack.allow_custom_resourcepacks.unwrap_or(true),
                modpack.custom_protected_paths.clone(),
                old_installed_files.clone(),
                do_aggressive_cleanup,
                settings.max_concurrent_downloads.map(|v| v as usize),
            ).await?;

            managed_files_set = managed_files;

            recommended_ram_from_manifest = recommended_ram;
            failed_mods
        } else if is_curseforge_modpack {
            // Process as CurseForge modpack
            emit_progress("progress.processingCurseforge".to_string(), 70.0, "processing_curseforge".to_string());
            
            let anon_key = settings.supabase_anon_key.as_deref().unwrap_or("").trim_matches('"');
            curseforge::downloader::set_proxy_base_url(settings.supabase_url.as_deref());
            let auth_token = if let Some(supabase_token) = &settings.supabase_access_token {
                Some(format!("Bearer {}", supabase_token))
            } else {
                Some(format!("Bearer {}", anon_key))
            };

            let (_cf_modloader, _cf_version, recommended_ram, failed_mods, managed_files) = curseforge::process_curseforge_modpack_with_failed_tracking(
                &temp_zip_path,
                &instance_dirs.instance_dir,
                {
                    let emit_progress = emit_progress.clone();
                    move |message: String, percentage: f32, step: String| {
                        let final_percentage = 70.0 + (percentage * 0.30);
                        emit_progress(message, final_percentage, step);
                    }
                },
                auth_token.as_deref(),
                anon_key,
                modpack.category.as_deref(),
                modpack.allow_custom_mods.unwrap_or(true),
                modpack.allow_custom_resourcepacks.unwrap_or(true),
                modpack.custom_protected_paths.clone(),
                old_installed_files.clone(),
                do_aggressive_cleanup,
                settings.max_concurrent_downloads.map(|v| v as usize),
            ).await?;

            managed_files_set = managed_files;

            recommended_ram_from_manifest = recommended_ram;
            failed_mods
        } else {
            // Regular ZIP modpack (no manifest)
            emit_progress("progress.extractingModpack".to_string(), 85.0, "extracting_modpack".to_string());
            extract_zip(&temp_zip_path, &instance_dirs.instance_dir)?;
            Vec::new()
        };
        
        // Cleanup strictly AFTER processing and hashing
        cleanup_temp_file(&temp_zip_path);
        
        (result_failed_mods, calculated_zip_hash)
    } else {
        (Vec::new(), None)
    };

    // Finalization steps after modpack processing
    emit_progress("progress.savingInstanceConfig".to_string(), 96.0, "saving_instance_config".to_string());

    // Calculate integrity data (using the zip hash we calculated earlier)
    // Save integrity for:
    // 1. Official/partner modpacks (always tracked)
    // 2. Any modpack with protection enabled (any flag is false)
    let is_managed_category = modpack.category.as_ref()
        .map(|c| c == "official" || c == "partner")
        .unwrap_or(false);
    let has_protection = modpack.allow_custom_mods == Some(false)
        || modpack.allow_custom_resourcepacks == Some(false)
        || modpack.custom_protected_paths.as_ref().map(|v| !v.is_empty()).unwrap_or(false);
    
    let integrity_data = if is_managed_category || has_protection {
        emit_progress("progress.calculatingIntegrity".to_string(), 97.0, "calculating_integrity".to_string());
        match crate::modpack::integrity::create_integrity_data_from_list(&instance_dirs.instance_dir, &managed_files_set, zip_hash) {
            Ok(data) => {
                println!("🔐 Integrity data calculated: {} files tracked", data.file_hashes.len());
                Some(data)
            }
            Err(e) => {
                eprintln!("⚠️ Warning: Failed to calculate integrity data: {}", e);
                None
            }
        }
    } else {
        None
    };

    // Save instance metadata
    let metadata = InstanceMetadata {
        id: modpack.id.clone(),
        name: modpack.name.clone(),
        version: modpack.version.clone(),
        installed_at: chrono::Utc::now().to_rfc3339(),
        modloader: modpack.modloader.clone(),
        modloader_version: modpack.modloader_version.clone(),
        minecraft_version: modpack.minecraft_version.clone(),
        recommended_ram: recommended_ram_from_manifest,
        ram_allocation: Some(if recommended_ram_from_manifest.is_some() { "recommended".to_string() } else { "global".to_string() }),
        custom_ram: None,
        integrity: integrity_data,
        category: modpack.category.clone(),
        // Whether custom mods are allowed (only relevant for official/partner)
        allow_custom_mods: modpack.allow_custom_mods,
        // Whether custom resource packs are allowed (only relevant for official/partner)
        allow_custom_resourcepacks: modpack.allow_custom_resourcepacks,
        // Custom relative paths to protect from modification
        custom_protected_paths: modpack.custom_protected_paths.clone(),
    };
    
    filesystem::save_instance_metadata(&metadata).await?;

    // Save rich modpack metadata for UI display (non-fatal if fails)
    if let Err(e) = filesystem::save_modpack_metadata(&modpack).await {
        eprintln!("⚠️  Warning: Failed to save modpack metadata cache: {}", e);
    }

    emit_progress("progress.finalizingInstallation".to_string(), 98.0, "finalizing_installation".to_string());

    emit_progress("progress.installationCompleted".to_string(), 100.0, "completed".to_string());
    if failed_mods.is_empty() {
        println!("✅ Instance installation completed successfully!");
    } else {
        println!("⚠️ Instance installation completed with {} failed mods.", failed_mods.len());
    }
    
    Ok(failed_mods)
}



/// Launch a modpack (always uses meta storage like Modrinth) with token refresh support
pub async fn launch_modpack_with_shared_storage_and_token_refresh(
    modpack: Modpack,
    settings: UserSettings,
    app: tauri::AppHandle,
) -> Result<()> {
    minecraft::launch_minecraft_with_token_refresh(modpack, settings, app).await
}

/// Get meta storage information for the UI
pub async fn get_meta_storage_info() -> Result<serde_json::Value> {
    let meta_dirs = MetaDirectories::init().await?;
    
    let total_size = meta_dirs.get_meta_size().await?;
    let minecraft_versions_count = meta_dirs.get_minecraft_versions_count().await?;
    let java_installations_count = meta_dirs.get_java_installations_count().await?;
    
    Ok(serde_json::json!({
        "total_size": total_size,
        "total_size_formatted": format_bytes(total_size),
        "meta_path": meta_dirs.meta_dir.display().to_string(),
        "minecraft_versions_count": minecraft_versions_count,
        "java_installations_count": java_installations_count
    }))
}

/// Clean up meta storage by removing unused resources
pub async fn cleanup_meta_storage() -> Result<Vec<String>> {
    // This would require analyzing what's currently in use by active instances
    // For now, just return an empty list (no cache to clear)
    Ok(Vec::new())
}

/// Return list of Minecraft versions stored in meta
pub async fn list_minecraft_versions() -> Result<Vec<String>> {
    let meta_dirs = MetaDirectories::init().await?;
    meta_dirs.get_minecraft_versions_list().await
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit_index = 0;
    
    while size >= 1024.0 && unit_index < UNITS.len() - 1 {
        size /= 1024.0;
        unit_index += 1;
    }
    
    if unit_index == 0 {
        format!("{} {}", bytes, UNITS[unit_index])
    } else {
        format!("{:.1} {}", size, UNITS[unit_index])
    }
}

#[tauri::command]
pub async fn launch_modpack_action(
    mut modpack: Modpack,
    settings: UserSettings,
    app: AppHandle
) -> Result<(), String> {
    // Validate modpack before launching
    if let Err(e) = validate_modpack(&modpack) {
        return Err(format!("Invalid modpack configuration: {}", e));
    }
    
    // Sync security flags from DB (modpack) to instance metadata (instance.json)
    // This ensures that subsequent offline launches obey the latest permissions
    if let Ok(Some(mut metadata)) = filesystem::get_instance_metadata(&modpack.id).await {
        let mut changed = false;
        
        if let Some(new_allow_mods) = modpack.allow_custom_mods {
            if metadata.allow_custom_mods != Some(new_allow_mods) {
                metadata.allow_custom_mods = Some(new_allow_mods);
                changed = true;
            }
        } else {
             // Offline/Missing: Backfill from metadata so launcher.rs doesn't default to true
             modpack.allow_custom_mods = metadata.allow_custom_mods;
        }
        
        if let Some(new_allow_rp) = modpack.allow_custom_resourcepacks {
            if metadata.allow_custom_resourcepacks != Some(new_allow_rp) {
                metadata.allow_custom_resourcepacks = Some(new_allow_rp);
                changed = true;
            }
        } else {
             // Offline/Missing: Backfill from metadata
             modpack.allow_custom_resourcepacks = metadata.allow_custom_resourcepacks;
        }
        if changed {
             println!("🔄 Syncing security flags to instance.json: mods={:?}, rp={:?}", 
                 metadata.allow_custom_mods, metadata.allow_custom_resourcepacks);
             if let Err(e) = filesystem::save_instance_metadata(&metadata).await {
                 println!("⚠️ Failed to save updated metadata: {}", e);
             }
        }
    }
    
    // Fallback: If metadata load failed (new install), we default to true (Some(true)) implies "allow" logic in launcher
    if modpack.allow_custom_mods.is_none() { modpack.allow_custom_mods = Some(true); }
    if modpack.allow_custom_resourcepacks.is_none() { modpack.allow_custom_resourcepacks = Some(true); }
    
    match launch_modpack_with_shared_storage_and_token_refresh(modpack, settings, app).await {
        Ok(_) => Ok(()),
        Err(e) => Err(format!("Failed to launch modpack: {}", e)),
    }
} 