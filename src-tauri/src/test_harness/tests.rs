use super::*;
use crate::{repair_minecraft_with, launcher, Modpack, UserSettings};
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    io::{BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

const INSTALL_ID: &str = "offline-pack";
const LOADER: &str = "47.4.0";
const MINECRAFT: &str = "1.20.1";
const DEADLINE: Duration = Duration::from_secs(8);
const SPACE: u64 = launcher::MIN_FREE_DISK_BYTES;

#[cfg(windows)]
mod benchmark;

#[cfg(windows)]
#[test]
#[ignore = "opt-in Windows benchmark on synthetic archives; never runs in the regular suite"]
fn harness_update_benchmark() {
    child("benchmark");
}

fn settings() -> UserSettings {
    serde_json::from_value(json!({"username":"Fixture","allocatedRam":4096,"authMethod":"offline"}))
        .unwrap()
}

fn pack(id: &str, version: &str, url: &str) -> Modpack {
    serde_json::from_value(json!({
        "id":id,"name":"Fixture","description":"","version":version,"minecraftVersion":MINECRAFT,
        "modloader":"forge","modloaderVersion":LOADER,"urlModpackZip":url
    }))
    .unwrap()
}

async fn install(
    id: &str,
    version: &str,
    url: &str,
    reset: bool,
) -> Result<Vec<serde_json::Value>> {
    tokio::time::timeout(
        DEADLINE,
        launcher::install_modpack_cancellable(
            pack(id, version, url),
            settings(),
            |_, _, _| {},
            reset,
            std::future::ready(()),
        ),
    )
    .await?
}

fn put(path: &Path, contents: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn seed_instance(root: &Path, id: &str) -> PathBuf {
    let path = root.join("instances").join(id);
    for (name, data) in [
        ("saves/fixture/level.dat", b"synthetic world".as_slice()),
        ("mods/player.jar", b"synthetic mod"),
        ("options.txt", b"synthetic settings"),
    ] {
        put(&path.join(name), data);
    }
    let metadata = json!({
        "id":id,"name":"Fixture","version":"1","installedAt":"",
        "minecraftVersion":MINECRAFT,"modloader":"forge","modloaderVersion":LOADER
    });
    put(
        &path.join("instance.json"),
        &serde_json::to_vec(&metadata).unwrap(),
    );
    path
}

/// A signed, empty file list: what `seed_instance` put in mods/ is known to be the player's.
/// Without any list an update is refused, which `matrix-untrusted` covers.
fn sign_empty_inventory(live: &Path) {
    let mut seeded: serde_json::Value = serde_json::from_slice(&fs::read(live.join("instance.json")).unwrap()).unwrap();
    seeded["integrity"] = json!({"file_hashes":{},"version":2,
        "signature":crate::modpack::integrity::sign_hashes(&Default::default()).unwrap()});
    put(&live.join("instance.json"), &serde_json::to_vec(&seeded).unwrap());
}

fn snapshots(path: &Path) -> BTreeMap<PathBuf, String> {
    walkdir::WalkDir::new(path)
        .into_iter()
        .map(Result::unwrap)
        .filter(|item| item.file_type().is_file())
        .map(|item| {
            (
                item.path().strip_prefix(path).unwrap().to_owned(),
                crate::modpack::integrity::hash_file(&item.into_path()).unwrap(),
            )
        })
        .collect()
}

fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (path, body) in entries {
        zip.start_file(*path, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(body).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

struct Server {
    address: SocketAddr,
    requests: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    fn new(respond: impl Fn(&str) -> (String, Vec<u8>) + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let worker = std::thread::spawn({
            let requests = requests.clone();
            let stop = stop.clone();
            let respond = Arc::new(respond);
            move || {
                let mut connections = Vec::new();
                while !stop.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((socket, _)) => {
                            let requests = requests.clone();
                            let respond = respond.clone();
                            connections.push(std::thread::spawn(move || {
                                Self::respond(socket, &requests, &*respond);
                            }));
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::park_timeout(Duration::from_millis(5))
                        }
                        Err(error) => panic!("Fixture listener stopped: {error}"),
                    }
                }
                for connection in connections {
                    connection.join().unwrap();
                }
            }
        });
        Self {
            address,
            requests,
            stop,
            worker: Some(worker),
        }
    }

    fn respond(
        socket: TcpStream,
        requests: &Mutex<Vec<String>>,
        respond: &impl Fn(&str) -> (String, Vec<u8>),
    ) {
        // Windows accepted sockets can inherit the listener's nonblocking mode.
        // Make header reads honor their blocking I/O deadline on every platform.
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        socket
            .set_write_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut socket = BufReader::new(socket);
        for _ in 0..64 {
            let mut bytes = Vec::new();
            for byte in socket.by_ref().bytes().take(16384) {
                let Ok(byte) = byte else { return };
                bytes.push(byte);
                if bytes.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            if !bytes.ends_with(b"\r\n\r\n") {
                return;
            }
            let incoming = String::from_utf8_lossy(&bytes);
            let line = incoming.lines().next().unwrap_or("");
            requests.lock().unwrap().push(line.to_owned());
            let (response, body) = respond(line);
            let mut frame = format!(
                "HTTP/1.1 {response}\r\nContent-Length: {}\r\n\r\n",
                body.len()
            )
            .into_bytes();
            frame.extend(body);
            if socket.get_mut().write_all(&frame).is_err() {
                return;
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let worker = self.worker.take().unwrap();
        worker.thread().unpark();
        let _ = worker.join();
    }
}

fn child(case: &str) {
    child_within(case, Duration::from_secs(25));
}

fn child_within(case: &str, limit: Duration) {
    let root = tempfile::Builder::new()
        .prefix("lk-harness-")
        .tempdir()
        .unwrap();
    let nonce = root.path().file_name().unwrap().to_str().unwrap();
    fs::write(
        root.path().join(".lk-test-owner"),
        format!("{MARKER}:{nonce}"),
    )
    .unwrap();
    let mut process = Command::new(std::env::current_exe().unwrap());
    process
        .args([
            "--exact",
            "test_harness::tests::harness_child",
            "--ignored",
            "--nocapture",
        ])
        .env_clear()
        .env("LK_HARNESS_ROOT", root.path())
        .env(MODE, nonce)
        .env("LK_HARNESS_CASE", case)
        .stdin(Stdio::null());
    for key in ["SystemRoot", "WINDIR", "TEMP", "TMP", "TMPDIR", "PATH", "LK_TEST_PACKS"] {
        if let Some(value) = std::env::var_os(key) {
            process.env(key, value);
        }
    }
    let mut process = process.spawn().unwrap();
    let started = std::time::Instant::now();
    loop {
        if let Some(status) = process.try_wait().unwrap() {
            assert!(
                status.success(),
                "Fixture subprocess {case} failed: {status}"
            );
            break;
        }
        if started.elapsed() > limit {
            process.kill().unwrap();
            let _ = process.wait();
            panic!("Fixture subprocess timed out: {case}");
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[test]
fn harness_disk_gate() {
    assert!(launcher::check_disk_capacity(None).is_ok());
    for case in ["below", "equal", "above", "missing-space"] {
        child(case);
    }
}

#[test]
fn harness_repair() {
    child("repair");
}

#[test]
fn harness_imports() {
    child("imports");
    child("modrinth-delta");
    child("write-permission");
    child("write-space");
    child("corrupt");
}

#[test]
fn harness_incomplete_zip_keeps_live_instance() {
    child("incomplete-zip");
}

#[test]
fn harness_duplicate_zip_keeps_live_instance() {
    child("duplicate-zip");
}

#[test]
fn harness_modified_managed_file() {
    child("modified-managed-file");
}

#[test]
fn harness_safe_update_constraints() {
    for case in [
        "required-mod",
        "optional-mod",
        "operation-space",
        "curseforge-required-manual",
        "curseforge-optional-manual",
    ] {
        child(case);
    }
}

#[test]
fn harness_network_and_scope() {
    child("uninitialized");
    child("network");
    for case in ["http-403", "http-404", "http-429", "http-500"] {
        child(case);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "child entry invoked only with the process-owned synthetic fixture"]
async fn harness_child() {
    let case = std::env::var("LK_HARNESS_CASE").expect("Use the owning harness test");
    if case == "uninitialized" {
        assert!(tokio::spawn(async { crate::paths::launcher_root() })
            .await
            .unwrap()
            .is_err());
        assert!(tokio::task::spawn_blocking(crate::paths::default_root)
            .await
            .unwrap()
            .is_err());
        let error =
            crate::utils::downloader::download_file("http://127.0.0.1:9", Path::new("unused-part"))
                .await
                .unwrap_err();
        assert!(error.to_string().contains("not initialized"));
        return;
    }
    if case == "network" {
        network().await;
        return;
    }
    #[cfg(windows)]
    if case == "benchmark" {
        benchmark::run().await;
        return;
    }
    if let Some(status) = case.strip_prefix("http-") {
        network_status(status).await;
        return;
    }
    if matches!(case.as_str(), "modrinth-delta" | "modified-managed-file") {
        modrinth_delta(case == "modified-managed-file").await;
        return;
    }
    if matches!(
        case.as_str(),
        "required-mod" | "optional-mod" | "operation-space"
    ) {
        safe_update_constraints(&case).await;
        return;
    }
    if matches!(
        case.as_str(),
        "curseforge-required-manual" | "curseforge-optional-manual"
    ) {
        curseforge_manual_case(case == "curseforge-required-manual").await;
        return;
    }
    if case.starts_with("matrix-") {
        package_matrix::run(&case).await;
        return;
    }
    let zip = if case == "incomplete-zip" {
        let mut zip = archive(&[("mods/fixture.jar", b"synthetic payload"), ("mods/broken.jar", b"broken")]);
        crate::modpack::extraction::invalidate_second_local_header(&mut zip);
        zip
    } else if case == "duplicate-zip" {
        let first = "mods/first.jar";
        let other = "mods/other.jar";
        let mut zip = archive(&[(first, b"first"), (other, b"second")]);
        // The writer rejects duplicate names, so give the two synthetic entries equal names.
        let mut offset = 0;
        while let Some(index) = zip[offset..].windows(other.len()).position(|name| name == other.as_bytes()) {
            let start = offset + index;
            offset = start + other.len();
            zip[start..offset].copy_from_slice(first.as_bytes());
        }
        let directory = zip::ZipArchive::new(std::io::Cursor::new(&zip)).unwrap();
        assert!(directory.has_duplicate_names());
        zip
    } else {
        archive(&[("mods/fixture.jar", b"synthetic payload")])
    };
    let server = Server::new(move |_| ("200 OK".into(), zip.clone()));
    let space = match case.as_str() {
        "below" => Some(SPACE - 1),
        "above" => Some(SPACE + 1),
        "missing-space" => None,
        _ => Some(SPACE),
    };
    let fixture = initialize(Some(server.address.port()), space).unwrap();
    let root = &fixture.root;
    seed_minecraft(root);
    match case.as_str() {
        "repair" => repair(root).await,
        "imports" => imports(root).await,
        "write-space" | "write-permission" => {
            let live = seed_instance(root, INSTALL_ID);
            let before = snapshots(&live);
            let error = install(INSTALL_ID, "2", &fixture.url("/pack").unwrap(), false)
                .await
                .unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("Injected fixture extraction write failure"),
                "{error:#}"
            );
            assert_eq!(snapshots(&live), before);
            assert_eq!(*server.requests.lock().unwrap(), ["GET /pack HTTP/1.1"]);
            assert_eq!(
                fs::read_dir(root.join("temp/operations")).unwrap().count(),
                0
            );
            assert!(launcher::InstallGuard::acquire(INSTALL_ID).is_ok());
        }
        "incomplete-zip" | "duplicate-zip" => {
            let live = seed_instance(root, INSTALL_ID);
            let before = snapshots(&live);
            let error = install(INSTALL_ID, "2", &fixture.url("/pack").unwrap(), false)
                .await
                .unwrap_err();
            let expected = if case == "duplicate-zip" {
                "Duplicate file names in ZIP archive"
            } else {
                "Cannot read ZIP entry 1"
            };
            assert!(error.to_string().contains(expected), "{error:#}");
            assert_eq!(snapshots(&live), before);
            assert!(launcher::InstallGuard::acquire(INSTALL_ID).is_ok());
        }
        "corrupt" => {
            let live = seed_instance(root, INSTALL_ID);
            let before = snapshots(&live);
            let mut corrupted = pack(INSTALL_ID, "2", &fixture.url("/pack").unwrap());
            corrupted.file_sha256 = Some("0".repeat(64));
            let error = tokio::time::timeout(
                DEADLINE,
                launcher::install_modpack_cancellable(corrupted, settings(), |_, _, _| {}, false, std::future::ready(())),
            )
            .await
            .unwrap()
            .unwrap_err();
            assert!(error.to_string().contains("SHA256 mismatch"), "{error:#}");
            assert_eq!(snapshots(&live), before);
            assert_eq!(*server.requests.lock().unwrap(), ["GET /pack HTTP/1.1"; 3]);
            assert_eq!(
                fs::read_dir(root.join("temp/operations")).unwrap().count(),
                0
            );
        }
        "below" | "missing-space" => {
            let live = seed_instance(root, INSTALL_ID);
            let before = snapshots(&live);
            for id in [INSTALL_ID, "new-pack"] {
                let error = install(id, "2", &fixture.url("/pack").unwrap(), false)
                    .await
                    .unwrap_err();
                let expected = if case == "below" {
                    "Not enough disk space"
                } else {
                    "free-space fixture is missing"
                };
                assert!(error.to_string().contains(expected), "{error:#}");
                assert!(launcher::InstallGuard::acquire(id).is_ok());
            }
            assert_eq!(snapshots(&live), before);
            assert!(!root.join("instances/new-pack").exists());
            assert!(!root.join("temp/operations").exists());
            assert!(server.requests.lock().unwrap().is_empty());
        }
        "equal" | "above" => {
            assert!(
                install(INSTALL_ID, "1", &fixture.url("/pack").unwrap(), false)
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(
                fs::read(root.join("instances/offline-pack/mods/fixture.jar")).unwrap(),
                b"synthetic payload"
            );
            assert_eq!(*server.requests.lock().unwrap(), ["GET /pack HTTP/1.1"]);
        }
        _ => panic!("Unknown fixture case"),
    }
}

fn seed_minecraft(root: &Path) {
    let version = root.join("meta/versions").join(MINECRAFT);
    put(&version.join(format!("{MINECRAFT}.jar")), b"synthetic");
    put(&version.join(format!("{MINECRAFT}.json")), b"{}");
    put(
        &version.join(format!(".loader_installed_forge_{LOADER}")),
        b"",
    );
}

async fn modrinth_delta(modified: bool) {
    use sha2::{Digest, Sha512};
    let server = Server::new(|line| match line.split(' ').nth(1) {
        Some("/same") => ("200 OK".into(), b"identical".to_vec()),
        Some("/old") => ("200 OK".into(), b"obsolete".to_vec()),
        Some("/new") => ("200 OK".into(), b"replacement".to_vec()),
        _ => ("404 Not Found".into(), Vec::new()),
    });
    let fixture = initialize(Some(server.address.port()), Some(SPACE)).unwrap();
    seed_minecraft(&fixture.root);
    let zip = fixture.root.join("delta.mrpack");
    let hash_file = fixture.root.join("hash-input");
    let live = fixture.root.join("instances").join(INSTALL_ID);
    for (version, file, body) in [
        ("1", "old", b"obsolete".as_slice()),
        ("2", "new", b"replacement"),
    ] {
        let files = [("same", b"identical".as_slice()), (file, body)].map(|(name, bytes)| {
            put(&hash_file, bytes);
            let sha1 = lyceris::util::hash::calculate_sha1(&hash_file).unwrap();
            json!({
                "path": format!("mods/{name}.jar"), "downloads":[fixture.url(&format!("/{name}")).unwrap()],
                "fileSize":bytes.len(),"hashes":{"sha1":sha1,"sha512":format!("{:x}", Sha512::digest(bytes))}
            })
        });
        let manifest = serde_json::to_vec(&json!({
            "formatVersion":1,"game":"minecraft","versionId":version,"name":"Fixture",
            "files":files,"dependencies":{"minecraft":MINECRAFT,"forge":LOADER}
        }))
        .unwrap();
        let configuration = if version == "1" {
            b"old configuration".as_slice()
        } else {
            b"new configuration"
        };
        fs::write(
            &zip,
            archive(&[
                ("modrinth.index.json", &manifest),
                ("overrides/config/player.cfg", configuration),
            ]),
        )
        .unwrap();
        assert!(install(INSTALL_ID, version, zip.to_str().unwrap(), false)
            .await
            .unwrap()
            .is_empty());
        if version == "1" {
            if modified {
                put(&live.join("mods/old.jar"), b"player modification");
                put(&live.join("config/player.cfg"), b"local configuration");
            }
            crate::update_instance_ram_settings(INSTALL_ID.into(), "custom".into(), Some(4096))
                .await
                .unwrap();
            crate::update_instance_jvm_settings(INSTALL_ID.into(), Some("balanced".into()))
                .await
                .unwrap();
            let settings = crate::filesystem::get_instance_metadata(INSTALL_ID)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(settings.ram_allocation.as_deref(), Some("custom"));
            assert_eq!(settings.custom_ram, Some(4096));
            put(
                &live.join("saves/world/level.dat"),
                b"synthetic player world",
            );
        }
    }
    {
        let requests = server.requests.lock().unwrap();
        assert_eq!(requests.len(), 3);
        assert_eq!(
            requests
                .iter()
                .filter(|line| line.starts_with("GET /same "))
                .count(),
            1
        );
        assert_eq!(requests.last().unwrap(), "GET /new HTTP/1.1");
    }
    if modified {
        assert_eq!(
            fs::read(live.join("mods/old.jar")).expect("locally modified managed file was removed"),
            b"player modification"
        );
        assert_eq!(
            fs::read(live.join("config/player.cfg")).unwrap(),
            b"local configuration"
        );
    } else {
        assert!(!live.join("mods/old.jar").exists());
        assert_eq!(
            fs::read(live.join("config/player.cfg")).unwrap(),
            b"new configuration"
        );
    }
    assert_eq!(fs::read(live.join("mods/new.jar")).unwrap(), b"replacement");
    assert_eq!(
        fs::read(live.join("saves/world/level.dat")).unwrap(),
        b"synthetic player world"
    );
    let meta = crate::filesystem::get_instance_metadata(INSTALL_ID)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(meta.jvm_profile.as_deref(), Some("balanced"));
    assert_eq!(meta.ram_allocation.as_deref(), Some("custom"));
    assert_eq!(meta.custom_ram, Some(4096));
}

async fn safe_update_constraints(case: &str) {
    let server = Server::new(|_| ("404 Not Found".into(), Vec::new()));
    let fixture = initialize(Some(server.address.port()), Some(SPACE)).unwrap();
    seed_minecraft(&fixture.root);
    let live = seed_instance(&fixture.root, INSTALL_ID);
    sign_empty_inventory(&live);
    let before = snapshots(&live);
    let zip = fixture.root.join("constraints.mrpack");
    let file_size = if case == "operation-space" {
        SPACE + 1
    } else {
        42
    };
    let requirement = if case == "optional-mod" {
        "optional"
    } else {
        "required"
    };
    let manifest = serde_json::to_vec(&json!({
        "formatVersion":1,"game":"minecraft","versionId":"2","name":"Fixture",
        "files":[{
            "path":"mods/target.jar","downloads":[fixture.url("/missing").unwrap()],
            "fileSize":file_size,"hashes":{"sha1":"missing","sha512":"missing"},
            "env":{"client":requirement}
        }],"dependencies":{"minecraft":MINECRAFT,"forge":LOADER}
    }))
    .unwrap();
    fs::write(
        &zip,
        archive(&[
            ("modrinth.index.json", &manifest),
            ("overrides/config/update.cfg", b"new configuration"),
        ]),
    )
    .unwrap();
    let result = install(INSTALL_ID, "2", zip.to_str().unwrap(), false).await;
    match case {
        "optional-mod" => {
            let pending = result.unwrap();
            assert_eq!(pending.len(), 1);
            assert_eq!(pending[0]["path"], "mods/target.jar");
            let metadata = crate::filesystem::get_instance_metadata(INSTALL_ID)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(metadata.version, "2");
            assert!(live.join("mods/player.jar").is_file());
            assert!(!live.join("mods/target.jar").exists());
        }
        "operation-space" => {
            assert!(result
                .unwrap_err()
                .to_string()
                .contains("INSTANCE_OPERATION_DISK_SPACE"));
            assert!(server.requests.lock().unwrap().is_empty());
            assert_eq!(before, snapshots(&live));
        }
        _ => {
            assert!(result
                .unwrap_err()
                .to_string()
                .contains("INSTANCE_REQUIRED_FILE_MISSING"));
            assert_eq!(before, snapshots(&live));
            assert!(launcher::InstallGuard::acquire(INSTALL_ID).is_ok());
        }
    }
}

async fn curseforge_manual_case(required: bool) {
    let server = Server::new(move |_| {
        (
            "200 OK\r\nConnection: close".into(),
            serde_json::to_vec(&json!({"data":[{"id":11,"fileName":"manual.jar","hashes":[]}]}))
                .unwrap(),
        )
    });
    let fixture = initialize(Some(server.address.port()), Some(SPACE)).unwrap();
    seed_minecraft(&fixture.root);
    let live = seed_instance(&fixture.root, INSTALL_ID);
    sign_empty_inventory(&live);
    let before = snapshots(&live);
    let zip = fixture.root.join("manual.zip");
    let manifest = serde_json::to_vec(&json!({
        "manifestType":"minecraftModpack","manifestVersion":1,"name":"Fixture","version":"2",
        "minecraft":{"version":MINECRAFT,"modLoaders":[{"id":format!("forge-{LOADER}"),"primary":true}]},
        "files":[{"projectID":10,"fileID":11,"required":required}],"overrides":"overrides"
    })).unwrap();
    fs::write(&zip, archive(&[("manifest.json", &manifest)])).unwrap();
    let result = install(INSTALL_ID, "2", zip.to_str().unwrap(), false).await;
    assert_eq!(
        *server.requests.lock().unwrap(),
        ["POST /curseforge HTTP/1.1"]
    );
    if required {
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("INSTANCE_REQUIRED_FILE_MISSING"));
        assert_eq!(before, snapshots(&live));
    } else {
        let pending = result.unwrap();
        assert_eq!(pending[0]["fileId"], 11);
        assert_eq!(
            fs::read_to_string(live.join("pending_manual_mods.json")).unwrap(),
            "[11]"
        );
        assert!(live.join("mods/player.jar").is_file());
    }
}

async fn network() {
    let sentinel = Server::new(|_| ("200 OK".into(), b"must not arrive".to_vec()));
    let sentinel_url = format!("http://{}/sentinel", sentinel.address);
    let redirect = sentinel_url.clone();
    let server = Server::new(move |_| (format!("302 Found\r\nLocation: {redirect}"), Vec::new()));
    let fixture = initialize(Some(server.address.port()), None).unwrap();
    let dest = fixture.root.join("file");
    let download = crate::utils::downloader::download_file;
    assert!(download(&sentinel_url, &dest).await.is_err());
    assert!(download(&fixture.url("/redirect").unwrap(), &dest)
        .await
        .is_err());
    assert!(sentinel.requests.lock().unwrap().is_empty());
    assert_eq!(
        *server.requests.lock().unwrap(),
        ["GET /redirect HTTP/1.1"; 4]
    );
    assert!(!dest.exists());
    assert!(!crate::utils::downloader::part_path_for(&dest).exists());
}

async fn network_status(status: &str) {
    let response = format!("{status} Fixture\r\nRetry-After: 0");
    let server = Server::new(move |_| (response.clone(), Vec::new()));
    let fixture = initialize(Some(server.address.port()), None).unwrap();
    let dest = fixture.root.join("file");
    let error = crate::utils::downloader::download_file(&fixture.url("/status").unwrap(), &dest)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains(&format!("HTTP {status}")), "{error}");
    assert_eq!(
        *server.requests.lock().unwrap(),
        vec!["GET /status HTTP/1.1"; if matches!(status, "403" | "404") { 1 } else { 4 }],
        "HTTP {status}"
    );
    assert!(!dest.exists());
    assert!(!crate::utils::downloader::part_path_for(&dest).exists());
}

async fn imports(root: &Path) {
    let cf = json!({
        "manifestType":"minecraftModpack","manifestVersion":1,"name":"Fixture","version":"1",
        "minecraft":{"version":MINECRAFT,"modLoaders":[{"id":format!("forge-{LOADER}"),"primary":true}]},
        "files":[],"overrides":"overrides"
    });
    let mr = json!({
        "formatVersion":1,"game":"minecraft","versionId":"fixture","name":"Fixture",
        "files":[],"dependencies":{"minecraft":MINECRAFT,"forge":LOADER}
    });
    for (id, name, manifest) in [
        ("curseforge-fixture", "manifest.json", cf),
        ("modrinth-fixture", "modrinth.index.json", mr),
    ] {
        let zip = root.join(format!("{id}.zip"));
        let live = root.join("instances").join(id);
        let manifest = serde_json::to_vec(&manifest).unwrap();
        for version in ["1", "2"] {
            fs::write(
                &zip,
                archive(&[
                    (name, &manifest),
                    ("overrides/mods/managed.jar", version.as_bytes()),
                ]),
            )
            .unwrap();
            assert!(install(id, version, zip.to_str().unwrap(), false)
                .await
                .unwrap()
                .is_empty());
            assert_eq!(
                fs::read(live.join("mods/managed.jar")).unwrap(),
                version.as_bytes()
            );
            if version == "1" {
                put(&live.join("mods/personal.jar"), b"personal");
                put(&live.join("saves/fixture/level.dat"), b"world");
                put(&live.join("options.txt"), b"options");
            }
        }
        assert_eq!(
            fs::read(live.join("mods/personal.jar")).unwrap(),
            b"personal"
        );
        let before = snapshots(&live);
        fs::write(&zip, archive(&[(name, b"not JSON")])).unwrap();
        assert!(install(id, "invalid", zip.to_str().unwrap(), false)
            .await
            .is_err());
        assert_eq!(snapshots(&live), before);
        fs::write(
            &zip,
            archive(&[(name, &manifest), ("overrides/mods/managed.jar", b"reset")]),
        )
        .unwrap();
        assert!(install(id, "3", zip.to_str().unwrap(), true)
            .await
            .unwrap()
            .is_empty());
        assert_eq!(fs::read(live.join("mods/managed.jar")).unwrap(), b"reset");
        assert_eq!(fs::read(live.join("mods/personal.jar")).unwrap(), b"personal");
        assert_eq!(
            fs::read(live.join("saves/fixture/level.dat")).unwrap(),
            b"world"
        );
        assert_eq!(fs::read(live.join("options.txt")).unwrap(), b"options");
    }
}

async fn repair(root: &Path) {
    let a = seed_instance(root, "first");
    let b = seed_instance(root, "second");
    let original = snapshots(&root.join("instances"));
    let meta = root.join("meta");
    let original_meta = snapshots(&meta);
    let (notify, entered) = tokio::sync::oneshot::channel();
    let (resume, pause) = tokio::sync::oneshot::channel();
    let (did_notify, mut events) = tokio::sync::mpsc::unbounded_channel();
    let first = tokio::spawn(repair_minecraft_with(
        "first".into(),
        settings(),
        move |message, _, _| did_notify.send(message).unwrap(),
        move |pack, _, path, progress| async move {
            assert_eq!(
                (
                    pack.minecraft_version.as_str(),
                    pack.modloader.as_str(),
                    pack.modloader_version.as_str()
                ),
                (MINECRAFT, "forge", LOADER)
            );
            assert_eq!(path, a);
            let fixture = active()?.unwrap();
            let meta = crate::meta::MetaDirectories::init().await?.meta_dir;
            fixture.contains(&meta)?;
            write_repair_marker(&meta, "first");
            progress("synthetic progress".into(), 50.0, "repairing".into());
            notify.send(()).unwrap();
            tokio::time::timeout(DEADLINE, pause).await??;
            Err::<(), _>(anyhow::anyhow!("fixture repair error"))
        },
    ));
    tokio::time::timeout(DEADLINE, entered)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(events.recv().await.unwrap(), "synthetic progress");
    let failed = repair_minecraft_with::<_, _, _, ()>(
        "first".into(),
        settings(),
        |_, _, _| {},
        |_, _, _, _| async { panic!("installer called while instance is busy") },
    )
    .await;
    assert_eq!(failed.unwrap_err(), "INSTALL_IN_PROGRESS");
    assert!(crate::filesystem::get_instance_metadata("second")
        .await
        .unwrap()
        .is_some());
    let (called, next) = tokio::sync::oneshot::channel();
    let second = repair_minecraft_with(
        "second".into(),
        settings(),
        |_, _, _| {},
        move |_, _, path, _| async move {
            assert_eq!(path, b);
            let meta = crate::meta::MetaDirectories::init().await?.meta_dir;
            active()?.unwrap().contains(&meta)?;
            write_repair_marker(&meta, "second");
            called.send(()).unwrap();
            Ok(())
        },
    );
    tokio::pin!(second);
    // Poll until the future reaches its first suspension. Metadata reads
    // are synchronous; the first await that can suspend is the shared lock.
    assert!(futures::poll!(&mut second).is_pending());
    assert_eq!(
        launcher::InstallGuard::acquire("second")
            .err()
            .expect("waiting repair owns the second instance guard")
            .to_string(),
        "INSTALL_IN_PROGRESS"
    );
    assert!(!meta.join("repair-second").exists());
    resume.send(()).unwrap();
    let error = tokio::time::timeout(DEADLINE, first)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(error, "Failed to repair Minecraft: fixture repair error");
    tokio::time::timeout(DEADLINE, second)
        .await
        .unwrap()
        .unwrap();
    assert!(next.await.is_ok());
    for id in ["missing", "first", "second"] {
        let result = repair_minecraft_with(
            id.into(),
            settings(),
            |_, _, _| {},
            move |_, _, _, _| async move {
                assert_ne!(id, "missing");
                Ok(())
            },
        )
        .await;
        assert_eq!(result.is_err(), id == "missing");
    }
    assert_eq!(snapshots(&root.join("instances")), original);
    put(
        &root.join("instances/invalid/instance.json"),
        b"[not metadata]",
    );
    let invalid = repair_minecraft_with::<_, _, _, ()>(
        "invalid".into(),
        settings(),
        |_, _, _| {},
        |_, _, _, _| async { panic!("installer called with invalid metadata") },
    )
    .await;
    assert!(invalid.is_err());
    let mut after = snapshots(&meta);
    assert!(after.remove(Path::new("repair-first")).is_some());
    assert!(after.remove(Path::new("repair-second")).is_some());
    assert_eq!(after, original_meta);
}

fn write_repair_marker(meta: &Path, id: &str) {
    fs::write(meta.join(format!("repair-{id}")), b"synthetic shared write").unwrap();
}

mod package_matrix;
