use std::path::PathBuf;
use anyhow::{Result, anyhow};
use tauri::Emitter;
use lyceris::minecraft::{
    config::{ConfigBuilder, Profile},
    emitter::{Emitter as LycerisEmitter, Event},
    install::install,
    launch::launch,
    config::Config,
    loader::{fabric::Fabric, forge::Forge, quilt::Quilt, neoforge::NeoForge, Loader},
};
use crate::jvm_flags::{self, JvmProfile, ProbeVerdict};
use crate::java_runtime;
use std::path::Path;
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

/// True between "Play" and the game process being registered (install/verify step)
pub fn any_launch_in_progress() -> bool {
    LAUNCHING.lock().map(|l| !l.is_empty()).unwrap_or(true)
}

/// Same, for one modpack
pub fn is_launch_in_progress(modpack_id: &str) -> bool {
    LAUNCHING.lock().map(|l| l.contains(modpack_id)).unwrap_or(true)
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
        let guard = Self(modpack_id.to_string());
        drop(launching);
        // Same handshake as the install lock: the folder change sees this launch, or this
        // launch sees the change
        if crate::paths::is_moving() {
            return Err(anyhow!("DATA_LOCATION_MOVING: the launcher folder is being changed"));
        }
        Ok(guard)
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
    
    // Game console lines are handled by the launch (frontend + capped copy in launcher.log).
    // Each listener costs one thread per line in the emitter crate, so there is only one.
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
/// `for_install` is true when only a profile to build the loader config is needed: it never
/// refreshes (a rotated token would be thrown away) and an offline profile is enough.
/// Launching never falls back to offline: that gets the player kicked from online-mode servers
/// with no explanation.
async fn get_auth_method_with_validation(settings: &UserSettings, for_install: bool) -> Result<(AuthMethod, Option<lyceris::auth::microsoft::MinecraftAccount>)> {
    auth_method_with(settings, for_install, |token| async move {
        crate::auth_refresh::refresh_session(&token).await
    })
    .await
}

async fn auth_method_with<F, Fut>(settings: &UserSettings, for_install: bool, refresh: F) -> Result<(AuthMethod, Option<lyceris::auth::microsoft::MinecraftAccount>)>
where
    F: FnOnce(String) -> Fut,
    Fut: std::future::Future<Output = Result<lyceris::auth::microsoft::MinecraftAccount, String>>,
{
    let offline = || AuthMethod::Offline {
        username: settings.username.clone(),
        uuid: None,
    };
    if settings.auth_method != "microsoft" {
        return Ok((offline(), None));
    }
    let Some(account) = settings.microsoft_account.as_ref() else {
        if for_install {
            return Ok((offline(), None));
        }
        return Err(anyhow!("{}: Microsoft account data is missing", crate::auth_refresh::SESSION_EXPIRED));
    };

    let current_time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| anyhow!("System time error: {}", e))?
        .as_secs();
    let complete = !account.access_token.is_empty() && !account.uuid.is_empty() && !account.username.is_empty();
    // 5 minutes of margin
    if complete && account.exp > current_time + 300 {
        return Ok((AuthMethod::Microsoft {
            username: account.username.clone(),
            xuid: account.xuid.clone(),
            uuid: account.uuid.clone(),
            access_token: account.access_token.clone(),
            refresh_token: account.refresh_token.clone(),
        }, None));
    }
    if for_install {
        return Ok((offline(), None));
    }
    if account.refresh_token.is_empty() {
        return Err(anyhow!("{}: the stored Microsoft credentials are missing", crate::auth_refresh::SESSION_EXPIRED));
    }

    let refreshed = refresh(account.refresh_token.clone()).await.map_err(|e| anyhow!(e))?;
    // Its `exp` is not compared again: a PC with its clock ahead would never be able to play
    Ok((AuthMethod::Microsoft {
        username: refreshed.username.clone(),
        xuid: refreshed.xuid.clone(),
        uuid: refreshed.uuid.clone(),
        access_token: refreshed.access_token.clone(),
        refresh_token: refreshed.refresh_token.clone(),
    }, Some(refreshed)))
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
    #[cfg(test)]
    anyhow::ensure!(crate::test_harness::active()?.is_none(), "Harness refused a real Minecraft install");
    use crate::parallel_download::{install_minecraft_parallel, DownloadConfig};
    
    // Get shared meta directories (includes global Java runtime dir)
    let meta_dirs = crate::meta::MetaDirectories::init().await?;
    
    // Use parallel download system for vanilla Minecraft first
    let mut config = DownloadConfig::default();
    if let Some(max_downloads) = settings.max_concurrent_downloads {
        config.max_concurrent_downloads = max_downloads as usize;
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

/// Game console lines copied to launcher.log per launch
const MAX_GAME_LINES_IN_LAUNCHER_LOG: usize = 3000;

/// Launch Minecraft using Lyceris with token refresh support
pub async fn launch_minecraft_with_token_refresh(modpack: Modpack, settings: UserSettings, app: tauri::AppHandle) -> Result<()> {
    // Reserve the modpack before the slow install/verify step so a double click can't start two clients
    let _launch_guard = LaunchGuard::acquire(&modpack.id)?;
    let mut install_guard = crate::launcher::InstallGuard::acquire(&modpack.id)?;

    // Use filesystem helper to get the correct instance directory
    let instance_dir = filesystem::get_instance_dir(&modpack.id)?;

    // A cancelled or failed update left mods of two versions: repair first
    if crate::launcher::update_incomplete(&instance_dir) {
        return Err(anyhow!("UPDATE_INCOMPLETE: the last update of this modpack did not finish"));
    }

    // Ensure instance directory exists
    std::fs::create_dir_all(&instance_dir)?;
    
    let emitter = create_emitter();

    // --- Emit console logs to frontend, grouped (see log_batch.rs) ---
    {
        let (log_tx, log_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let app_clone = app.clone();
        let event = format!("minecraft-log-batch-{}", modpack.id);
        tokio::spawn(crate::log_batch::run_batcher(
            log_rx,
            crate::log_batch::MAX_LINES,
            crate::log_batch::MAX_WAIT,
            move |lines: Vec<String>| {
                let _ = app_clone.emit(&event, lines);
            },
        ));
        let emitter_clone = emitter.clone();
        let printed = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        tokio::spawn(async move {
            emitter_clone
                .on(Event::Console, move |line: String| {
                    // launcher.log keeps the game's start (where load errors are); the rest
                    // is in the instance's logs/latest.log and made launcher.log grow
                    // without limit during long sessions
                    match printed.fetch_add(1, std::sync::atomic::Ordering::Relaxed) {
                        n if n < MAX_GAME_LINES_IN_LAUNCHER_LOG => println!("Minecraft: {}", line),
                        n if n == MAX_GAME_LINES_IN_LAUNCHER_LOG => println!(
                            "Minecraft: [more game output is not copied here: see logs/latest.log in the instance folder]"
                        ),
                        _ => {}
                    }
                    let _ = log_tx.send(line);
                })
                .await;
        });
    }
    
    // Determine effective RAM based on instance metadata
    // Priority: instance RAM allocation > global settings
    let memory_mb = {
        let instance_metadata = filesystem::get_instance_metadata(&modpack.id).await.ok().flatten();
        effective_ram_mb(instance_metadata.as_ref(), settings.allocated_ram)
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
        let mut config = config_builder.loader(loader).build();
    
        // Install/verify Minecraft installation first
        // We wrap this in a customized error handling block to allow offline usage
        let shared_minecraft = crate::launcher::shared_minecraft_guard().await?;
        match install(&config, Some(&emitter)).await {
            Ok(_) => println!("✅ Minecraft verification passed"),
            Err(e) => eprintln!("⚠️ Warning: Minecraft verification failed: {}. Assuming offline and attempting to launch...", e),
        }

        // Java profile (extra JVM arguments) if it is set and the real Java accepts it
        drop(shared_minecraft);
        apply_launch_tweaks(&mut config, &app, &settings, &modpack.id, &modpack.modloader, memory_mb, &meta_dirs.temurin_dir()).await;
    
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

        // Stop pressed while verifying files or Java: don't start the game at all (it
        // would open with no way to stop it from the launcher)
        if take_stop_request(&modpack.id) {
            return Err(anyhow!("LAUNCH_CANCELLED: stopped before the game started"));
        }

        // Launch Minecraft
        let mut session = crate::utils::game_session::GameSession::begin(
            &crate::paths::launcher_root()?, &install_guard.key, instance_dir.clone(),
        )?;
        let child = match launch(&config, Some(&emitter)).await {
            Ok(child) => child,
            Err(error) => {
                session.finish();
                return Err(error.into());
            }
        };
        if let Err(error) = session.started(child.id()) {
            eprintln!("Could not record Minecraft process identity: {error:#}");
        }
        install_guard.handoff_to_game();

        let child_arc = std::sync::Arc::new(AsyncMutex::new(child));
        RUNNING_PROCS.lock().unwrap_or_else(|e| {
            eprintln!("⚠️ RUNNING_PROCS mutex poisoned (insert), recovering: {}", e);
            e.into_inner()
        }).insert(modpack.id.clone(), child_arc.clone());
        let _ = app.emit(&format!("minecraft-started-{}", modpack.id), "started");

        // Wait for exit
        watch_game_exit(app.clone(), modpack.id.clone(), instance_dir.clone(), child_arc, install_guard, session);
    } else {
        let mut config = config_builder.build();

        // Install/verify Minecraft installation first
        // We wrap this in a customized error handling block to allow offline usage
        let shared_minecraft = crate::launcher::shared_minecraft_guard().await?;
        match install(&config, Some(&emitter)).await {
            Ok(_) => println!("✅ Minecraft verification passed"),
            Err(e) => eprintln!("⚠️ Warning: Minecraft verification failed: {}. Assuming offline and attempting to launch...", e),
        }

        // Java profile (extra JVM arguments) if it is set and the real Java accepts it
        drop(shared_minecraft);
        apply_launch_tweaks(&mut config, &app, &settings, &modpack.id, &modpack.modloader, memory_mb, &meta_dirs.temurin_dir()).await;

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

        // Stop pressed while verifying files or Java: don't start the game at all (it
        // would open with no way to stop it from the launcher)
        if take_stop_request(&modpack.id) {
            return Err(anyhow!("LAUNCH_CANCELLED: stopped before the game started"));
        }

        // Launch Minecraft
        let mut session = crate::utils::game_session::GameSession::begin(
            &crate::paths::launcher_root()?, &install_guard.key, instance_dir.clone(),
        )?;
        let child = match launch(&config, Some(&emitter)).await {
            Ok(child) => child,
            Err(error) => {
                session.finish();
                return Err(error.into());
            }
        };
        if let Err(error) = session.started(child.id()) {
            eprintln!("Could not record Minecraft process identity: {error:#}");
        }
        install_guard.handoff_to_game();

        let child_arc = std::sync::Arc::new(AsyncMutex::new(child));
        RUNNING_PROCS.lock().unwrap_or_else(|e| {
            eprintln!("⚠️ RUNNING_PROCS mutex poisoned (insert), recovering: {}", e);
            e.into_inner()
        }).insert(modpack.id.clone(), child_arc.clone());
        let _ = app.emit(&format!("minecraft-started-{}", modpack.id), "started");

        // Wait for exit
        watch_game_exit(app.clone(), modpack.id.clone(), instance_dir.clone(), child_arc, install_guard, session);
    }

    Ok(())
}

/// Java the game will run with, read from the merged version JSON that `launch()` uses
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaRequirement {
    /// Mojang runtime name (`jre-legacy`, `java-runtime-gamma`...): the runtime folder name
    pub component: String,
    pub major: u32,
}

/// Same field and defaults that Lyceris reads (`java_version.unwrap_or_default()`)
#[derive(serde::Deserialize)]
struct VersionJavaOnly {
    #[serde(rename = "javaVersion")]
    java_version: Option<lyceris::json::version::meta::vanilla::JavaVersion>,
}

/// Pure: unknown (`None`) when the JSON has no usable `javaVersion`
fn parse_java_requirement(version_json: &str) -> Option<JavaRequirement> {
    let parsed: VersionJavaOnly = serde_json::from_str(version_json).ok()?;
    let java = parsed.java_version.unwrap_or_default();
    let major = u32::try_from(java.major_version).ok().filter(|m| *m > 0)?;
    if java.component.is_empty() {
        return None;
    }
    Some(JavaRequirement { component: java.component, major })
}

async fn required_java<T: Loader>(config: &Config<T>) -> Option<JavaRequirement> {
    let text = tokio::fs::read_to_string(config.get_version_json_path()).await.ok()?;
    parse_java_requirement(&text)
}

/// RAM (MB) the game starts with: the instance's choice, else the global setting.
/// A missing `ram_allocation` (old instances) means "recommended" when the modpack
/// has a recommended RAM, the same rule the frontend uses (ProfileOptionsModal).
pub fn effective_ram_mb(metadata: Option<&crate::InstanceMetadata>, global_mb: u32) -> u32 {
    let Some(metadata) = metadata else {
        return global_mb.max(512);
    };
    let mode = metadata.ram_allocation.as_deref().unwrap_or(if metadata.recommended_ram.is_some() {
        "recommended"
    } else {
        "global"
    });
    match mode {
        "recommended" => metadata.recommended_ram.unwrap_or(global_mb),
        "custom" => metadata.custom_ram.unwrap_or(global_mb),
        // "global" or unknown
        _ => global_mb,
    }
    .max(512)
}

/// What `apply_launch_tweaks` will do. Pure, so it can be tested without disk or Java.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPlan {
    pub profile: JvmProfile,
    pub jvm_args: Vec<String>,
    /// Temurin folder to use as `runtime_dir` (None = Mojang's Java, as today)
    pub runtime_dir: Option<PathBuf>,
    /// (component, Temurin major) to download in the background for the next launch
    pub queue_temurin: Option<(String, u32)>,
}

impl LaunchPlan {
    fn unchanged() -> Self {
        Self { profile: JvmProfile::Off, jvm_args: Vec::new(), runtime_dir: None, queue_temurin: None }
    }
}

/// Everything `plan_launch_tweaks` decides from
pub struct TweakInputs<'a> {
    pub java: Option<&'a JavaRequirement>,
    /// "mojang" (default) or "temurin"
    pub distribution: &'a str,
    /// Temurin for `java.component` is installed and complete
    pub temurin_ready: bool,
    pub loader: &'a str,
    pub platform: java_runtime::Platform,
    pub profile: JvmProfile,
    pub heap_mb: u32,
    pub system_mb: u32,
    pub temurin_root: &'a Path,
}

/// Unknown Java => Mojang's runtime and no profile (today's behaviour).
/// Temurin and the profile are decided independently of each other.
pub fn plan_launch_tweaks(inputs: &TweakInputs) -> LaunchPlan {
    let mut plan = LaunchPlan::unchanged();
    let Some(java) = inputs.java else {
        return plan;
    };
    if inputs.distribution == "temurin" {
        if let Some(temurin_major) = java_runtime::temurin_major_for(java.major, inputs.loader, inputs.platform) {
            if inputs.temurin_ready {
                plan.runtime_dir = Some(inputs.temurin_root.to_path_buf());
            } else {
                // Never wait: Mojang's Java this time, Temurin downloads for the next launch
                plan.queue_temurin = Some((java.component.clone(), temurin_major));
            }
        }
    }
    if inputs.profile != JvmProfile::Off {
        plan.profile = inputs.profile;
        plan.jvm_args = jvm_flags::profile_args(inputs.profile, java.major, inputs.heap_mb, inputs.system_mb);
    }
    plan
}

/// Runs after `install()` and before `launch()`: switches to Eclipse Temurin when it is
/// enabled and ready, and applies the Java profile if the real Java accepts it (dry run).
/// Any problem falls back to today's launch. Never fails the launch.
async fn apply_launch_tweaks<T: Loader>(
    config: &mut Config<T>,
    app: &tauri::AppHandle,
    settings: &UserSettings,
    modpack_id: &str,
    loader: &str,
    memory_mb: u32,
    temurin_root: &Path,
) -> LaunchPlan {
    let instance = filesystem::get_instance_metadata(modpack_id).await.ok().flatten();
    let instance_profile = instance.as_ref().and_then(|m| m.jvm_profile.as_deref());
    let profile = jvm_flags::resolve_profile(instance_profile, settings.jvm_profile.as_deref());
    let distribution = java_runtime::resolve_distribution(
        instance.as_ref().and_then(|m| m.java_distribution.as_deref()),
        settings.java_distribution.as_deref(),
    );
    if profile == JvmProfile::Off && distribution != "temurin" {
        println!("☕ Standard Java, Java profile off (no extra JVM arguments)");
        return LaunchPlan::unchanged();
    }

    let Some(java) = required_java(config).await else {
        println!("☕ Required Java unknown: standard Java, no extra JVM arguments");
        return LaunchPlan::unchanged();
    };
    let temurin_ready = distribution == "temurin" && java_runtime::temurin_ready(temurin_root, &java.component);
    let system_mb = u32::try_from(crate::total_memory_bytes() / (1024 * 1024)).unwrap_or(u32::MAX);
    let mut plan = plan_launch_tweaks(&TweakInputs {
        java: Some(&java),
        distribution,
        temurin_ready,
        loader,
        platform: java_runtime::Platform::current(),
        profile,
        heap_mb: memory_mb,
        system_mb,
        temurin_root,
    });

    // Java distribution
    if let Some(dir) = &plan.runtime_dir {
        config.runtime_dir = Some(dir.clone());
        println!("☕ Java {}: Eclipse Temurin ({})", java.major, dir.join(&java.component).display());
    } else if let Some((component, temurin_major)) = plan.queue_temurin.clone() {
        println!("☕ Java {}: Eclipse Temurin {} not ready yet, standard Java this time; downloading it in the background", java.major, temurin_major);
        java_runtime::queue_download(app.clone(), temurin_root.to_path_buf(), component, temurin_major);
    } else if distribution == "temurin" {
        println!("☕ Java {}: no Eclipse Temurin for this Java/loader/platform, standard Java", java.major);
    }

    // Java profile, checked against the Java that will actually run
    if plan.jvm_args.is_empty() {
        println!("☕ Java profile: off (no extra JVM arguments)");
        return plan;
    }
    let java_path = jvm_flags::probe_java_path(&config.get_runtime_path(), &java.component);
    let probe = jvm_flags::probe_args(&plan.jvm_args, memory_mb);

    match jvm_flags::probe_profile(&java_path, &probe).await {
        (ProbeVerdict::Compatible, _) => {
            println!(
                "☕ Java {} ({}) with profile {}: {}",
                java.major,
                java_path.display(),
                profile.as_str(),
                plan.jvm_args.join(" ")
            );
            config.custom_java_args = plan.jvm_args.clone();
        }
        (ProbeVerdict::Incompatible { stderr }, cached) => {
            eprintln!(
                "⚠️ Java {} ({}) rejected profile {}{}; launching without it. Java said:\n{}",
                java.major,
                java_path.display(),
                profile.as_str(),
                if cached { " (cached result)" } else { "" },
                stderr.trim()
            );
            let lines = jvm_flags::fallback_lines(&stderr, crate::share_log::home_dir_string().as_deref());
            let _ = app.emit(
                &format!("jvm-profile-fallback-{}", modpack_id),
                serde_json::json!({ "profile": profile.as_str(), "stderr": lines }),
            );
            plan.profile = JvmProfile::Off;
            plan.jvm_args.clear();
        }
        (ProbeVerdict::Transient { reason }, _) => {
            eprintln!(
                "⚠️ Could not check Java profile {} ({}): {}. Launching without it this time.",
                profile.as_str(),
                java_path.display(),
                reason
            );
            plan.profile = JvmProfile::Off;
            plan.jvm_args.clear();
        }
    }
    plan
}

#[cfg(test)]
mod launch_tweak_tests {
    use super::*;
    use java_runtime::{Arch, Os, Platform};

    fn ram_meta(mode: Option<&str>, recommended: Option<u32>, custom: Option<u32>) -> crate::InstanceMetadata {
        let mut m = filesystem::create_instance_metadata(
            "pack".into(), "Pack".into(), "1.0.0".into(), "forge".into(), "47.3.0".into(), "1.20.1".into(),
        );
        m.ram_allocation = mode.map(str::to_string);
        m.recommended_ram = recommended;
        m.custom_ram = custom;
        m
    }

    #[test]
    fn ram_follows_the_instance_choice() {
        assert_eq!(effective_ram_mb(Some(&ram_meta(Some("recommended"), Some(6144), None)), 4096), 6144);
        assert_eq!(effective_ram_mb(Some(&ram_meta(Some("custom"), Some(6144), Some(8192))), 4096), 8192);
        assert_eq!(effective_ram_mb(Some(&ram_meta(Some("global"), Some(6144), Some(8192))), 4096), 4096);
        assert_eq!(effective_ram_mb(Some(&ram_meta(Some("curseforge"), Some(6144), None)), 4096), 4096);
        assert_eq!(effective_ram_mb(None, 4096), 4096);
    }

    #[test]
    fn missing_ram_choice_means_recommended_like_the_frontend() {
        assert_eq!(effective_ram_mb(Some(&ram_meta(None, Some(6144), None)), 4096), 6144);
        assert_eq!(effective_ram_mb(Some(&ram_meta(None, None, None)), 4096), 4096);
    }

    #[test]
    fn ram_never_goes_below_512_mb() {
        assert_eq!(effective_ram_mb(Some(&ram_meta(Some("custom"), None, Some(100))), 4096), 512);
        assert_eq!(effective_ram_mb(None, 0), 512);
        // "custom" without a value falls back to the global setting
        assert_eq!(effective_ram_mb(Some(&ram_meta(Some("custom"), None, None)), 3072), 3072);
    }

    #[test]
    fn reads_java_requirement_from_version_json() {
        let vanilla_1_12 = r#"{"id":"1.12.2","javaVersion":{"component":"jre-legacy","majorVersion":8},"mainClass":"net.minecraft.client.main.Main"}"#;
        let forge_1_20 = r#"{"id":"1.20.1-forge-47.2.0","inheritsFrom":"1.20.1","javaVersion":{"component":"java-runtime-gamma","majorVersion":17}}"#;
        let neoforge_1_21 = r#"{"id":"neoforge-21.1.77","javaVersion":{"component":"java-runtime-delta","majorVersion":21}}"#;
        assert_eq!(parse_java_requirement(vanilla_1_12), Some(JavaRequirement { component: "jre-legacy".into(), major: 8 }));
        assert_eq!(parse_java_requirement(forge_1_20), Some(JavaRequirement { component: "java-runtime-gamma".into(), major: 17 }));
        assert_eq!(parse_java_requirement(neoforge_1_21), Some(JavaRequirement { component: "java-runtime-delta".into(), major: 21 }));
    }

    #[test]
    fn unknown_java_requirement_is_none() {
        // No javaVersion: the Lyceris default (empty component, major 0) means "unknown"
        assert_eq!(parse_java_requirement(r#"{"id":"1.6.4"}"#), None);
        assert_eq!(parse_java_requirement(r#"{"javaVersion":{"majorVersion":0}}"#), None);
        assert_eq!(parse_java_requirement(r#"{"javaVersion":{"component":"x","majorVersion":-1}}"#), None);
        assert_eq!(parse_java_requirement(r#"{"javaVersion":{"component":"","majorVersion":17}}"#), None);
        assert_eq!(parse_java_requirement("not json"), None);
    }

    const WIN: Platform = Platform { os: Os::Windows, arch: Arch::X64 };

    fn plan(java: Option<&JavaRequirement>, distribution: &str, ready: bool, loader: &str, profile: JvmProfile) -> LaunchPlan {
        plan_launch_tweaks(&TweakInputs {
            java,
            distribution,
            temurin_ready: ready,
            loader,
            platform: WIN,
            profile,
            heap_mb: 4096,
            system_mb: 16000,
            temurin_root: Path::new("meta/java_temurin"),
        })
    }

    #[test]
    fn profile_table() {
        let java17 = JavaRequirement { component: "java-runtime-gamma".into(), major: 17 };
        // Off or unknown Java: nothing changes
        assert_eq!(plan(Some(&java17), "mojang", false, "forge", JvmProfile::Off), LaunchPlan::unchanged());
        for profile in [JvmProfile::Low, JvmProfile::Balanced, JvmProfile::High] {
            assert_eq!(plan(None, "mojang", false, "forge", profile), LaunchPlan::unchanged());
            let p = plan(Some(&java17), "mojang", false, "forge", profile);
            assert_eq!(p.profile, profile);
            assert_eq!(p.jvm_args, jvm_flags::profile_args(profile, 17, 4096, 16000));
            assert!(!p.jvm_args.is_empty());
            assert_eq!(p.runtime_dir, None);
        }
    }

    #[test]
    fn distribution_table() {
        let java21 = JavaRequirement { component: "java-runtime-delta".into(), major: 21 };
        let java8 = JavaRequirement { component: "jre-legacy".into(), major: 8 };
        let java16 = JavaRequirement { component: "java-runtime-alpha".into(), major: 16 };
        let root = PathBuf::from("meta/java_temurin");

        // Mojang (default): never Temurin, never a download, ready or not
        for ready in [false, true] {
            let p = plan(Some(&java21), "mojang", ready, "fabric", JvmProfile::Off);
            assert_eq!(p, LaunchPlan::unchanged());
        }
        // Temurin ready: use it
        let p = plan(Some(&java21), "temurin", true, "fabric", JvmProfile::Off);
        assert_eq!(p.runtime_dir, Some(root.clone()));
        assert_eq!(p.queue_temurin, None);
        // Temurin not ready: Mojang this time, download queued by component
        let p = plan(Some(&java21), "temurin", false, "fabric", JvmProfile::Off);
        assert_eq!(p.runtime_dir, None);
        assert_eq!(p.queue_temurin, Some(("java-runtime-delta".to_string(), 21)));
        // Unknown Java requirement: nothing at all
        assert_eq!(plan(None, "temurin", true, "fabric", JvmProfile::High), LaunchPlan::unchanged());
        // No Temurin for this case (Forge + Java 8, Java 16): Mojang, no download
        for (java, loader) in [(&java8, "forge"), (&java16, "fabric")] {
            let p = plan(Some(java), "temurin", false, loader, JvmProfile::Off);
            assert_eq!((p.runtime_dir, p.queue_temurin), (None, None), "{:?} {}", java, loader);
        }
        // Fabric + Java 8 does get Temurin 8
        assert_eq!(plan(Some(&java8), "temurin", false, "fabric", JvmProfile::Off).queue_temurin, Some(("jre-legacy".to_string(), 8)));
        // Unknown distribution value behaves like Mojang
        assert_eq!(plan(Some(&java21), "graalvm", true, "fabric", JvmProfile::Off), LaunchPlan::unchanged());
        // Temurin and the profile are independent
        let p = plan(Some(&java21), "temurin", true, "fabric", JvmProfile::Balanced);
        assert_eq!(p.runtime_dir, Some(root));
        assert_eq!(p.profile, JvmProfile::Balanced);
        assert!(!p.jvm_args.is_empty());
    }
}

/// Instances the player asked to stop, so their non-zero exit isn't reported as a crash
static STOP_REQUESTED: Lazy<std::sync::Mutex<std::collections::HashSet<String>>> =
    Lazy::new(|| std::sync::Mutex::new(std::collections::HashSet::new()));

/// True (and forgets it) when Stop was pressed for this modpack
fn take_stop_request(modpack_id: &str) -> bool {
    STOP_REQUESTED.lock().map(|mut set| set.remove(modpack_id)).unwrap_or(false)
}

/// Whether the game of this modpack is still running (the exit watcher removes it first)
pub fn is_game_running(modpack_id: &str) -> bool {
    RUNNING_PROCS.lock().map(|m| m.contains_key(modpack_id)).unwrap_or(false)
}

/// Wait for the game to exit and tell the UI whether it crashed, so the player sees
/// an explanation instead of the launcher silently going back to "Play"
fn watch_game_exit(
    app: tauri::AppHandle,
    modpack_id: String,
    instance_dir: PathBuf,
    child_arc: std::sync::Arc<AsyncMutex<tokio::process::Child>>,
    install_guard: crate::launcher::InstallGuard,
    session: crate::utils::game_session::GameSession,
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
        if status.is_ok() {
            session.finish();
        }
        drop(install_guard);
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
            diagnose_crash(&instance_dir, crash_report.as_deref(), Some(launched_at))
        };
        // Non-zero exit = crash. A "clean" exit in the first 60 s (the loading screen) only
        // counts when the log shows why, so closing the game quickly isn't called a crash.
        let crashed = !stopped_by_user
            && (!exited_cleanly || (short_session && (crash_report.is_some() || diagnosis.is_some())));

        if crashed {
            println!("💥 Minecraft exited unexpectedly (code {:?}, after {}s), crash report: {:?}, cause: {:?}",
                exit_code, played_secs, crash_report, diagnosis);
        }

        // The dialog text is easy to screenshot or copy: no Windows user name in it
        let home = crate::share_log::home_dir_string();
        let shown = |text: &str| crate::share_log::redact(text, home.as_deref()).0;
        let _ = app.emit(&format!("minecraft-exited-{}", modpack_id), serde_json::json!({
            "crashed": crashed,
            "exitCode": exit_code,
            "crashReport": crash_report.as_deref().map(|path| shown(&crash_report_for_display(&instance_dir, path))),
            "shortSession": short_session,
            "cause": diagnosis.as_ref().map(|d| d.cause),
            "causeLine": diagnosis.as_ref().map(|d| shown(&d.line)),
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

/// Look for a known cause in the crash report, then in the end of logs/latest.log.
/// A latest.log older than this launch (`since`) belongs to an earlier session: when the
/// JVM fails before Minecraft starts, the game never rewrites it, and reading it gave the
/// previous session's cause (e.g. "mod conflict" for a launch that ran out of memory).
pub fn diagnose_crash(
    instance_dir: &std::path::Path,
    crash_report: Option<&str>,
    since: Option<std::time::SystemTime>,
) -> Option<CrashDiagnosis> {
    let mut texts = Vec::new();
    if let Some(report) = crash_report {
        if let Ok(text) = std::fs::read_to_string(report) {
            texts.push(text);
        }
    }
    let latest_log = instance_dir.join("logs").join("latest.log");
    let log_is_current = match (since, std::fs::metadata(&latest_log).and_then(|m| m.modified())) {
        (Some(since), Ok(modified)) => modified + std::time::Duration::from_secs(2) >= since,
        _ => true,
    };
    if let Some(bytes) = log_is_current.then(|| std::fs::read(&latest_log).ok()).flatten() {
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
        let d = diagnose_crash(&dir, None, None).unwrap();
        assert_eq!(d.cause, "out_of_memory");
        assert!(d.line.contains("OutOfMemoryError"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ignores_a_latest_log_from_an_earlier_session() {
        let dir = std::env::temp_dir().join(format!("lk-crash-old-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("logs")).unwrap();
        std::fs::write(dir.join("logs/latest.log"), "Mixin apply failed x.mixins.json\n").unwrap();
        let launched_later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        assert_eq!(diagnose_crash(&dir, None, Some(launched_later)), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Crash report path as the player sees it: relative to the instance folder
/// (`crash-reports/crash-....txt`), which is what matters and hides the user name
fn crash_report_for_display(instance_dir: &std::path::Path, report: &str) -> String {
    std::path::Path::new(report)
        .strip_prefix(instance_dir)
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| report.to_string())
}

#[cfg(test)]
mod crash_display_tests {
    #[test]
    fn crash_report_is_shown_relative_to_the_instance() {
        let instance = std::path::Path::new("/home/alguien/LKLauncher/instances/pack");
        let report = instance.join("crash-reports").join("crash-1.txt");
        assert_eq!(
            super::crash_report_for_display(instance, &report.to_string_lossy()),
            "crash-reports/crash-1.txt"
        );
        assert_eq!(super::crash_report_for_display(instance, "/elsewhere/x.txt"), "/elsewhere/x.txt");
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
#[cfg(test)]
mod auth_launch_tests {
    use super::*;
    use crate::auth_refresh::{RefreshCoordinator, AUTH_UNAVAILABLE, SESSION_EXPIRED};
    use lyceris::auth::microsoft::MinecraftAccount;

    fn now() -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
    }

    fn settings(method: &str, exp: u64, access: &str, refresh: &str) -> UserSettings {
        serde_json::from_value(serde_json::json!({
            "username": "Offline", "allocatedRam": 4, "language": "en", "authMethod": method,
            "microsoftAccount": { "xuid": "x", "exp": exp, "uuid": "uuid", "username": "Fake",
                "accessToken": access, "refreshToken": refresh, "clientId": "c" },
        }))
        .unwrap()
    }

    fn fresh() -> MinecraftAccount {
        MinecraftAccount {
            uuid: "uuid".into(), username: "Fake".into(), exp: 1,
            access_token: "FAKE-NEW".into(), refresh_token: "FAKE-NEW-REFRESH".into(),
            ..Default::default()
        }
    }

    async fn launch(settings: &UserSettings, outcome: Result<MinecraftAccount, String>) -> Result<(AuthMethod, bool)> {
        auth_method_with(settings, false, |_| async move { outcome })
            .await
            .map(|(method, refreshed)| (method, refreshed.is_some()))
    }

    fn token(method: &AuthMethod) -> &str {
        match method {
            AuthMethod::Microsoft { access_token, .. } => access_token,
            _ => "offline",
        }
    }

    #[tokio::test]
    async fn offline_mode_is_unchanged() {
        let (method, _) = launch(&settings("offline", 0, "", ""), Err("never called".into())).await.unwrap();
        assert!(matches!(method, AuthMethod::Offline { .. }));
    }

    #[tokio::test]
    async fn a_microsoft_account_never_launches_without_credentials() {
        // Token lost from the credential store while `exp` is still in the future
        let error = launch(&settings("microsoft", now() + 3600, "", ""), Ok(fresh())).await.err().unwrap();
        assert!(error.to_string().starts_with(SESSION_EXPIRED), "{error}");
        for code in [SESSION_EXPIRED, AUTH_UNAVAILABLE] {
            let expired = settings("microsoft", now() - 10, "FAKE-OLD", "FAKE-REFRESH");
            let error = launch(&expired, Err(format!("{code}: test"))).await.err().unwrap();
            assert!(error.to_string().starts_with(code), "{error}");
        }
    }

    #[tokio::test]
    async fn a_valid_token_is_used_and_a_missing_one_is_refreshed() {
        let valid = settings("microsoft", now() + 3600, "FAKE-OLD", "FAKE-REFRESH");
        let (method, refreshed) = launch(&valid, Err("never called".into())).await.unwrap();
        assert_eq!((token(&method), refreshed), ("FAKE-OLD", false));
        // Clock ahead: the new token already looks expired here, it is still used
        let expired = settings("microsoft", now() + 3600, "", "FAKE-REFRESH");
        let (method, refreshed) = launch(&expired, Ok(fresh())).await.unwrap();
        assert_eq!((token(&method), refreshed), ("FAKE-NEW", true));
    }

    #[tokio::test]
    async fn installing_never_spends_the_refresh_token() {
        let expired = settings("microsoft", now() - 10, "FAKE-OLD", "FAKE-REFRESH");
        let (method, refreshed) = auth_method_with(&expired, true, |_| async { panic!("refreshed") }).await.unwrap();
        assert!(matches!(method, AuthMethod::Offline { .. }) && refreshed.is_none());
    }

    #[tokio::test]
    async fn launch_and_frontend_refresh_together_only_once() {
        let shared = RefreshCoordinator::default();
        let coordinator = &shared;
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let provider = || async {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            Ok(fresh())
        };
        let expired = settings("microsoft", now() - 10, "FAKE-OLD", "FAKE-REFRESH");
        let from_launch = auth_method_with(&expired, false, |token| async move {
            coordinator.run(&token, |_| provider()).await
        });
        let from_frontend = coordinator.run("FAKE-REFRESH", |_| provider());
        let (launched, front) = tokio::join!(from_launch, from_frontend);
        assert_eq!(token(&launched.unwrap().0), front.unwrap().access_token);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
}
