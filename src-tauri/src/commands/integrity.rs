//! Integrity verification of installed instances.

use crate::*;

/// Issue returned when a modpack that must be verified has no integrity data
pub(crate) const MISSING_INTEGRITY_ISSUE: &str = "Missing integrity data: repair the modpack";

/// Category to verify with: the server's (authoritative) when known, else the local one.
/// `instance.json` can be edited, so turning "official" into "community" there must not
/// switch the check off while the launcher knows better.
pub(crate) fn effective_category(server: Option<&str>, local: Option<&str>) -> Option<String> {
    match server {
        Some(c @ ("official" | "partner" | "community")) => Some(c.to_string()),
        _ => local.map(str::to_string),
    }
}

/// Verify instance integrity before launching (anti-cheat for official/partner modpacks).
/// Not a real anti-cheat: the signing key ships with the launcher. It catches accidental
/// changes and makes casual tampering harder.
/// Returns: { "isValid": bool, "issues": string[], "outdated"?: bool }
/// - expected_zip_sha256: optional SHA256 from server (Supabase modpack_versions.file_sha256)
/// - override_*: the server's values (category and permissions), preferred over instance.json
#[tauri::command]
pub(crate) async fn verify_instance_integrity(
    modpack_id: String,
    expected_zip_sha256: Option<String>,
    override_allow_custom_mods: Option<bool>,
    override_allow_custom_resourcepacks: Option<bool>,
    override_category: Option<String>,
) -> Result<serde_json::Value, String> {
    use modpack::integrity::format_issues;
    
    println!("🔐 Verifying integrity for instance: {}", modpack_id);
    
    // Load metadata
    let mut metadata = filesystem::get_instance_metadata(&modpack_id).await
        .map_err(|e| format!("Failed to load instance metadata: {}", e))?
        .ok_or_else(|| format!("Instance {} not found", modpack_id))?;
        
    // Determine if protection is enabled by checking override flags first, then metadata
    // If any protection flag is explicitly set to false, we should verify integrity
    let has_protection = override_allow_custom_mods == Some(false)
        || override_allow_custom_resourcepacks == Some(false)
        || metadata.allow_custom_mods == Some(false)
        || metadata.allow_custom_resourcepacks == Some(false)
        || !modpack::integrity::sanitize_protected_paths(&metadata.custom_protected_paths).is_empty();
    
    // If it's a community/imported modpack AND has no protection enabled, skip verification
    // But if protection is enabled, verify regardless of category
    let category = effective_category(override_category.as_deref(), metadata.category.as_deref());
    let is_managed_category = matches!(category.as_deref(), Some("official" | "partner"));
    if category != metadata.category {
        println!("🔄 Syncing category from the server to instance.json: {:?}", category);
        metadata.category = category;
        if let Err(e) = filesystem::save_instance_metadata(&metadata).await {
            println!("⚠️ Failed to save the category during verification: {}", e);
        }
    }
        
    if !is_managed_category && !has_protection {
        println!("🔓 Skipping integrity check for unprotected community modpack");
        return Ok(serde_json::json!({
            "isValid": true,
            "issues": [],
            "reason": "Community modpack with no protection - no verification required"
        }));
    }
    
    println!("🔒 Protection is enabled or managed modpack - proceeding with integrity verification");
    
    let instance_dir = filesystem::get_instance_dir(&modpack_id)
        .map_err(|e| format!("Failed to get instance directory: {}", e))?;
    
    let mut all_issues: Vec<String> = Vec::new();
    
    // Check if we have integrity data
    match &metadata.integrity {
        Some(integrity_data) => {
            // First, verify ZIP SHA256 against server if available
            if let Some(ref server_sha256) = expected_zip_sha256 {
                if let Some(ref local_sha256) = integrity_data.zip_sha256 {
                    if !local_sha256.eq_ignore_ascii_case(server_sha256) {
                        // Outdated install, not tampering: report it on its own so the UI asks
                        // the player to update instead of showing the anti-cheat/repair message
                        return Ok(serde_json::json!({
                            "isValid": false,
                            "outdated": true,
                            "issues": [format!(
                                "Modpack version does not match the server (installed: {}..., server: {}...)",
                                &local_sha256[..12.min(local_sha256.len())],
                                &server_sha256[..12.min(server_sha256.len())]
                            )],
                            "migrated": false
                        }));
                    }
                }
                // If no local SHA256, user installed before this feature - skip this check
            }
            
            // Determine effective allow flags: Override (Authoritative) > Metadata (Local)
            let mut changed = false;

            let effective_allow_mods = if let Some(ov) = override_allow_custom_mods {
                // If metadata is None (old instance), we treat it as default=true.
                // If it differs, we update it.
                if Some(ov) != metadata.allow_custom_mods {
                    metadata.allow_custom_mods = Some(ov);
                    changed = true;
                }
                ov
            } else {
                metadata.allow_custom_mods.unwrap_or(true)
            };

            let effective_allow_resourcepacks = if let Some(ov) = override_allow_custom_resourcepacks {
                if Some(ov) != metadata.allow_custom_resourcepacks {
                    metadata.allow_custom_resourcepacks = Some(ov);
                    changed = true;
                }
                ov
            } else {
                metadata.allow_custom_resourcepacks.unwrap_or(true)
            };

            if changed {
                 println!("🔄 Syncing security flags to instance.json: mods={:?}, rp={:?}", 
                     metadata.allow_custom_mods, metadata.allow_custom_resourcepacks);
                 if let Err(e) = filesystem::save_instance_metadata(&metadata).await {
                     println!("⚠️ Failed to save updated metadata during verification: {}", e);
                 }
            }

            // Nothing left to check when every category is open. Allowing custom mods
            // alone no longer skips resourcepacks or protected paths (verify_integrity
            // ignores only what is allowed).
            let has_protected_paths = !modpack::integrity::sanitize_protected_paths(&metadata.custom_protected_paths).is_empty();
            if effective_allow_mods && effective_allow_resourcepacks && !has_protected_paths {
                println!("🔓 Skipping strict integrity check because custom files are allowed");
                return Ok(serde_json::json!({
                    "isValid": true,
                    "issues": [],
                    "reason": "Custom mods allowed - skipping strict verification",
                    "migrated": false
                }));
            }
            // Hashing every mod must not run on (and block) an async runtime thread
            let result = modpack::integrity::verify_integrity_off_thread(
                instance_dir.clone(),
                integrity_data.clone(),
                effective_allow_mods,
                effective_allow_resourcepacks,
                metadata.custom_protected_paths.clone(),
            )
            .await;
            
            if !result.is_valid {
                all_issues.extend(format_issues(&result.issues));
            }
            
            if all_issues.is_empty() {
                Ok(serde_json::json!({
                    "isValid": true,
                    "issues": [],
                    "migrated": false
                }))
            } else {
                Ok(serde_json::json!({
                    "isValid": false,
                    "issues": all_issues,
                    "migrated": false
                }))
            }
        }
        None => {
            // A modpack that must be verified but has no integrity data: it was deleted
            // from instance.json, or the install could not compute it. Recomputing it here
            // (as before) accepted whatever was in mods/ at that moment, extra mods
            // included, so a repair reinstalls the modpack's own files instead.
            println!("⛔ {} has no integrity data: asking for a repair", modpack_id);
            Ok(serde_json::json!({
                "isValid": false,
                "issues": [MISSING_INTEGRITY_ISSUE],
            }))
        }
    }
}
