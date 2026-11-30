use std::path::PathBuf;
use anyhow::{Result, anyhow};
use tauri::Emitter;
use lyceris::minecraft::{
    config::{ConfigBuilder, Profile},
    emitter::{Emitter as LycerisEmitter, Event},
    install::install,
    launch::launch,
    loader::{fabric::Fabric, forge::Forge, quilt::Quilt, neoforge::NeoForge, Loader},
};
use crate::filesystem;
use lyceris::auth::AuthMethod;
use crate::{Modpack, UserSettings};
use once_cell::sync::Lazy;
use std::collections::HashMap;
use tokio::sync::Mutex as AsyncMutex;

pub static RUNNING_PROCS: Lazy<std::sync::Mutex<HashMap<String, std::sync::Arc<AsyncMutex<tokio::process::Child>>>>> = Lazy::new(|| std::sync::Mutex::new(HashMap::new()));

/// PIDs of running game processes, so Stop can kill them without taking the child's lock
/// (the exit watcher holds that lock for the whole session, which made Stop hang forever)
static RUNNING_PIDS: Lazy<std::sync::Mutex<HashMap<String, u32>>> = Lazy::new(|| std::sync::Mutex::new(HashMap::new()));

/// True while any instance of the game is running
pub fn any_game_running() -> bool {
    RUNNING_PIDS.lock().map(|pids| !pids.is_empty()).unwrap_or(true)
}

/// Modpacks between "Play" and the game process being registered. Installing/verifying the
/// game takes seconds, and a second click in that window used to open two clients.
static LAUNCHING: Lazy<std::sync::Mutex<std::collections::HashSet<String>>> =
    Lazy::new(|| std::sync::Mutex::new(std::collections::HashSet::new()));

/// Holds a modpack in LAUNCHING until the launch attempt finishes
struct LaunchGuard(String);

impl LaunchGuard {
    fn acquire(modpack_id: &str) -> Result<Self> {
        let already_running = RUNNING_PROCS.lock().map(|m| m.contains_key(modpack_id)).unwrap_or(false);
        let mut launching = LAUNCHING.lock().map_err(|_| anyhow!("Launch lock poisoned"))?;
        if already_running || !launching.insert(modpack_id.to_string()) {
            return Err(anyhow!("Modpack {} is already running", modpack_id));
        }
        Ok(Self(modpack_id.to_string()))
    }
}

impl Drop for LaunchGuard {
    fn drop(&mut self) {
        if let Ok(mut launching) = LAUNCHING.lock() {
            launching.remove(&self.0);
        }
    }
}

/// Kill a process and its children (the launcher may start Java through a wrapper)
async fn kill_process_tree(pid: u32) {
    println!("🔄 Killing game process tree, PID: {}", pid);
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .output();
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let _ = std::process::Command::new("kill").args(["-TERM", &pid.to_string()]).output();
        tokio::time::sleep(tokio::time::Duration::from_millis(2000)).await;
        let _ = std::process::Command::new("kill").args(["-KILL", &pid.to_string()]).output();
    }
}

// Add helper
pub async fn stop_instance_process(instance_id: &str) -> crate::Result<()> {
    println!("🔄 Stopping Minecraft instance: {}", instance_id);
    if let Ok(mut set) = STOP_REQUESTED.lock() {
        set.insert(instance_id.to_string());
    }
    
    let pid = RUNNING_PIDS.lock().ok().and_then(|m| m.get(instance_id).copied());
    match pid {
        Some(pid) => kill_process_tree(pid).await,
        None => println!("⚠️ No running process tracked for instance {}", instance_id),
    }

    println!("✅ Stop instance process completed for {}", instance_id);
    Ok(())
}

/// Create a Lyceris emitter for progress tracking
pub fn create_emitter() -> LycerisEmitter {
    let emitter = LycerisEmitter::default();
    
    // Set up progress tracking (you can customize these handlers)
    tokio::spawn({
        let emitter = emitter.clone();
        async move {
            emitter
                .on(
                    Event::SingleDownloadProgress,
                    |(path, current, total): (String, u64, u64)| {
                        println!("Downloading {} - {}/{}", path, current, total);
                    },
                )
                .await;
        }
    });
    
    tokio::spawn({
        let emitter = emitter.clone();
        async move {
            emitter
                .on(
                    Event::MultipleDownloadProgress,
                    |(_, current, total, _): (String, u64, u64, String)| {
                        println!("Progress: {}/{}", current, total);
                    },
                )
                .await;
    }
    });
    
    tokio::spawn({
        let emitter = emitter.clone();
        async move {
            emitter
                .on(Event::Console, |line: String| {
                    println!("Minecraft: {}", line);
                })
                .await;
            }
    });
    
    emitter
}

/// Get the appropriate mod loader based on modpack configuration
fn get_loader_by_name(name: &str, loader_version: &str) -> Result<Box<dyn Loader>> {
    match name.to_lowercase().as_str() {
        "fabric" => Ok(Fabric(loader_version.to_string()).into()),
        "forge" => Ok(Forge(loader_version.to_string()).into()),
        "quilt" => Ok(Quilt(loader_version.to_string()).into()),
        "neoforge" => Ok(NeoForge(loader_version.to_string()).into()),
        _ => Err(anyhow!("Unsupported mod loader: {}", name)),
    }
}

/// Get the appropriate auth method based on user settings with token validation and refresh
/// Returns (AuthMethod, Option<RefreshedAccount>) where RefreshedAccount contains the new token if refreshed
///
/// `allow_offline_fallback` must be false when launching the game: silently falling back to an
/// offline profile gets the player kicked from online-mode servers with no explanation.
/// Install flows can pass true because they only need a profile to build the loader config.
async fn get_auth_method_with_validation(settings: &UserSettings, allow_offline_fallback: bool) -> Result<(AuthMethod, Option<lyceris::auth::microsoft::MinecraftAccount>)> {
    match settings.auth_method.as_str() {
        "microsoft" => {
            if let Some(ref account) = settings.microsoft_account {
                // Check if token is expired or will expire in the next 5 minutes
                let current_time = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|e| anyhow!("System time error: {}", e))?
                    .as_secs();
                
                let buffer_time = 300; // 5 minutes buffer
                let is_token_expired = account.exp <= (current_time + buffer_time);
                
                if is_token_expired {
                    println!("🔄 Microsoft token is expired or expiring soon, attempting refresh...");
                    
                    // Use Lyceris to refresh the token
                    let client = reqwest::Client::new();
                    match lyceris::auth::microsoft::refresh(account.refresh_token.clone(), &client).await {
                        Ok(refreshed_account) => {
                            println!("✅ Microsoft token refreshed successfully");
                            let auth_method = AuthMethod::Microsoft {
                                username: refreshed_account.username.clone(),
                                xuid: refreshed_account.xuid.clone(),
                                uuid: refreshed_account.uuid.clone(),
                                access_token: refreshed_account.access_token.clone(),
                                refresh_token: refreshed_account.refresh_token.clone(),
                            };
                            Ok((auth_method, Some(refreshed_account)))
                        }
                        Err(e) => {
                            println!("❌ Failed to refresh Microsoft token: {}", e);
                            if !allow_offline_fallback {
                                return Err(anyhow!("MICROSOFT_SESSION_EXPIRED: could not refresh Microsoft session: {}", e));
                            }
                            println!("🔄 Falling back to offline mode (install only)");
                            Ok((AuthMethod::Offline {
                                username: settings.username.clone(),
                                uuid: None,
                            }, None))
                        }
                    }
                } else {
                    println!("✅ Microsoft token is still valid");
                    Ok((AuthMethod::Microsoft {
                        username: account.username.clone(),
                        xuid: account.xuid.clone(),
                        uuid: account.uuid.clone(),
                        access_token: account.access_token.clone(),
                        refresh_token: account.refresh_token.clone(),
                    }, None))
                }
            } else {
                if !allow_offline_fallback {
                    return Err(anyhow!("MICROSOFT_SESSION_EXPIRED: Microsoft account data is missing"));
                }
                // Install only: an offline profile is enough to build the loader config
                Ok((AuthMethod::Offline {
                    username: settings.username.clone(),
                    uuid: None,
                }, None))
            }
        }
        _ => Ok((AuthMethod::Offline {
            username: settings.username.clone(),
            uuid: None,
        }, None))
    }
}

/// Install Minecraft and mod loader using parallel downloads (Modrinth-style)
/// This bypasses Lyceris' slow sequential downloads and uses tokio::join! for parallel categories
pub async fn install_minecraft_with_lyceris_progress<F>(
    modpack: &Modpack,
    settings: &UserSettings,
    _instance_dir: PathBuf,
    emit_progress: F,
) -> Result<()> 
where
    F: Fn(String, f32, String) + Send + Sync + 'static + Clone,
{
    use crate::parallel_download::{install_minecraft_parallel, DownloadConfig};
    
    // Get shared meta directories (includes global Java runtime dir)
    let meta_dirs = crate::meta::MetaDirectories::init().await?;
    
    // Use parallel download system for vanilla Minecraft first
    let mut config = DownloadConfig::default();
    if let Some(max_downloads) = settings.max_concurrent_downloads {
        config.max_concurrent_downloads = max_downloads as usize;
    }
    if let Some(max_writes) = settings.max_concurrent_writes {
        config.max_concurrent_writes = max_writes as usize;
    }
    
    println!("🚀 Installing Minecraft {} with parallel downloads (Modrinth-style)...", modpack.minecraft_version);
    
    let version_meta = install_minecraft_parallel(
        &modpack.minecraft_version,
        &meta_dirs.meta_dir,
        &meta_dirs.java_dir,
        emit_progress.clone(),
        config,
    ).await?;
    
    // Save version JSON to versions folder
    let versions_dir = meta_dirs.meta_dir.join("versions").join(&modpack.minecraft_version);
    tokio::fs::create_dir_all(&versions_dir).await?;
    let version_json_path = versions_dir.join(format!("{}.json", modpack.minecraft_version));
    let version_json = serde_json::to_string_pretty(&version_meta)?;
    tokio::fs::write(&version_json_path, version_json).await?;
    
    // Now install mod loader if specified (using Lyceris for loader-specific logic)
    if !modpack.modloader.is_empty() && !modpack.modloader_version.is_empty() {
        println!("🔧 Installing {} {}...", modpack.modloader, modpack.modloader_version);
        emit_progress("progress.installingModLoader".to_string(), 95.0, "installing_loader".to_string());
        
        let (auth_method, _) = get_auth_method_with_validation(settings, true).await?;
        let loader = get_loader_by_name(&modpack.modloader, &modpack.modloader_version)?;
        
        let config_builder = ConfigBuilder::new(
            meta_dirs.meta_dir.clone(),
            modpack.minecraft_version.clone(),
            auth_method,
        )
        .runtime_dir(meta_dirs.java_dir.clone())
        .loader(loader);
        
        let config = config_builder.build();
        
        // Install mod loader (this is usually fast as vanilla is already installed)
        let emitter = create_emitter_with_progress(emit_progress.clone());
        install(&config, Some(&emitter)).await?;
        
        println!("✅ Mod loader installation complete!");
    }
    
    emit_progress("progress.minecraftReady".to_string(), 100.0, "complete".to_string());
    println!("✅ Minecraft {} installation complete!", modpack.minecraft_version);
    
    Ok(())
}

/// Create a Lyceris emitter with progress callback for progress tracking
pub fn create_emitter_with_progress<F>(emit_progress: F) -> LycerisEmitter 
where
    F: Fn(String, f32, String) + Send + Sync + 'static + Clone,
{
    let emitter = LycerisEmitter::default();
    
    // Set up single download progress tracking (NO mostrar porcentaje individual)
    tokio::spawn({
        let emitter = emitter.clone();
        let emit_progress = emit_progress.clone();
        async move {
            emitter
                .on(
                    Event::SingleDownloadProgress,
                    move |(path, current, total): (String, u64, u64)| {
                        let file_name = std::path::Path::new(&path)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(&path);
                        
                        // No actualizar porcentaje para archivos individuales, solo mostrar detalle
                        emit_progress(
                            format!("progress.downloadingMinecraftFile|{}", file_name), 
                            -1.0, // -1 indica que no se debe actualizar el porcentaje
                            "downloading_minecraft_file".to_string()
                        );
                        println!("Downloading {} - {}/{}", file_name, current, total);
                    },
                )
                .await;
        }
    });
    
    // Set up multiple download progress tracking for general progress
    tokio::spawn({
        let emitter = emitter.clone();
        let emit_progress = emit_progress.clone();
        async move {
            emitter
                .on(
                    Event::MultipleDownloadProgress,
                    move |(_, current, total, current_file): (String, u64, u64, String)| {
                        let percentage = if total > 0 { 
                            (current as f64 / total as f64 * 100.0) as f32 
                        } else { 
                            0.0 
                        };
                        
                        // Parsear el tipo de archivo para el mensaje general (se usa en los eventos)
                        let _component_name = match current_file.as_str() {
                            name if name.contains("Java") || name.contains("java") => "Java",
                            name if name.contains("Asset") || name.contains("asset") => "Assets",
                            name if name.contains("Library") || name.contains("library") => "Librerías",
                            name if name.contains("Native") || name.contains("native") => "Nativos",
                            _ => "Archivos"
                        };
                        
                        // Este es el progreso general que debe usarse para el porcentaje principal
                        emit_progress(
                            format!("Progress: {}/{} - {} ({:.2}%)", current, total, current_file, percentage), 
                            percentage.clamp(0.0, 100.0), 
                            "downloading_minecraft_general".to_string()
                        );
                        println!("Progress: {}/{} - {} ({}%)", current, total, current_file, percentage);
                    },
                )
                .await;
        }
    });
    
    // Set up console output tracking
    tokio::spawn({
        let emitter = emitter.clone();
        let emit_progress = emit_progress.clone();
        async move {
            emitter
                .on(Event::Console, move |line: String| {
                    println!("Minecraft: {}", line);
                    // Opcional: parsear líneas del console para mostrar progreso específico
                    if line.contains("Installing") {
                        emit_progress(
                            format!("progress.installingComponent|{}", line), 
                            -1.0, // -1 indica progreso indeterminado
                            "installing_component".to_string()
                        );
                    }
                })
                .await;
        }
    });
    
    emitter
}

/// Launch Minecraft using Lyceris with token refresh support
pub async fn launch_minecraft_with_token_refresh(modpack: Modpack, settings: UserSettings, app: tauri::AppHandle) -> Result<()> {
    // Reserve the modpack before the slow install/verify step so a double click can't start two clients
    let _launch_guard = LaunchGuard::acquire(&modpack.id)?;

    // Use filesystem helper to get the correct instance directory
    let instance_dir = filesystem::get_instance_dir(&modpack.id)?;

    // Ensure instance directory exists
    std::fs::create_dir_all(&instance_dir)?;
    
    let emitter = create_emitter();

    // --- Emit console logs to frontend in real-time ---
    {
        let app_clone = app.clone();
        let modpack_id_clone = modpack.id.clone();
        let emitter_clone = emitter.clone();
        tokio::spawn(async move {
            emitter_clone
                .on(Event::Console, move |line: String| {
                    let _ = app_clone.emit(&format!("minecraft-log-{}", modpack_id_clone), line);
                })
                .await;
        });
    }
    
    // Determine effective RAM based on instance metadata
    // Priority: instance RAM allocation > global settings
    let memory_mb = {
        let instance_metadata = filesystem::get_instance_metadata(&modpack.id).await.ok().flatten();
        
        if let Some(ref metadata) = instance_metadata {
            let ram_allocation = metadata.ram_allocation.as_deref().unwrap_or("global");
            
            match ram_allocation {
                "recommended" => {
                    // Use recommended RAM from manifest
                    metadata.recommended_ram.unwrap_or(settings.allocated_ram).max(512)
                },
                "custom" => {
                    // Use custom RAM set by user
                    metadata.custom_ram.unwrap_or(settings.allocated_ram).max(512)
                },
                _ => {
                    // "global" or unknown - use global settings
                    settings.allocated_ram.max(512)
                }
            }
        } else {
            // No metadata found - use global settings
            settings.allocated_ram.max(512)
        }
    };
    println!("Configuring memory: {}MB ({}GB)", memory_mb, memory_mb / 1024);

    let (auth_method, refreshed_account) = get_auth_method_with_validation(&settings, false).await?;
    
    // If token was refreshed, notify the frontend
    if let Some(refreshed_account) = refreshed_account {
        println!("🔄 Notifying frontend about refreshed Microsoft token");
        
        // Convert Lyceris MinecraftAccount to our MicrosoftAccount structure
        let frontend_account = crate::MicrosoftAccount {
            xuid: refreshed_account.xuid,
            exp: refreshed_account.exp,
            uuid: refreshed_account.uuid,
            username: refreshed_account.username,
            access_token: refreshed_account.access_token,
            refresh_token: refreshed_account.refresh_token,
            client_id: refreshed_account.client_id,
        };
        
        // Emit event to notify frontend
        let _ = app.emit("microsoft-token-refreshed", serde_json::json!({
            "xuid": frontend_account.xuid,
            "exp": frontend_account.exp,
            "uuid": frontend_account.uuid,
            "username": frontend_account.username,
            "accessToken": frontend_account.access_token,
            "refreshToken": frontend_account.refresh_token,
            "clientId": frontend_account.client_id
        }));
    }
    
    // Get shared meta directories (includes global Java runtime dir)
    let meta_dirs = crate::meta::MetaDirectories::init().await?;

    // Build Lyceris config using meta storage as the primary game dir.
    // A profile pointing to the instance directory guarantees that saves,
    // options.txt, screenshots etc. still live inside the instance folder
    // while libraries / assets / versions / runtimes are looked up from the
    // shared meta directory.  This strategy mirrors Modrinth-App behaviour
    // and removes the need for symlinks/junctions on Windows.

    let mut config_builder = ConfigBuilder::new(
        meta_dirs.meta_dir.clone(),                        // global game_dir (meta)
        modpack.minecraft_version.clone(),
        auth_method,
    )
    .profile(Profile::new(     // per-instance user dir (empty profile name to avoid nested directory)
        "".to_string(),
        instance_dir.clone(),
    ))
    .runtime_dir(meta_dirs.java_dir.clone());
    
    // Set memory using Lyceris' memory system (allocated_ram is in MB)
    config_builder = config_builder.memory(lyceris::minecraft::config::Memory::Megabyte(memory_mb as u64));
    
    // Build config with or without mod loader
    if !modpack.modloader.is_empty() && !modpack.modloader_version.is_empty() {
        let loader = get_loader_by_name(&modpack.modloader, &modpack.modloader_version)?;
        let config = config_builder.loader(loader).build();
    
        // Install/verify Minecraft installation first
        // We wrap this in a customized error handling block to allow offline usage
        match install(&config, Some(&emitter)).await {
            Ok(_) => println!("✅ Minecraft verification passed"),
            Err(e) => eprintln!("⚠️ Warning: Minecraft verification failed: {}. Assuming offline and attempting to launch...", e),
        }
    
        // Guard against double-launch
        {
            let guard = RUNNING_PROCS.lock().unwrap_or_else(|e| {
                eprintln!("⚠️ RUNNING_PROCS mutex poisoned (double-launch check), recovering: {}", e);
                e.into_inner()
            });
            if guard.contains_key(&modpack.id) {
                return Err(anyhow!("Modpack {} is already running", modpack.id));
            }
        }

        // Launch Minecraft
        let child = launch(&config, Some(&emitter)).await?;

        let child_arc = std::sync::Arc::new(AsyncMutex::new(child));
        RUNNING_PROCS.lock().unwrap_or_else(|e| {
            eprintln!("⚠️ RUNNING_PROCS mutex poisoned (insert), recovering: {}", e);
            e.into_inner()
        }).insert(modpack.id.clone(), child_arc.clone());
        let _ = app.emit(&format!("minecraft-started-{}", modpack.id), "started");

        // Wait for exit
        watch_game_exit(app.clone(), modpack.id.clone(), instance_dir.clone(), child_arc);
    } else {
        let config = config_builder.build();

        // Install/verify Minecraft installation first
        // We wrap this in a customized error handling block to allow offline usage
        match install(&config, Some(&emitter)).await {
            Ok(_) => println!("✅ Minecraft verification passed"),
            Err(e) => eprintln!("⚠️ Warning: Minecraft verification failed: {}. Assuming offline and attempting to launch...", e),
        }

        // Guard against double-launch
        {
            let guard = RUNNING_PROCS.lock().unwrap_or_else(|e| {
                eprintln!("⚠️ RUNNING_PROCS mutex poisoned (double-launch check), recovering: {}", e);
                e.into_inner()
            });
            if guard.contains_key(&modpack.id) {
                return Err(anyhow!("Modpack {} is already running", modpack.id));
            }
        }

        // Launch Minecraft
        let child = launch(&config, Some(&emitter)).await?;

        let child_arc = std::sync::Arc::new(AsyncMutex::new(child));
        RUNNING_PROCS.lock().unwrap_or_else(|e| {
            eprintln!("⚠️ RUNNING_PROCS mutex poisoned (insert), recovering: {}", e);
            e.into_inner()
        }).insert(modpack.id.clone(), child_arc.clone());
        let _ = app.emit(&format!("minecraft-started-{}", modpack.id), "started");

        // Wait for exit
        watch_game_exit(app.clone(), modpack.id.clone(), instance_dir.clone(), child_arc);
    }

    Ok(())
}

/// Instances the player asked to stop, so their non-zero exit isn't reported as a crash
static STOP_REQUESTED: Lazy<std::sync::Mutex<std::collections::HashSet<String>>> =
    Lazy::new(|| std::sync::Mutex::new(std::collections::HashSet::new()));

/// Wait for the game to exit and tell the UI whether it crashed, so the player sees
/// an explanation instead of the launcher silently going back to "Play"
fn watch_game_exit(
    app: tauri::AppHandle,
    modpack_id: String,
    instance_dir: PathBuf,
    child_arc: std::sync::Arc<AsyncMutex<tokio::process::Child>>,
) {
    let launched_at = std::time::SystemTime::now();
    // Drop a stale stop request (e.g. Stop pressed when nothing was running)
    if let Ok(mut set) = STOP_REQUESTED.lock() {
        set.remove(&modpack_id);
    }
    if let Ok(child) = child_arc.try_lock() {
        if let (Some(pid), Ok(mut pids)) = (child.id(), RUNNING_PIDS.lock()) {
            pids.insert(modpack_id.clone(), pid);
        }
    }
    tokio::spawn(async move {
        let status = {
            let mut guard = child_arc.lock().await;
            guard.wait().await
        };
        RUNNING_PROCS.lock().unwrap_or_else(|e| {
            eprintln!("⚠️ RUNNING_PROCS mutex poisoned (remove), recovering: {}", e);
            e.into_inner()
        }).remove(&modpack_id);
        if let Ok(mut pids) = RUNNING_PIDS.lock() {
            pids.remove(&modpack_id);
        }

        let stopped_by_user = STOP_REQUESTED.lock()
            .map(|mut set| set.remove(&modpack_id))
            .unwrap_or(false);
        let exit_code = status.as_ref().ok().and_then(|s| s.code());
        let exited_cleanly = matches!(&status, Ok(s) if s.success());
        let played_secs = launched_at.elapsed().map(|d| d.as_secs()).unwrap_or(u64::MAX);
        let short_session = played_secs < SHORT_SESSION_SECS;

        let crash_report = if stopped_by_user { None } else { newest_crash_report(&instance_dir, launched_at) };
        let diagnosis = if stopped_by_user || (exited_cleanly && !short_session) {
            None
        } else {
            diagnose_crash(&instance_dir, crash_report.as_deref())
        };
        // Non-zero exit = crash. A "clean" exit in the first 60 s (the loading screen) only
        // counts when the log shows why, so closing the game quickly isn't called a crash.
        let crashed = !stopped_by_user
            && (!exited_cleanly || (short_session && (crash_report.is_some() || diagnosis.is_some())));

        if crashed {
            println!("💥 Minecraft exited unexpectedly (code {:?}, after {}s), crash report: {:?}, cause: {:?}",
                exit_code, played_secs, crash_report, diagnosis);
        }

        let _ = app.emit(&format!("minecraft-exited-{}", modpack_id), serde_json::json!({
            "crashed": crashed,
            "exitCode": exit_code,
            "crashReport": crash_report,
            "shortSession": short_session,
            "cause": diagnosis.as_ref().map(|d| d.cause),
            "causeLine": diagnosis.as_ref().map(|d| d.line.clone()),
        }));
        crate::tray::on_game_exited(&app, &modpack_id);
    });
}

/// A game that closes before this is treated as failing to start
const SHORT_SESSION_SECS: u64 = 60;

#[derive(Debug, PartialEq)]
pub struct CrashDiagnosis {
    /// Stable id the frontend maps to a translated explanation
    pub cause: &'static str,
    /// The log line that matched, shown to the player and support
    pub line: String,
}

/// Known causes, most specific first. Matched case-insensitively against each log line
/// (".*" means "anything in between").
const CRASH_PATTERNS: &[(&str, &[&str])] = &[
    ("out_of_memory", &["java.lang.outofmemoryerror", "could not reserve enough space", "there is insufficient memory"]),
    ("wrong_java", &["unsupportedclassversionerror", "has been compiled by a more recent version of the java runtime"]),
    ("duplicate_mods", &["duplicatemodsfoundexception", "found duplicate mods", "duplicate mods found"]),
    ("missing_dependency", &["missing or unsupported mandatory dependencies", "mod file .* is missing", "requires .* or above", "missing mandatory dependency"]),
    ("mod_conflict", &["mixin apply failed", "mixinapplyerror", "mixin transformation of", "injection point .* failed"]),
    ("graphics_driver", &["pixel format not accelerated", "glfw error 65543", "glfw error 65542", "failed to create the opengl", "set pixel format", "exception_access_violation"]),
    ("corrupt_file", &["zipexception", "invalid or corrupt jarfile", "error in opening zip file"]),
];

fn match_crash_line(line: &str) -> Option<&'static str> {
    let lower = line.to_lowercase();
    CRASH_PATTERNS.iter().find_map(|(cause, needles)| {
        needles.iter().any(|needle| {
            let mut rest = lower.as_str();
            needle.split(".*").all(|part| match rest.find(part) {
                Some(i) => { rest = &rest[i + part.len()..]; true }
                None => false,
            })
        }).then_some(*cause)
    })
}

/// Look for a known cause in the crash report, then in the end of logs/latest.log
pub fn diagnose_crash(instance_dir: &std::path::Path, crash_report: Option<&str>) -> Option<CrashDiagnosis> {
    let mut texts = Vec::new();
    if let Some(report) = crash_report {
        if let Ok(text) = std::fs::read_to_string(report) {
            texts.push(text);
        }
    }
    if let Ok(bytes) = std::fs::read(instance_dir.join("logs").join("latest.log")) {
        // Only the end matters, and latest.log can be large
        let start = bytes.len().saturating_sub(256 * 1024);
        texts.push(String::from_utf8_lossy(&bytes[start..]).into_owned());
    }
    diagnose_text(&texts)
}

fn diagnose_text(texts: &[String]) -> Option<CrashDiagnosis> {
    for text in texts {
        // Most specific cause wins, wherever it appears in this text
        let mut best: Option<(usize, CrashDiagnosis)> = None;
        for line in text.lines() {
            if let Some(cause) = match_crash_line(line) {
                let rank = CRASH_PATTERNS.iter().position(|(c, _)| *c == cause).unwrap_or(usize::MAX);
                if best.as_ref().map(|(r, _)| rank < *r).unwrap_or(true) {
                    let trimmed: String = line.trim().chars().take(300).collect();
                    best = Some((rank, CrashDiagnosis { cause, line: trimmed }));
                }
            }
        }
        if let Some((_, diagnosis)) = best {
            return Some(diagnosis);
        }
    }
    None
}

#[cfg(test)]
mod crash_tests {
    use super::*;

    fn diag(text: &str) -> Option<&'static str> {
        diagnose_text(&[text.to_string()]).map(|d| d.cause)
    }

    #[test]
    fn recognises_common_forge_crashes() {
        assert_eq!(diag("Exception in thread main java.lang.OutOfMemoryError: Java heap space"), Some("out_of_memory"));
        assert_eq!(diag("[main/ERROR]: Missing or unsupported mandatory dependencies:\n\tMod ID: geckolib"), Some("missing_dependency"));
        assert_eq!(diag("Mod jei requires forge 47.2.0 or above"), Some("missing_dependency"));
        assert_eq!(diag("net.minecraftforge.fml.ModLoadingException: DuplicateModsFoundException"), Some("duplicate_mods"));
        assert_eq!(diag("MixinTransformerError: Mixin apply failed foo.mixins.json"), Some("mod_conflict"));
        assert_eq!(diag("GLFW error 65542: WGL: The driver does not appear to support OpenGL"), Some("graphics_driver"));
        assert_eq!(diag("java.lang.UnsupportedClassVersionError: Foo has been compiled by a more recent version"), Some("wrong_java"));
        assert_eq!(diag("[Render thread/INFO]: Stopping!"), None);
    }

    #[test]
    fn the_most_specific_cause_wins() {
        let text = "Mixin apply failed x.mixins.json\njava.lang.OutOfMemoryError: Java heap space";
        assert_eq!(diag(text), Some("out_of_memory"));
    }

    #[test]
    fn reads_latest_log_from_the_instance() {
        let dir = std::env::temp_dir().join(format!("lk-crash-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("logs")).unwrap();
        std::fs::write(dir.join("logs/latest.log"), "[main/INFO]: hi\n[main/FATAL]: java.lang.OutOfMemoryError: Java heap space\n").unwrap();
        let d = diagnose_crash(&dir, None).unwrap();
        assert_eq!(d.cause, "out_of_memory");
        assert!(d.line.contains("OutOfMemoryError"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Newest crash-reports/*.txt written since the game was launched
fn newest_crash_report(instance_dir: &std::path::Path, since: std::time::SystemTime) -> Option<String> {
    std::fs::read_dir(instance_dir.join("crash-reports")).ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("txt") {
                return None;
            }
            let modified = entry.metadata().ok()?.modified().ok()?;
            (modified >= since).then_some((modified, path))
        })
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, path)| path.to_string_lossy().into_owned())
}

/// Check if a modpack instance needs updating
pub async fn check_instance_needs_update(
    modpack: &Modpack,
    instance_metadata: &crate::InstanceMetadata,
) -> bool {
    // Check if modpack version has changed
    if modpack.version != instance_metadata.version {
        return true;
    }
    
    // Check if Minecraft version has changed
    if modpack.minecraft_version != instance_metadata.minecraft_version {
        return true;
    }
    
    // Check if mod loader has changed
    if modpack.modloader != instance_metadata.modloader {
        return true;
    }
    
    // Check if mod loader version has changed
    if modpack.modloader_version != instance_metadata.modloader_version {
        return true;
    }
    
    false
}

/// Get supported mod loaders
pub fn get_supported_loaders() -> Vec<&'static str> {
    vec!["forge", "fabric", "quilt", "neoforge"]
}

/// Validate if a mod loader is supported
pub fn is_loader_supported(loader: &str) -> bool {
    get_supported_loaders().contains(&loader.to_lowercase().as_str())
}

/// Get the minimum supported Minecraft version for Forge
pub fn get_min_forge_version() -> &'static str {
    "1.12.2"
}

/// Check if a Minecraft version is supported for the given mod loader
pub fn is_version_supported(minecraft_version: &str, mod_loader: &str) -> bool {
    match mod_loader.to_lowercase().as_str() {
        "forge" => {
            // Forge is supported from 1.12.2 onwards
            version_compare(minecraft_version, get_min_forge_version()) >= 0
        }
        "fabric" | "quilt" | "neoforge" => {
            // These loaders have broader version support
            true
        }
        _ => false,
    }
}

/// Simple version comparison (basic implementation)
fn version_compare(version1: &str, version2: &str) -> i32 {
    let v1_parts: Vec<u32> = version1
        .split('.')
        .filter_map(|s| s.parse().ok())
        .collect();
    let v2_parts: Vec<u32> = version2
        .split('.')
        .filter_map(|s| s.parse().ok())
        .collect();
    
    let max_len = v1_parts.len().max(v2_parts.len());
    
    for i in 0..max_len {
        let v1_part = v1_parts.get(i).unwrap_or(&0);
        let v2_part = v2_parts.get(i).unwrap_or(&0);
        
        if v1_part > v2_part {
            return 1;
        } else if v1_part < v2_part {
            return -1;
        }
    }
    
    0
} 