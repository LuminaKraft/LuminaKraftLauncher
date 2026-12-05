use super::*;
use sha2::{Digest, Sha512};
use sysinfo::{ProcessesToUpdate, System};

const MIB: usize = 1024 * 1024;
const SAMPLE: Duration = Duration::from_millis(5);

fn cpu_ticks() -> u64 {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    };
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // The four FILETIME values remain writable for the duration of the call.
    let ok = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    };
    assert_ne!(ok, 0, "could not measure process CPU time");
    let value =
        |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) + u64::from(time.dwLowDateTime);
    value(kernel) + value(user)
}

fn sample(system: &mut System, pid: sysinfo::Pid, temp: &Path) -> (u64, u64, u64) {
    system.refresh_processes(ProcessesToUpdate::Some(&[pid]), false);
    let process = system.process(pid).expect("benchmark process");
    let storage = walkdir::WalkDir::new(temp)
        .follow_links(false)
        .into_iter()
        .filter_map(|entry| entry.ok().and_then(|entry| entry.metadata().ok()))
        .filter(|metadata| metadata.is_file())
        .map(|metadata| metadata.len())
        .sum();
    (
        process.memory(),
        process.disk_usage().total_written_bytes,
        storage,
    )
}

async fn measure(root: &Path, version: &str, zip: &Path) -> serde_json::Value {
    let pid = sysinfo::get_current_pid().unwrap();
    let mut system = System::new();
    let temp = root.join("temp");
    let (_, writes_before, _) = sample(&mut system, pid, &temp);
    let (stop, samples) = std::sync::mpsc::channel();
    let (ready, sampler_ready) = std::sync::mpsc::channel();
    let sampler = std::thread::spawn(move || {
        let mut system = System::new();
        let mut memory_peak = 0u64;
        let mut temp_peak = 0u64;
        loop {
            let (memory, _, storage) = sample(&mut system, pid, &temp);
            memory_peak = memory_peak.max(memory);
            temp_peak = temp_peak.max(storage);
            let _ = ready.send(());
            match samples.recv_timeout(SAMPLE) {
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => (),
                _ => return (memory_peak, temp_peak),
            }
        }
    });
    sampler_ready.recv_timeout(DEADLINE).unwrap();
    let started = std::time::Instant::now();
    let cpu_before = cpu_ticks();
    let installed = install(INSTALL_ID, version, zip.to_str().unwrap(), false).await;
    let duration_ms = started.elapsed().as_secs_f64() * 1000.0;
    let cpu_ms = (cpu_ticks() - cpu_before) as f64 / 10_000.0;
    stop.send(()).unwrap();
    let (memory_peak, temp_peak) = sampler.join().unwrap();
    let (_, writes_after, _) = sample(&mut system, pid, &root.join("temp"));
    assert!(installed.unwrap().is_empty());
    json!({
        "durationMs":duration_ms, "processCpuMs":cpu_ms,
        "processIoWrittenBytes":writes_after.saturating_sub(writes_before),
        "sampledPeakWorkingSetBytes":memory_peak, "sampledPeakTemporaryBytes":temp_peak,
        "samplingIntervalMs":SAMPLE.as_millis()
    })
}

pub(super) async fn run() {
    let sizes = [("/stable", 8 * MIB), ("/old", 2 * MIB), ("/new", 2 * MIB)];
    let server = Server::new(move |line| {
        let path = line.split(' ').nth(1).unwrap();
        let size = sizes.iter().find(|(name, _)| *name == path).unwrap().1;
        ("200 OK".into(), vec![path.as_bytes()[1]; size])
    });
    let fixture = initialize(Some(server.address.port()), Some(SPACE)).unwrap();
    seed_minecraft(&fixture.root);
    let zip = fixture.root.join("benchmark.mrpack");
    let hash_file = fixture.root.join("benchmark-hash-input");
    let override_bytes = vec![b'c'; MIB];
    let mut results = Vec::new();
    for (version, changing) in [("1", "/old"), ("2", "/new")] {
        let files = ["/stable", changing].map(|path| {
            let size = sizes.iter().find(|(name, _)| *name == path).unwrap().1;
            let bytes = vec![path.as_bytes()[1]; size];
            put(&hash_file, &bytes);
            let sha1 = lyceris::util::hash::calculate_sha1(&hash_file).unwrap();
            json!({
                "path": format!("mods/{}.jar", &path[1..]), "downloads": [fixture.url(path).unwrap()],
                "fileSize":size, "hashes":{"sha1":sha1,"sha512":format!("{:x}", Sha512::digest(bytes))}
            })
        });
        let manifest = serde_json::to_vec(&json!({
            "formatVersion":1,"game":"minecraft","versionId":version,"name":"Fixture",
            "files":files,"dependencies":{"minecraft":MINECRAFT,"forge":LOADER}
        }))
        .unwrap();
        fs::write(
            &zip,
            archive(&[
                ("modrinth.index.json", &manifest),
                ("overrides/config/stable.bin", &override_bytes),
            ]),
        )
        .unwrap();
        let mut result = measure(&fixture.root, version, &zip).await;
        let requests = std::mem::take(&mut *server.requests.lock().unwrap());
        let downloaded: usize = requests
            .iter()
            .map(|request| {
                let path = request.split(' ').nth(1).unwrap();
                sizes.iter().find(|(name, _)| *name == path).unwrap().1
            })
            .sum();
        assert_eq!(downloaded, if version == "1" { 10 * MIB } else { 2 * MIB });
        result["operation"] = json!(if version == "1" {
            "initial_install"
        } else {
            "incremental_update"
        });
        result["downloadedHttpPayloadBytes"] = json!(downloaded);
        results.push(result);
    }
    println!("SAFE_UPDATE_BENCHMARK {}", json!(results));
}
