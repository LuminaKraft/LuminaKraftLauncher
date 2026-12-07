//! Install and update matrix: CurseForge references, private mods shipped inside the ZIP,
//! player files and defective packages.
use super::*;
use std::sync::OnceLock;

/// File ids the proxy fixture knows at this moment (it cannot see the request body)
type Known = Arc<Mutex<Vec<i64>>>;

#[test]
fn harness_private_mods_plain_zip() {
    child("matrix-private-plain");
}
#[test]
fn harness_private_mods_in_overrides() {
    child("matrix-private-overrides");
}
#[test]
fn harness_private_mods_official_pack() {
    child("matrix-private-official");
}
#[test]
fn harness_curseforge_and_hybrid() {
    child("matrix-hybrid");
}
#[test]
fn harness_defective_packages_keep_the_instance() {
    child("matrix-defective");
}

#[test]
fn harness_letter_case_changes() {
    child_within("matrix-case", Duration::from_secs(90));
}
#[test]
fn harness_already_affected_instances() {
    child_within("matrix-affected", Duration::from_secs(60));
}
#[test]
fn harness_untrusted_inventory() {
    child_within("matrix-untrusted", Duration::from_secs(90));
}
#[test]
fn harness_repair_that_cannot_restore() {
    child_within("matrix-repair", Duration::from_secs(60));
}

#[test]
fn harness_modrinth_optional() {
    child("matrix-modrinth-optional");
}

/// Opt-in: `LK_TEST_PACKS` points to the packs made by `audit-egm/make-test-packs.py`
#[test]
#[ignore = "needs locally generated packs with the real mods; never runs in the regular suite"]
fn real_packs() {
    child_within("matrix-real-personal", Duration::from_secs(600));
    child_within("matrix-real-official", Duration::from_secs(600));
}

/// Instance path -> SHA-256 of what a pack ships
fn shipped(zip: &Path) -> BTreeMap<String, String> {
    let mut archive = zip::ZipArchive::new(fs::File::open(zip).unwrap()).unwrap();
    let mut files = BTreeMap::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let Some(path) = entry.name().ok().and_then(|name| name.strip_prefix("overrides/").map(str::to_owned)) else {
            continue;
        };
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        files.insert(path.to_lowercase(), hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&bytes)));
    }
    files
}

/// Instance path -> SHA-256 of what is installed in the pack's folders
fn present(live: &Path) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    for folder in ["mods", "config", "resourcepacks", "shaderpacks"] {
        for entry in walkdir::WalkDir::new(live.join(folder)).into_iter().filter_map(|entry| entry.ok()) {
            if entry.file_type().is_file() {
                let path = entry.path().strip_prefix(live).unwrap().to_string_lossy().replace('\\', "/");
                let hash = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(fs::read(entry.path()).unwrap()));
                assert!(files.insert(path.to_lowercase(), hash).is_none(), "duplicate {path}");
            }
        }
    }
    files
}

async fn real(known: &Known, root: &Path, official: bool) {
    let packs = PathBuf::from(std::env::var_os("LK_TEST_PACKS").expect("LK_TEST_PACKS"));
    let live = root.join("instances").join(INSTALL_ID);
    let install = |version: &str, bytes: Vec<u8>| {
        let zip = root.join(format!("v{version}.zip"));
        fs::write(&zip, bytes).unwrap();
        let mut modpack = pack(INSTALL_ID, version, zip.to_str().unwrap());
        if official {
            modpack.category = Some("official".into());
            modpack.allow_custom_mods = Some(false);
            modpack.allow_custom_resourcepacks = Some(false);
        }
        launcher::install_modpack_cancellable(modpack, settings(), |_, _, _| {}, false, std::future::ready(()))
    };
    let read = |name: &str| fs::read(packs.join(name)).unwrap();
    // Official packs with custom mods disabled do not accept player mods
    let personal: &[(&str, &[u8])] = if official { &[] } else { &[("mods/personal.jar", b"mine")] };
    let check = |name: &str| {
        let mut wanted = shipped(&packs.join(name));
        for (path, body) in personal {
            wanted.insert(path.to_string(), hex::encode(<sha2::Sha256 as sha2::Digest>::digest(body)));
        }
        let found = present(&live);
        let differs: Vec<_> = wanted.keys().chain(found.keys()).filter(|path| wanted.get(*path) != found.get(*path)).collect();
        assert!(differs.is_empty(), "{name}: {differs:?}");
        let mods = found.keys().filter(|path| path.starts_with("mods/")).count();
        println!("REAL official={official} {name}: {} files match, {mods} in mods/", found.len());
    };

    install("1", read("v1-base.zip")).await.unwrap();
    for (path, body) in personal {
        put(&live.join(path), body);
    }
    check("v1-base.zip");
    install("2", read("v2-cambios.zip")).await.unwrap();
    check("v2-cambios.zip");
    install("3", read("v3-mayusculas-y-retirada.zip")).await.unwrap();
    check("v3-mayusculas-y-retirada.zip");

    // Failed updates, each of which would otherwise retire files
    let before = snapshots(&live);
    let mut truncated = read("v1-base.zip");
    truncated.truncate(truncated.len() / 2);
    *known.lock().unwrap() = vec![50];
    let broken = manifest(json!([{"projectID":5,"fileID":50,"required":true}]), "overrides");
    for (name, bytes) in [
        ("defective layout", read("v4-DEFECTUOSO.zip")),
        ("truncated ZIP", truncated),
        ("required download fails", archive(&[("manifest.json", &broken)])),
    ] {
        let error = install("4", bytes).await.err().unwrap_or_else(|| panic!("{name} was accepted"));
        assert_eq!(before, snapshots(&live), "{name} changed the instance");
        println!("REAL official={official} {name}: rejected, instance unchanged ({error:#})");
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Plain,
    Overrides,
}

fn manifest(files: serde_json::Value, overrides: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "manifestType":"minecraftModpack","manifestVersion":1,"name":"Fixture","version":"1",
        "minecraft":{"version":MINECRAFT,"modLoaders":[{"id":format!("forge-{LOADER}"),"primary":true}]},
        "files":files,"overrides":overrides
    }))
    .unwrap()
}

/// A package holding `files` (instance paths) in the given format
fn package(format: Format, files: &[(&str, &[u8])]) -> Vec<u8> {
    if format == Format::Plain {
        return archive(files);
    }
    let index = manifest(json!([]), "overrides");
    let paths: Vec<String> = files.iter().map(|(path, _)| format!("overrides/{path}")).collect();
    let mut entries: Vec<(&str, &[u8])> = vec![("manifest.json", &index)];
    entries.extend(paths.iter().zip(files).map(|(path, (_, body))| (path.as_str(), *body)));
    archive(&entries)
}

async fn apply(root: &Path, version: &str, bytes: Vec<u8>, official: bool) -> Result<Vec<serde_json::Value>> {
    let zip = root.join(format!("v{version}.zip"));
    fs::write(&zip, bytes).unwrap();
    let mut modpack = pack(INSTALL_ID, version, zip.to_str().unwrap());
    if official {
        modpack.category = Some("official".into());
        modpack.allow_custom_mods = Some(false);
        modpack.allow_custom_resourcepacks = Some(false);
    }
    tokio::time::timeout(
        DEADLINE,
        launcher::install_modpack_cancellable(modpack, settings(), |_, _, _| {}, false, std::future::ready(())),
    )
    .await?
}

fn mods(live: &Path) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = fs::read_dir(live.join("mods"))
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (entry.file_name().into_string().unwrap(), fs::read_to_string(entry.path()).unwrap())
        })
        .collect();
    found.sort();
    found
}

fn expect(live: &Path, wanted: &[(&str, &str)]) {
    let mut wanted: Vec<(String, String)> = wanted.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    wanted.sort();
    assert_eq!(mods(live), wanted);
}

async fn private_lifecycle(root: &Path, format: Format, official: bool) {
    let live = root.join("instances").join(INSTALL_ID);
    // Official packs with custom mods disabled do not accept player mods
    let personal: &[(&str, &str)] = if official { &[] } else { &[("player.jar", "mine")] };
    let with = |pack: &[(&'static str, &'static str)]| [pack, personal].concat();
    macro_rules! release {
        ($version:literal, $files:expr) => {
            apply(root, $version, package(format, $files), official).await.unwrap()
        };
    }

    release!("1", &[("mods/LKCrates-1.jar", b"crates1"), ("mods/lkpiece.jar", b"piece1"),
        ("mods/lkvoice.jar", b"voice"), ("config/a.toml", b"1")]);
    for (name, body) in personal {
        put(&live.join("mods").join(name), body.as_bytes());
    }
    expect(&live, &with(&[("LKCrates-1.jar", "crates1"), ("lkpiece.jar", "piece1"), ("lkvoice.jar", "voice")]));

    // Same name new content, renamed JAR, new mod and an unchanged one
    release!("2", &[("mods/LKCrates-2.jar", b"crates2"), ("mods/lkpiece.jar", b"piece2"),
        ("mods/lkvoice.jar", b"voice"), ("mods/lknew.jar", b"new"), ("config/a.toml", b"1")]);
    expect(&live, &with(&[("LKCrates-2.jar", "crates2"), ("lkpiece.jar", "piece2"),
        ("lkvoice.jar", "voice"), ("lknew.jar", "new")]));

    // One retired on purpose
    release!("3", &[("mods/LKCrates-2.jar", b"crates2"), ("mods/lkpiece.jar", b"piece2"),
        ("mods/lkvoice.jar", b"voice"), ("config/a.toml", b"1")]);
    expect(&live, &with(&[("LKCrates-2.jar", "crates2"), ("lkpiece.jar", "piece2"), ("lkvoice.jar", "voice")]));

    // Only the letter case changes, with new content and then with the same content
    release!("4", &[("mods/lkcrates-2.jar", b"crates3"), ("mods/lkpiece.jar", b"piece2"),
        ("mods/LKVoice.jar", b"voice"), ("config/a.toml", b"1")]);
    let installed = mods(&live);
    assert_eq!(installed.len(), 3 + personal.len(), "{installed:?}");
    for (name, body) in [("lkcrates-2.jar", "crates3"), ("lkpiece.jar", "piece2"), ("lkvoice.jar", "voice")] {
        assert!(installed.iter().any(|(n, b)| n.eq_ignore_ascii_case(name) && b == body), "{name}: {installed:?}");
    }

    // Every managed mod retired: a configuration-only release is valid
    release!("5", &[("config/a.toml", b"2")]);
    expect(&live, personal);
    assert_eq!(fs::read(live.join("config/a.toml")).unwrap(), b"2");
}

async fn hybrid(server: &Server, known: &Known, root: &Path) {
    let live = root.join("instances").join(INSTALL_ID);
    let two = manifest(json!([{"projectID":1,"fileID":11,"required":true},{"projectID":2,"fileID":12,"required":true}]), "overrides");
    // CurseForge references only
    *known.lock().unwrap() = vec![11, 12];
    apply(root, "1", archive(&[("manifest.json", &two)]), false).await.unwrap();
    expect(&live, &[("cf11.jar", "body-11"), ("cf12.jar", "body-12")]);
    // The API stops answering for an optional file that is still referenced: nothing is lost
    let optional_12 = manifest(json!([{"projectID":1,"fileID":11,"required":true},{"projectID":2,"fileID":12,"required":false}]), "overrides");
    *known.lock().unwrap() = vec![11];
    let before = snapshots(&live);
    let error = apply(root, "2", archive(&[("manifest.json", &optional_12)]), false).await.unwrap_err();
    assert!(error.to_string().contains("INSTANCE_OPTIONAL_FILE_UNRESOLVED"), "{error}");
    assert_eq!(before, snapshots(&live));
    // Same when the API answers but the download of the new optional version fails
    let optional_50 = manifest(json!([{"projectID":1,"fileID":11,"required":true},{"projectID":2,"fileID":50,"required":false}]), "overrides");
    *known.lock().unwrap() = vec![11, 50];
    let error = apply(root, "2", archive(&[("manifest.json", &optional_50)]), false).await.unwrap_err();
    assert!(error.to_string().contains("INSTANCE_OPTIONAL_FILE_UNRESOLVED"), "{error}");
    assert_eq!(before, snapshots(&live));
    // Nothing would be retired: an unknown optional file does not block the update
    let extra = manifest(json!([{"projectID":1,"fileID":11,"required":true},{"projectID":2,"fileID":12,"required":true},{"projectID":9,"fileID":99,"required":false}]), "overrides");
    *known.lock().unwrap() = vec![11, 12];
    apply(root, "3", archive(&[("manifest.json", &extra)]), false).await.unwrap();
    expect(&live, &[("cf11.jar", "body-11"), ("cf12.jar", "body-12")]);
    // The author drops the reference: an intended retirement. Hybrid with a private mod.
    let dropped = manifest(json!([{"projectID":1,"fileID":11,"required":true}]), "custom");
    *known.lock().unwrap() = vec![11];
    apply(root, "4", archive(&[("manifest.json", &dropped), ("custom/mods/private.jar", b"private")]), false).await.unwrap();
    expect(&live, &[("cf11.jar", "body-11"), ("private.jar", "private")]);
    assert!(!server.requests.lock().unwrap().is_empty());
}

/// A .mrpack listing `files` as (instance path, fixture id, client requirement)
fn mrpack(port: u16, files: &[(&str, i64, &str)]) -> Vec<u8> {
    let files: Vec<_> = files
        .iter()
        .map(|(path, id, client)| {
            let sha1 = hex::encode(<sha1::Sha1 as sha1::Digest>::digest(format!("body-{id}")));
            json!({"path":path,"hashes":{"sha1":sha1},"env":{"client":client},"fileSize":7,
                "downloads":[format!("http://edge.forgecdn.net:{port}/files/{id}")]})
        })
        .collect();
    let index = serde_json::to_vec(&json!({
        "formatVersion":1,"game":"minecraft","versionId":"1","name":"Fixture","files":files,
        "dependencies":{"minecraft":MINECRAFT,"forge":LOADER}
    }))
    .unwrap();
    archive(&[("modrinth.index.json", &index)])
}

async fn modrinth_optional(port: u16, root: &Path) {
    let live = root.join("instances").join(INSTALL_ID);
    let required = ("mods/req.jar", 11, "required");
    apply(root, "1", mrpack(port, &[required, ("mods/opt-1.jar", 12, "optional")]), false).await.unwrap();
    let installed: &[(&str, &str)] = &[("opt-1.jar", "body-12"), ("req.jar", "body-11")];
    expect(&live, installed);
    // The renamed optional file cannot be downloaded: the installed one must survive
    let before = snapshots(&live);
    let result = apply(root, "2", mrpack(port, &[required, ("mods/opt-2.jar", 50, "optional")]), false).await;
    expect(&live, installed);
    let error = result.unwrap_err();
    assert!(error.to_string().contains("INSTANCE_OPTIONAL_FILE_UNRESOLVED"), "{error}");
    assert_eq!(before, snapshots(&live));
    // Nothing would be retired: a new optional file that fails does not block the update
    let failed = apply(root, "3", mrpack(port, &[required, ("mods/opt-1.jar", 12, "optional"), ("mods/extra.jar", 50, "optional")]), false)
        .await
        .unwrap();
    assert_eq!(failed.len(), 1);
    expect(&live, installed);
    // The author drops the reference: an intended retirement
    apply(root, "4", mrpack(port, &[required]), false).await.unwrap();
    expect(&live, &[("req.jar", "body-11")]);
}

async fn defective(known: &Known, root: &Path) {
    let live = root.join("instances").join(INSTALL_ID);
    let good = manifest(json!([]), "overrides");
    apply(root, "1", archive(&[("manifest.json", &good), ("overrides/mods/private.jar", b"private")]), false).await.unwrap();
    put(&live.join("mods/player.jar"), b"mine");
    let before = snapshots(&live);
    *known.lock().unwrap() = vec![50];

    let custom = manifest(json!([]), "custom");
    let unresolved = manifest(json!([{"projectID":9,"fileID":99,"required":true}]), "overrides");
    let broken_download = manifest(json!([{"projectID":5,"fileID":50,"required":true}]), "overrides");
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("plain ZIP in a root folder", archive(&[("Pack/mods/private.jar", b"x")])),
        ("loose JARs", archive(&[("private.jar", b"x")])),
        ("manifest in a root folder", archive(&[("Pack/manifest.json", &good), ("Pack/overrides/mods/private.jar", b"x")])),
        ("missing overrides", archive(&[("manifest.json", &good), ("mods/private.jar", b"x")])),
        ("wrong overrides", archive(&[("manifest.json", &custom), ("overrides/mods/private.jar", b"x")])),
        ("invalid manifest", archive(&[("manifest.json", b"{ nope"), ("overrides/mods/private.jar", b"x")])),
        ("required reference unknown", archive(&[("manifest.json", &unresolved)])),
        ("required download fails", archive(&[("manifest.json", &broken_download)])),
        ("not a ZIP", b"garbage".to_vec()),
    ];
    for (name, bytes) in cases {
        let result = apply(root, "2", bytes, false).await;
        assert!(result.is_err(), "{name} was accepted");
        assert_eq!(before, snapshots(&live), "{name} changed the instance");
    }

    *known.lock().unwrap() = vec![12];
    // A clean install must not succeed without a required reference either
    fs::remove_dir_all(&live).unwrap();
    let error = apply(root, "1", archive(&[("manifest.json", &unresolved)]), false).await.unwrap_err();
    assert!(error.to_string().contains("INSTANCE_REQUIRED_FILE_MISSING"), "{error}");
    assert!(!live.join("instance.json").exists());
}

/// Every file under the pack's folders, with its exact spelling and content
fn files(live: &Path) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for entry in walkdir::WalkDir::new(live).into_iter().map(|entry| entry.unwrap()) {
        let path = entry.path().strip_prefix(live).unwrap().to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/");
        let top = path.split('/').next().unwrap().to_ascii_lowercase();
        if entry.file_type().is_file() && ["mods", "config", "resourcepacks", "shaderpacks"].contains(&top.as_str()) {
            found.push((path, fs::read_to_string(entry.path()).unwrap()));
        }
    }
    found.sort();
    found
}

fn owned(files: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut files: Vec<_> = files.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    files.sort();
    files
}

fn metadata(live: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(live.join("instance.json")).unwrap()).unwrap()
}

fn inventory_keys(live: &Path) -> Vec<String> {
    let mut keys: Vec<String> = metadata(live)["integrity"]["file_hashes"].as_object().unwrap().keys().cloned().collect();
    keys.sort();
    keys
}

/// What an official pack with nothing of the player's must pass before launching
fn launches(live: &Path) {
    let data = serde_json::from_value(metadata(live)["integrity"].clone()).unwrap();
    let check = crate::modpack::integrity::verify_integrity(live, &data, false, false, &None);
    assert!(check.is_valid, "{:?}", check.issues);
}

/// Names that differ only in case are two files here
async fn letter_case_sensitive(root: &Path) {
    let live = root.join("instances").join(INSTALL_ID);
    for format in [Format::Plain, Format::Overrides] {
        let _ = fs::remove_dir_all(&live);
        apply(root, "1", package(format, &[("mods/A.jar", b"1"), ("config/Sub/x.toml", b"1")]), true).await.unwrap();
        // A rename is a rename: the old spelling is retired, the new one installed
        apply(root, "2", package(format, &[("Mods/a.jar", b"2"), ("config/sub/x.toml", b"2")]), true).await.unwrap();
        assert_eq!(files(&live), owned(&[("mods/a.jar", "2"), ("config/sub/x.toml", "2")]));
        assert_eq!(inventory_keys(&live), ["config/sub/x.toml", "mods/a.jar"]);
        launches(&live);
        // An instance an earlier launcher left in `Mods/` moves to the folder the game reads
        fs::rename(live.join("mods"), live.join("Mods")).unwrap();
        resign(&live, |hashes| {
            let hash = hashes.remove("mods/a.jar").unwrap();
            hashes.insert("Mods/a.jar".into(), hash);
        });
        apply(root, "3", package(format, &[("Mods/a.jar", b"3")]), true).await.unwrap();
        assert_eq!(files(&live), owned(&[("mods/a.jar", "3")]));
        launches(&live);
    }
}

/// Folder and file names that change only in letter case, on whichever kind of volume this runs
async fn letter_case(port: u16, root: &Path) {
    let live = root.join("instances").join(INSTALL_ID);
    put(&root.join("case-probe"), b"");
    if !root.join("CASE-PROBE").exists() {
        println!("CASE-SENSITIVE volume");
        return letter_case_sensitive(root).await;
    }
    for format in [Format::Plain, Format::Overrides] {
        for official in [false, true] {
            let _ = fs::remove_dir_all(&live);
            let release = |version: &'static str, files: &[(&str, &str)]| {
                let files: Vec<(&str, &[u8])> = files.iter().map(|(a, b)| (*a, b.as_bytes())).collect();
                apply(root, version, package(format, &files), official)
            };
            let v1 = [("mods/LKCrates.jar", "1"), ("mods/lkpiece.jar", "1"), ("config/Sub/Mod.toml", "1"),
                ("shaderpacks/Sh.zip", "1"), ("resourcepacks/Rp.zip", "1")];
            release("1", &v1).await.unwrap();
            // Folders and names change case; some contents change and some do not
            release("2", &[("Mods/lkcrates.jar", "2"), ("MODS/LKPiece.jar", "1"), ("Config/sub/mod.toml", "2"),
                ("ShaderPacks/sh.zip", "1"), ("resourcepacks/rp.zip", "2")]).await.unwrap();
            let expected = owned(&[("mods/LKCrates.jar", "2"), ("mods/lkpiece.jar", "1"), ("config/Sub/Mod.toml", "2"),
                ("shaderpacks/Sh.zip", "1"), ("resourcepacks/Rp.zip", "2")]);
            assert_eq!(files(&live), expected, "official={official}");
            let keys: Vec<String> = expected.iter().map(|(path, _)| path.clone()).collect();
            assert_eq!(inventory_keys(&live), keys);
            if official {
                launches(&live);
            }
            // A private mod renamed and another retired still go away
            release("3", &[("mods/LKCrates-3.jar", "3"), ("Mods/lkvoicechat.jar", "v")]).await.unwrap();
            assert_eq!(files(&live), owned(&[("mods/LKCrates-3.jar", "3"), ("mods/lkvoicechat.jar", "v")]));
            assert_eq!(inventory_keys(&live), ["mods/LKCrates-3.jar", "mods/lkvoicechat.jar"]);
            // A first install with the folder spelled differently
            let _ = fs::remove_dir_all(&live);
            release("1", &[("Mods/a.jar", "1"), ("Config/x.toml", "x")]).await.unwrap();
            assert_eq!(inventory_keys(&live), ["config/x.toml", "mods/a.jar"]);
            if official {
                launches(&live);
            }
            // Two entries that would be one file: nothing is written
            let before = snapshots(&live);
            let error = release("2", &[("mods/b.jar", "1"), ("Mods/b.jar", "2")]).await.unwrap_err();
            assert!(error.to_string().contains("INVALID_MODPACK"), "{error}");
            release("2", &[("mods/c.jar", "1"), ("mods/C.jar", "2")]).await.unwrap_err();
            assert_eq!(before, snapshots(&live));
        }
    }
    // Downloaded files (Modrinth) follow the same rules
    let _ = fs::remove_dir_all(&live);
    apply(root, "1", mrpack(port, &[("mods/Req.jar", 11, "required")]), false).await.unwrap();
    apply(root, "2", mrpack(port, &[("Mods/req.jar", 12, "required")]), false).await.unwrap();
    assert_eq!(files(&live), owned(&[("mods/Req.jar", "body-12")]));
    assert_eq!(inventory_keys(&live), ["mods/Req.jar"]);
    let before = snapshots(&live);
    apply(root, "3", mrpack(port, &[("mods/a.jar", 11, "required"), ("Mods/a.jar", 12, "required")]), false).await.unwrap_err();
    assert_eq!(before, snapshots(&live));
}

/// Rewrites the signed file list the way an earlier version of the launcher left it
fn resign(live: &Path, edit: impl FnOnce(&mut std::collections::HashMap<String, String>)) {
    let mut data = metadata(live);
    let mut hashes = serde_json::from_value(data["integrity"]["file_hashes"].clone()).unwrap();
    edit(&mut hashes);
    data["integrity"]["signature"] = json!(crate::modpack::integrity::sign_hashes(&hashes).unwrap());
    data["integrity"]["file_hashes"] = json!(hashes);
    put(&live.join("instance.json"), &serde_json::to_vec(&data).unwrap());
}

async fn affected(root: &Path) {
    let live = root.join("instances").join(INSTALL_ID);
    let two = |body: &'static [u8]| package(Format::Overrides, &[("mods/a.jar", body), ("mods/b.jar", b"b")]);
    apply(root, "1", two(b"a"), true).await.unwrap();
    // Both spellings recorded with one content: the update that retires b must work
    resign(&live, |hashes| {
        let hash = hashes["mods/b.jar"].clone();
        hashes.insert("Mods/b.jar".into(), hash);
    });
    let windows_like = {
        put(&root.join("case-probe"), b"");
        root.join("CASE-PROBE").exists()
    };
    if !windows_like {
        println!("SKIPPED: case-sensitive volume");
        return;
    }
    apply(root, "2", package(Format::Overrides, &[("mods/a.jar", b"a")]), true).await.unwrap();
    assert_eq!(files(&live), owned(&[("mods/a.jar", "a")]));
    assert_eq!(inventory_keys(&live), ["mods/a.jar"]);
    // Only the other spelling recorded (a plain ZIP with `Mods/`): updating repairs it
    resign(&live, |hashes| {
        let hash = hashes.remove("mods/a.jar").unwrap();
        hashes.insert("Mods/a.jar".into(), hash);
    });
    apply(root, "3", two(b"a2"), true).await.unwrap();
    assert_eq!(inventory_keys(&live), ["mods/a.jar", "mods/b.jar"]);
    launches(&live);
    // Contradictory entries: no way to know which is right
    resign(&live, |hashes| {
        hashes.insert("Mods/b.jar".into(), "0".repeat(64));
    });
    let before = snapshots(&live);
    let error = apply(root, "4", two(b"a3"), true).await.unwrap_err();
    assert!(error.to_string().contains("INSTALL_FILE_CONFLICT"), "{error}");
    assert_eq!(before, snapshots(&live));
}

/// No file list, or one that does not verify
async fn untrusted(known: &Known, root: &Path) {
    let live = root.join("instances").join(INSTALL_ID);
    let v1: &[(&str, &[u8])] = &[("mods/lk-1.jar", b"c1"), ("mods/piece.jar", b"p1"), ("config/a.toml", b"1")];
    for damage in ["signature", "absent", "no-metadata"] {
        for official in [false, true] {
            // Everything that would leave the pack mixed is refused, in either format
            for (name, extra, v2) in [
                ("renamed", None, vec![("mods/lk-2.jar", "c2"), ("mods/piece.jar", "p1"), ("config/a.toml", "1")]),
                ("changed", None, vec![("mods/lk-1.jar", "c1"), ("mods/piece.jar", "p2"), ("config/a.toml", "1")]),
                ("config", None, vec![("mods/lk-1.jar", "c1"), ("mods/piece.jar", "p1"), ("config/a.toml", "2")]),
                ("player mod", Some("mods/player.jar"), vec![("mods/lk-1.jar", "c1"), ("mods/piece.jar", "p1"), ("config/a.toml", "1")]),
            ] {
                let _ = fs::remove_dir_all(&live);
                apply(root, "1", package(Format::Overrides, v1), official).await.unwrap();
                if let Some(extra) = extra {
                    put(&live.join(extra), b"mine");
                }
                let mut data = metadata(&live);
                match damage {
                    "signature" => data["integrity"]["signature"] = json!("00"),
                    _ => {
                        data.as_object_mut().unwrap().remove("integrity");
                    }
                }
                put(&live.join("instance.json"), &serde_json::to_vec(&data).unwrap());
                if damage == "no-metadata" {
                    fs::remove_file(live.join("instance.json")).unwrap();
                }
                let before = snapshots(&live);
                let v2: Vec<(&str, &[u8])> = v2.iter().map(|(a, b)| (*a, b.as_bytes())).collect();
                for format in [Format::Overrides, Format::Plain] {
                    let error = apply(root, "2", package(format, &v2), official).await.unwrap_err();
                    assert!(error.to_string().contains("INSTALL_FILE_CONFLICT"), "{damage} {name}: {error}");
                    assert_eq!(before, snapshots(&live), "{damage} {name}");
                }
            }
            // Nothing installed differs from the package: provably safe, and the list comes back
            let _ = fs::remove_dir_all(&live);
            apply(root, "1", package(Format::Overrides, v1), official).await.unwrap();
            let mut data = metadata(&live);
            data.as_object_mut().unwrap().remove("integrity");
            put(&live.join("instance.json"), &serde_json::to_vec(&data).unwrap());
            let mut more = v1.to_vec();
            more.push(("resourcepacks/new.zip", b"r"));
            apply(root, "2", package(Format::Overrides, &more), official).await.unwrap();
            assert_eq!(inventory_keys(&live), ["config/a.toml", "mods/lk-1.jar", "mods/piece.jar", "resourcepacks/new.zip"]);
        }
    }
    // An instance imported from CurseForge references
    let _ = fs::remove_dir_all(&live);
    *known.lock().unwrap() = vec![11, 12];
    let references = |id: i64| manifest(json!([{"projectID":1,"fileID":id,"required":true}]), "overrides");
    apply(root, "1", archive(&[("manifest.json", &references(11))]), false).await.unwrap();
    let mut data = metadata(&live);
    data["integrity"]["signature"] = json!("00");
    put(&live.join("instance.json"), &serde_json::to_vec(&data).unwrap());
    let before = snapshots(&live);
    // The proxy fixture answers with every id it knows, whatever was asked
    *known.lock().unwrap() = vec![12];
    let error = apply(root, "2", archive(&[("manifest.json", &references(12))]), false).await.unwrap_err();
    assert!(error.to_string().contains("INSTALL_FILE_CONFLICT"), "{error}");
    assert_eq!(before, snapshots(&live));
}

async fn reinstall(root: &Path, official: bool, bytes: Vec<u8>) -> Result<Vec<serde_json::Value>> {
    let zip = root.join("repair.zip");
    fs::write(&zip, bytes).unwrap();
    let mut modpack = pack(INSTALL_ID, "1", zip.to_str().unwrap());
    if official {
        modpack.category = Some("official".into());
        modpack.allow_custom_mods = Some(false);
        modpack.allow_custom_resourcepacks = Some(false);
    }
    launcher::install_modpack_cancellable(modpack, settings(), |_, _, _| {}, true, std::future::ready(())).await
}

async fn repair(root: &Path) {
    let live = root.join("instances").join(INSTALL_ID);
    let v1 = || package(Format::Overrides, &[("mods/piece.jar", b"p1"), ("mods/other.jar", b"o"), ("config/a.toml", b"1")]);
    for official in [false, true] {
        let _ = fs::remove_dir_all(&live);
        apply(root, "1", v1(), official).await.unwrap();
        put(&live.join("mods/piece.jar"), b"altered");
        let before = snapshots(&live);
        let error = reinstall(root, official, v1()).await.unwrap_err();
        assert!(error.to_string().contains("INSTALL_FILE_CONFLICT"), "{error}");
        assert_eq!(before, snapshots(&live));
        // What can be restored still is: a missing mod, and the player's config stays
        fs::remove_file(live.join("mods/piece.jar")).unwrap();
        put(&live.join("config/a.toml"), b"edited by the game");
        reinstall(root, official, v1()).await.unwrap();
        assert_eq!(fs::read(live.join("mods/piece.jar")).unwrap(), b"p1");
        assert_eq!(fs::read(live.join("config/a.toml")).unwrap(), b"edited by the game");
    }
}

pub(super) async fn run(case: &str) {
    let port: Arc<OnceLock<u16>> = Arc::default();
    let known: Known = Arc::default();
    let server = Server::new({
        let port = port.clone();
        let known = known.clone();
        move |request| {
            let port = *port.get().unwrap();
            if request.starts_with("POST ") {
                // 50 is known but its download fails
                let data: Vec<_> = known
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|id| json!({"id":id,"fileName":format!("cf{id}.jar"),"hashes":[{"algo":1,"value":hex::encode(<sha1::Sha1 as sha1::Digest>::digest(format!("body-{id}")))}],
                        "downloadUrl":format!("http://edge.forgecdn.net:{port}/files/{id}")}))
                    .collect();
                ("200 OK\r\nConnection: close".into(), serde_json::to_vec(&json!({ "data": data })).unwrap())
            } else if request.contains("/files/50") {
                ("404 Not Found\r\nConnection: close".into(), Vec::new())
            } else {
                let id = if request.contains("/files/11") { 11 } else { 12 };
                ("200 OK\r\nConnection: close".into(), format!("body-{id}").into_bytes())
            }
        }
    });
    port.set(server.address.port()).unwrap();
    let space = if case.starts_with("matrix-real") { SPACE * 20 } else { SPACE };
    let fixture = initialize(Some(server.address.port()), Some(space)).unwrap();
    seed_minecraft(&fixture.root);
    match case {
        "matrix-private-plain" => private_lifecycle(&fixture.root, Format::Plain, false).await,
        "matrix-private-overrides" => private_lifecycle(&fixture.root, Format::Overrides, false).await,
        "matrix-private-official" => private_lifecycle(&fixture.root, Format::Plain, true).await,
        "matrix-hybrid" => hybrid(&server, &known, &fixture.root).await,
        "matrix-modrinth-optional" => modrinth_optional(server.address.port(), &fixture.root).await,
        "matrix-real-personal" => real(&known, &fixture.root, false).await,
        "matrix-real-official" => real(&known, &fixture.root, true).await,
        "matrix-defective" => defective(&known, &fixture.root).await,
        "matrix-case" => letter_case(server.address.port(), &fixture.root).await,
        "matrix-affected" => affected(&fixture.root).await,
        "matrix-untrusted" => untrusted(&known, &fixture.root).await,
        "matrix-repair" => repair(&fixture.root).await,
        other => panic!("Unknown case {other}"),
    }
}
