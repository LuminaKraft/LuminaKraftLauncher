//! Java performance profiles: extra JVM arguments tuned for Minecraft, plus the dry run
//! (`java ... -version`) that checks a profile against the real Java before launching.
//!
//! `Off` (the default) adds nothing, so the launch is exactly what it was before.
//! The profiles never change `-Xmx`: the RAM setting still decides the heap.

use once_cell::sync::Lazy;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JvmProfile {
    Off,
    Low,
    Balanced,
    High,
}

impl JvmProfile {
    /// Parses a stored value. Unknown values are `None` (callers treat that as `Off`).
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "off" => Some(Self::Off),
            "low" => Some(Self::Low),
            "balanced" => Some(Self::Balanced),
            "high" => Some(Self::High),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::Balanced => "balanced",
            Self::High => "high",
        }
    }
}

/// Effective profile: instance (unless missing or "global") > global > off.
/// Any unknown value means `Off`.
pub fn resolve_profile(instance: Option<&str>, global: Option<&str>) -> JvmProfile {
    let chosen = match instance {
        Some(value) if value != "global" => Some(value),
        _ => global,
    };
    chosen.and_then(JvmProfile::parse).unwrap_or(JvmProfile::Off)
}

/// Values accepted by `update_instance_jvm_settings`: none, "global" or a profile.
pub fn validate_instance_setting(value: Option<&str>) -> Result<(), &'static str> {
    match value {
        None | Some("global") => Ok(()),
        Some(v) if JvmProfile::parse(v).is_some() => Ok(()),
        _ => Err("INVALID_PROFILE"),
    }
}

/// Goes first so an unknown flag *name* can't stop Java from starting.
const PREFIX: &str = "-XX:+IgnoreUnrecognizedVMOptions";

/// Aikar's G1 flags, adapted. `UnlockExperimentalVMOptions` must stay before the
/// experimental `G1*Percent` flags.
const G1_ARGS: &[&str] = &[
    "-XX:+UseG1GC",
    "-XX:+ParallelRefProcEnabled",
    "-XX:MaxGCPauseMillis=200",
    "-XX:+UnlockExperimentalVMOptions",
    "-XX:+DisableExplicitGC",
    "-XX:G1NewSizePercent=30",
    "-XX:G1MaxNewSizePercent=40",
    "-XX:G1HeapRegionSize=8M",
    "-XX:G1ReservePercent=20",
    "-XX:G1HeapWastePercent=5",
    "-XX:G1MixedGCCountTarget=4",
    "-XX:InitiatingHeapOccupancyPercent=15",
    "-XX:G1MixedGCLiveThresholdPercent=90",
    "-XX:SurvivorRatio=32",
    "-XX:+PerfDisableSharedMem",
    "-XX:MaxTenuringThreshold=1",
];

const LOW_ARGS: &[&str] = &[
    "-XX:+UseG1GC",
    "-XX:MaxGCPauseMillis=100",
    "-XX:+ParallelRefProcEnabled",
    "-XX:+DisableExplicitGC",
    "-XX:+UseStringDeduplication",
];

/// ZGC only with a big heap on a big machine ("16 GB" PCs report ~15.8 GiB)
const ZGC_MIN_HEAP_MB: u32 = 8192;
const ZGC_MIN_SYSTEM_MB: u32 = 15000;

fn with_prefix(args: &[&str]) -> Vec<String> {
    std::iter::once(PREFIX).chain(args.iter().copied()).map(String::from).collect()
}

/// Extra JVM arguments for a profile. Pure: same inputs, same vector.
pub fn profile_args(profile: JvmProfile, java_major: u32, heap_mb: u32, system_mb: u32) -> Vec<String> {
    match profile {
        JvmProfile::Off => Vec::new(),
        JvmProfile::Low => with_prefix(LOW_ARGS),
        JvmProfile::Balanced => with_prefix(G1_ARGS),
        JvmProfile::High => {
            let mut args = if java_major >= 21 && heap_mb >= ZGC_MIN_HEAP_MB && system_mb >= ZGC_MIN_SYSTEM_MB {
                let mut zgc = with_prefix(&["-XX:+UseZGC"]);
                // Generational ZGC is opt-in on 21-22 and the default from 23 (the flag only warns there)
                if (21..=22).contains(&java_major) {
                    zgc.push("-XX:+ZGenerational".to_string());
                }
                zgc
            } else {
                with_prefix(G1_ARGS)
            };
            // Pre-touching the whole heap only when it is at most half of the machine's RAM
            if heap_mb <= system_mb / 2 {
                args.push("-XX:+AlwaysPreTouch".to_string());
                args.push(format!("-Xms{}M", heap_mb));
            }
            args
        }
    }
}

/// Arguments for the dry run: same heap and profile as the launch, minus `-Xms` and
/// `AlwaysPreTouch` (they would reserve the whole heap just to print the version).
pub fn probe_args(profile_args: &[String], heap_mb: u32) -> Vec<String> {
    let mut args = vec![format!("-Xmx{}M", heap_mb)];
    args.extend(
        profile_args
            .iter()
            .filter(|a| !a.starts_with("-Xms") && a.as_str() != "-XX:+AlwaysPreTouch")
            .cloned(),
    );
    args.push("-version".to_string());
    args
}

/// Console `java` (never `javaw`) inside a runtime folder, laid out like Lyceris expects.
pub fn probe_java_path(runtime_dir: &Path, component: &str) -> PathBuf {
    let root = runtime_dir.join(component);
    if cfg!(target_os = "macos") {
        root.join("jre.bundle").join("Contents").join("Home").join("bin").join("java")
    } else if cfg!(windows) {
        root.join("bin").join("java.exe")
    } else {
        root.join("bin").join("java")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeResult {
    /// Exit code 0
    Ok,
    /// Java ran and exited with an error
    Rejected { stderr: String },
    /// Timeout, could not start, executable missing
    Unavailable { reason: String },
}

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Runs Java outside the game: no console window, no stdin, output captured, killed on timeout.
pub async fn run_java_probe(java: &Path, args: &[String]) -> ProbeResult {
    if !java.is_file() {
        return ProbeResult::Unavailable { reason: format!("Java not found: {}", java.display()) };
    }
    let mut cmd = tokio::process::Command::new(java);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match tokio::time::timeout(PROBE_TIMEOUT, cmd.output()).await {
        Err(_) => ProbeResult::Unavailable { reason: "timed out after 10 s".to_string() },
        Ok(Err(e)) => ProbeResult::Unavailable { reason: format!("could not start Java: {}", e) },
        Ok(Ok(output)) if output.status.success() => ProbeResult::Ok,
        Ok(Ok(output)) => {
            // JVM startup errors go to stderr, but some builds print them on stdout
            let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
            let stdout = String::from_utf8_lossy(&output.stdout);
            if !stdout.trim().is_empty() {
                text.push('\n');
                text.push_str(&stdout);
            }
            ProbeResult::Rejected { stderr: text }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeVerdict {
    Compatible,
    /// Java refused the profile's arguments: launch with `off` and tell the player
    Incompatible { stderr: String },
    /// Something else failed: launch with `off` without blaming the profile
    Transient { reason: String },
}

impl ProbeVerdict {
    /// Only definite answers are remembered; a transient failure is retried next launch.
    pub fn is_cacheable(&self) -> bool {
        !matches!(self, Self::Transient { .. })
    }
}

const INCOMPATIBLE_MARKERS: &[&str] = &[
    "Unrecognized VM option",
    "Improperly specified VM option",
    "Multiple garbage collectors",
    "is experimental",
    "Could not create the Java Virtual Machine",
];

/// Heap problems also end in "Could not create the Java Virtual Machine", but they are
/// caused by the RAM setting, not the profile, and `off` would fail the same way.
const HEAP_MARKERS: &[&str] = &[
    "Could not reserve enough space",
    "Invalid maximum heap size",
    "Invalid initial heap size",
    "Too small",
];

pub fn classify_probe(result: &ProbeResult) -> ProbeVerdict {
    match result {
        ProbeResult::Ok => ProbeVerdict::Compatible,
        ProbeResult::Rejected { stderr } => {
            let blames_heap = HEAP_MARKERS.iter().any(|m| stderr.contains(m));
            if !blames_heap && INCOMPATIBLE_MARKERS.iter().any(|m| stderr.contains(m)) {
                ProbeVerdict::Incompatible { stderr: stderr.clone() }
            } else {
                ProbeVerdict::Transient { reason: format!("Java exited with an error: {}", stderr.trim()) }
            }
        }
        ProbeResult::Unavailable { reason } => ProbeVerdict::Transient { reason: reason.clone() },
    }
}

/// Verdicts per (java path + args) for this launcher session (~0.3-1 s per probe)
static PROBE_CACHE: Lazy<std::sync::Mutex<HashMap<String, ProbeVerdict>>> =
    Lazy::new(|| std::sync::Mutex::new(HashMap::new()));

fn cache_key(java: &Path, args: &[String]) -> String {
    format!("{}\u{0}{}", java.display(), args.join("\u{0}"))
}

/// Dry run with cache. Returns the verdict and whether it came from the cache.
pub async fn probe_profile(java: &Path, args: &[String]) -> (ProbeVerdict, bool) {
    let key = cache_key(java, args);
    if let Some(cached) = PROBE_CACHE.lock().ok().and_then(|c| c.get(&key).cloned()) {
        return (cached, true);
    }
    let verdict = classify_probe(&run_java_probe(java, args).await);
    if verdict.is_cacheable() {
        if let Ok(mut cache) = PROBE_CACHE.lock() {
            cache.insert(key, verdict.clone());
        }
    }
    (verdict, false)
}

/// Up to 5 non-empty lines of the JVM's error, already redacted, for the player's dialog.
pub fn fallback_lines(stderr: &str, home: Option<&str>) -> Vec<String> {
    let (redacted, _) = crate::share_log::redact(stderr, home);
    redacted
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(5)
        .map(String::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB16: u32 = 16_000;
    const GB8: u32 = 7_900;

    fn has(args: &[String], flag: &str) -> bool {
        args.iter().any(|a| a == flag)
    }

    fn gc_count(args: &[String]) -> usize {
        args.iter().filter(|a| a.starts_with("-XX:+Use") && a.ends_with("GC")).count()
    }

    fn pos(args: &[String], flag: &str) -> usize {
        args.iter().position(|a| a == flag).unwrap_or_else(|| panic!("{} missing", flag))
    }

    #[test]
    fn off_adds_nothing() {
        for major in [8, 17, 21, 23, 25] {
            assert!(profile_args(JvmProfile::Off, major, 4096, GB16).is_empty());
        }
    }

    #[test]
    fn low_profile_exact_vector() {
        let expected: Vec<String> = [
            PREFIX,
            "-XX:+UseG1GC",
            "-XX:MaxGCPauseMillis=100",
            "-XX:+ParallelRefProcEnabled",
            "-XX:+DisableExplicitGC",
            "-XX:+UseStringDeduplication",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        for major in [8, 17, 21, 23, 25] {
            assert_eq!(profile_args(JvmProfile::Low, major, 4096, GB8), expected);
        }
    }

    #[test]
    fn balanced_is_prefix_plus_g1_for_every_java() {
        for major in [8, 17, 21, 23, 25] {
            for (heap, system) in [(2048, GB8), (12288, GB16 * 2)] {
                let args = profile_args(JvmProfile::Balanced, major, heap, system);
                assert_eq!(args, with_prefix(G1_ARGS));
                assert!(!has(&args, "-XX:+AlwaysPreTouch"));
            }
        }
    }

    #[test]
    fn high_profile_table() {
        // (java, heap, system) -> (zgc, zgenerational, pretouch)
        let cases = [
            (8, 10240, 32000, false, false, true),   // Java 8 never gets ZGC
            (17, 10240, 32000, false, false, true),  // 17: G1
            (21, 10240, 32000, true, true, true),    // 21: generational ZGC
            (22, 10240, 32000, true, true, true),
            (23, 10240, 32000, true, false, true),   // 23+: generational is the default
            (25, 10240, 32000, true, false, true),
            (21, 6144, 32000, false, false, true),   // heap < 8 GB: G1
            (21, 10240, 14000, false, false, false), // machine < 15000 MiB: G1, heap > half
            (21, 8192, GB16, true, true, false),     // "16 GB" PC: ZGC, but 8 GB is more than half: no pre-touch
            (17, 6144, GB8, false, false, false),    // heap > half of RAM: no pre-touch
            (17, 3072, GB8, false, false, true),
        ];
        for (major, heap, system, zgc, zgen, pretouch) in cases {
            let args = profile_args(JvmProfile::High, major, heap, system);
            let ctx = format!("java {} heap {} system {}: {:?}", major, heap, system, args);
            assert_eq!(args[0], PREFIX, "{}", ctx);
            assert_eq!(has(&args, "-XX:+UseZGC"), zgc, "{}", ctx);
            assert_eq!(has(&args, "-XX:+UseG1GC"), !zgc, "{}", ctx);
            assert_eq!(has(&args, "-XX:+ZGenerational"), zgen, "{}", ctx);
            let expect_pretouch = pretouch;
            assert_eq!(has(&args, "-XX:+AlwaysPreTouch"), expect_pretouch, "{}", ctx);
            assert_eq!(has(&args, &format!("-Xms{}M", heap)), expect_pretouch, "{}", ctx);
            assert_eq!(gc_count(&args), 1, "{}", ctx);
        }
    }

    #[test]
    fn exactly_one_gc_and_unlock_before_experimental_flags() {
        for profile in [JvmProfile::Low, JvmProfile::Balanced, JvmProfile::High] {
            for major in [8, 17, 21, 23, 25] {
                for (heap, system) in [(2048, GB8), (4096, GB8), (10240, 32000), (12288, GB16)] {
                    let args = profile_args(profile, major, heap, system);
                    assert_eq!(gc_count(&args), 1, "{:?} {} {:?}", profile, major, args);
                    assert_eq!(args[0], PREFIX);
                    if has(&args, "-XX:G1NewSizePercent=30") {
                        let unlock = pos(&args, "-XX:+UnlockExperimentalVMOptions");
                        for experimental in ["-XX:G1NewSizePercent=30", "-XX:G1MaxNewSizePercent=40", "-XX:G1MixedGCLiveThresholdPercent=90"] {
                            assert!(unlock < pos(&args, experimental), "{} before unlock", experimental);
                        }
                    }
                    assert!(!args.iter().any(|a| a.starts_with("-Xmx")), "profiles never set -Xmx");
                    assert!(!args.iter().any(|a| a.contains("${") || a.starts_with('@')));
                }
            }
        }
    }

    #[test]
    fn resolves_instance_then_global_then_off() {
        use JvmProfile::*;
        assert_eq!(resolve_profile(None, None), Off);
        assert_eq!(resolve_profile(None, Some("balanced")), Balanced);
        assert_eq!(resolve_profile(Some("global"), Some("high")), High);
        assert_eq!(resolve_profile(Some("low"), Some("high")), Low);
        assert_eq!(resolve_profile(Some("off"), Some("high")), Off);
        assert_eq!(resolve_profile(Some("turbo"), Some("high")), Off);
        assert_eq!(resolve_profile(None, Some("turbo")), Off);
        assert_eq!(resolve_profile(Some("global"), None), Off);
    }

    #[test]
    fn validates_instance_settings() {
        for ok in [None, Some("global"), Some("off"), Some("low"), Some("balanced"), Some("high")] {
            assert!(validate_instance_setting(ok).is_ok(), "{:?}", ok);
        }
        for bad in ["", "High", "turbo", "-Xmx99G"] {
            assert_eq!(validate_instance_setting(Some(bad)), Err("INVALID_PROFILE"));
        }
        for p in [JvmProfile::Off, JvmProfile::Low, JvmProfile::Balanced, JvmProfile::High] {
            assert_eq!(JvmProfile::parse(p.as_str()), Some(p));
        }
    }

    #[test]
    fn probe_args_match_the_launch_without_heap_reservation() {
        let args = profile_args(JvmProfile::High, 17, 4096, GB16);
        assert!(has(&args, "-XX:+AlwaysPreTouch"));
        let probe = probe_args(&args, 4096);
        assert_eq!(probe.first().map(String::as_str), Some("-Xmx4096M"));
        assert_eq!(probe.last().map(String::as_str), Some("-version"));
        assert!(!has(&probe, "-XX:+AlwaysPreTouch"));
        assert!(!probe.iter().any(|a| a.starts_with("-Xms")));
        let rest: Vec<&String> = args.iter().filter(|a| !a.starts_with("-Xms") && a.as_str() != "-XX:+AlwaysPreTouch").collect();
        assert_eq!(probe[1..probe.len() - 1].iter().collect::<Vec<_>>(), rest);
    }

    #[test]
    fn java_path_is_the_console_java() {
        let p = probe_java_path(Path::new("rt"), "java-runtime-gamma");
        let s = p.to_string_lossy();
        assert!(s.contains("java-runtime-gamma"));
        assert!(!s.contains("javaw"));
        #[cfg(windows)]
        assert!(s.ends_with("bin\\java.exe"));
        #[cfg(target_os = "macos")]
        assert!(s.ends_with("jre.bundle/Contents/Home/bin/java"));
    }

    #[test]
    fn classifies_probe_results() {
        let rejected = |s: &str| ProbeResult::Rejected { stderr: s.to_string() };
        assert_eq!(classify_probe(&ProbeResult::Ok), ProbeVerdict::Compatible);
        for incompatible in [
            "Unrecognized VM option 'UseZGC'\nError: Could not create the Java Virtual Machine.",
            "Improperly specified VM option 'G1NewSizePercent=abc'",
            "Error occurred during initialization of VM\nMultiple garbage collectors selected",
            "Error: VM option 'G1NewSizePercent' is experimental and must be enabled via -XX:+UnlockExperimentalVMOptions.",
            "Error: Could not create the Java Virtual Machine.\nError: A fatal exception has occurred. Program will exit.",
        ] {
            assert!(matches!(classify_probe(&rejected(incompatible)), ProbeVerdict::Incompatible { .. }), "{}", incompatible);
        }
        for transient in [
            "Error occurred during initialization of VM\nCould not reserve enough space for 10485760KB object heap\nError: Could not create the Java Virtual Machine.",
            "Invalid maximum heap size: -Xmx99999999M\nError: Could not create the Java Virtual Machine.",
            "Exception in thread main java.lang.Error: something else",
        ] {
            assert!(matches!(classify_probe(&rejected(transient)), ProbeVerdict::Transient { .. }), "{}", transient);
        }
        let unavailable = ProbeResult::Unavailable { reason: "timed out after 10 s".into() };
        assert!(matches!(classify_probe(&unavailable), ProbeVerdict::Transient { .. }));
    }

    #[test]
    fn only_definite_verdicts_are_cacheable() {
        assert!(ProbeVerdict::Compatible.is_cacheable());
        assert!(ProbeVerdict::Incompatible { stderr: String::new() }.is_cacheable());
        assert!(!ProbeVerdict::Transient { reason: String::new() }.is_cacheable());
    }

    #[tokio::test]
    async fn missing_java_is_transient_and_not_cached() {
        let java = std::env::temp_dir().join("lk-no-such-runtime").join("bin").join("java.exe");
        let args = vec!["-version".to_string()];
        let (verdict, cached) = probe_profile(&java, &args).await;
        assert!(matches!(verdict, ProbeVerdict::Transient { .. }), "{:?}", verdict);
        assert!(!cached);
        assert!(!PROBE_CACHE.lock().unwrap().contains_key(&cache_key(&java, &args)));
        // A second call probes again instead of reusing a cached failure
        let (_, cached_again) = probe_profile(&java, &args).await;
        assert!(!cached_again);
    }

    #[test]
    fn fallback_lines_are_short_and_redacted() {
        let stderr = "\nUnrecognized VM option 'Foo' in C:\\Users\\Pepe\\x\n\nline2\nline3\nline4\nline5\nline6\n";
        let lines = fallback_lines(stderr, None);
        assert_eq!(lines.len(), 5);
        assert!(lines[0].contains("[REDACTED_USER]"), "{:?}", lines);
        assert!(!lines.iter().any(|l| l.contains("Pepe")));
    }
}

/// Real dry runs against the Java runtimes on this machine (`meta/java_versions/*`, the
/// ones the launcher already downloaded from Mojang), the Temurin test cache, and any extra JAVA homes listed in
/// `LK_TEST_JAVA_HOMES` (separated by `;`). Run with:
/// `cargo test -- --ignored jvm_flags_real --nocapture`
#[cfg(test)]
mod real_tests {
    use super::*;

    fn java_major_from_version_output(text: &str) -> Option<u32> {
        // `openjdk version "1.8.0_51"` / `"17.0.8"` / `"21.0.3"`
        let start = text.find('"')? + 1;
        let version = &text[start..start + text[start..].find('"')?];
        let mut parts = version.split(['.', '_', '-', '+']);
        let first: u32 = parts.next()?.parse().ok()?;
        if first == 1 { parts.next()?.parse().ok() } else { Some(first) }
    }

    fn candidate_javas() -> Vec<PathBuf> {
        let mut found = Vec::new();
        if let Ok(root) = crate::paths::launcher_root() {
            let runtimes = root.join("meta").join("java_versions");
            if let Ok(entries) = std::fs::read_dir(&runtimes) {
                for entry in entries.flatten() {
                    let component = entry.file_name().to_string_lossy().into_owned();
                    let java = probe_java_path(&runtimes, &component);
                    if java.is_file() {
                        found.push(java);
                    }
                }
            }
        }
        // Temurin downloaded by `cargo test -- --ignored temurin_real`
        let cache = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("temurin-test-cache");
        if let Ok(entries) = std::fs::read_dir(&cache) {
            for entry in entries.flatten() {
                let component = entry.file_name().to_string_lossy().into_owned();
                let java = probe_java_path(&cache, &component);
                if java.is_file() {
                    found.push(java);
                }
            }
        }
        if let Ok(extra) = std::env::var("LK_TEST_JAVA_HOMES") {
            for home in extra.split(';').filter(|s| !s.trim().is_empty()) {
                let java = Path::new(home.trim()).join("bin").join(if cfg!(windows) { "java.exe" } else { "java" });
                if java.is_file() {
                    found.push(java);
                }
            }
        }
        found
    }

    #[tokio::test]
    #[ignore]
    async fn jvm_flags_real() {
        let javas = candidate_javas();
        if javas.is_empty() {
            eprintln!("No Java runtimes found (meta/java_versions or LK_TEST_JAVA_HOMES); nothing to test");
            return;
        }
        let mut failures = Vec::new();
        for java in javas {
            let output = tokio::process::Command::new(&java).arg("-version").output().await.expect("run java -version");
            let text = String::from_utf8_lossy(&output.stderr).into_owned();
            let Some(major) = java_major_from_version_output(&text) else {
                eprintln!("skip {}: could not read version", java.display());
                continue;
            };
            for profile in [JvmProfile::Low, JvmProfile::Balanced, JvmProfile::High] {
                for (heap, system) in [(2048, 7900), (4096, 16000), (10240, 32000)] {
                    let args = probe_args(&profile_args(profile, major, heap, system), heap);
                    let result = run_java_probe(&java, &args).await;
                    println!("java {} {:?} heap {} system {} -> {:?}", major, profile, heap, system, result);
                    if result != ProbeResult::Ok {
                        failures.push(format!("{} (java {}) {:?} {}/{}: {:?}", java.display(), major, profile, heap, system, result));
                    }
                }
            }
        }
        assert!(failures.is_empty(), "profiles rejected:\n{}", failures.join("\n"));
    }

    #[test]
    fn reads_java_major_from_version_banner() {
        assert_eq!(java_major_from_version_output("java version \"1.8.0_51\"\nJava(TM) SE"), Some(8));
        assert_eq!(java_major_from_version_output("openjdk version \"17.0.8\" 2023-07-18"), Some(17));
        assert_eq!(java_major_from_version_output("openjdk version \"21.0.3\" 2024-04-16 LTS"), Some(21));
    }
}
