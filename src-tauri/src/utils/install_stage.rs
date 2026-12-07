use super::{
    install_journal::{self, Workspace},
    instance_fs::{self, Directory},
};
use anyhow::{ensure, Context, Result};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    rc::Rc,
};

/// An install owns this directory until publication. Existing worlds and unrelated files
/// stay in the live instance. Only new or changed files are written to staging.
pub struct InstallStage {
    temp: Workspace,
    pub tree: PathBuf,
    source: Option<Directory>,
    store: Directory,
    removals: BTreeMap<PathBuf, String>,
    originals: BTreeMap<PathBuf, Option<String>>,
    required: HashMap<PathBuf, Option<String>>,
    keep_unmanaged: HashSet<PathBuf>,
    reused_overrides: BTreeMap<PathBuf, String>,
    /// Optional files that were expected and could not be obtained
    unobtained: Vec<String>,
    /// There is no signed file list: nothing installed can be told apart from the player's own
    unverified: bool,
    /// A reinstall, with the protected paths: it may not succeed leaving a checked file altered
    repair: Option<Vec<String>>,
    /// Changed JARs that an update left in place, to tell the player
    kept_modified: std::collections::BTreeSet<String>,
}

/// Folder of the instance -> the names in it
type Listings = HashMap<String, Rc<HashSet<String>>>;

pub fn relative(path: &Path) -> Result<()> {
    ensure!(
        instance_fs::relative(path),
        "INSTANCE_PATH_UNSAFE: {}",
        path.display()
    );
    Ok(())
}

fn optional<T>(result: io::Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

impl InstallStage {
    #[cfg(test)]
    pub fn new(parent: &Path, live: PathBuf) -> Result<Self> {
        Self::for_instance(parent, live, "test")
    }

    pub fn for_instance(parent: &Path, live: PathBuf, id: &str) -> Result<Self> {
        let root = parent.parent().context("Missing launcher data root")?;
        let destination = live.strip_prefix(root)?;
        relative(destination)?;
        let store = Directory::root(root)?;
        let source = optional(store.dir(destination, false))?;
        if let Some(source) = &source {
            for entry in source
                .names()?
                .into_iter()
                .filter(|name| name.to_string_lossy().starts_with("temp_extract_"))
            {
                eprintln!(
                    "Preserving legacy extraction directory of unknown ownership: {}",
                    live.join(entry).display()
                );
            }
        }
        let temp = Workspace::new(parent, Some((id, destination)))?;
        let stage_dir = Directory::root(&temp.path)?;
        let dest_parent = optional(store.dir(
            destination.parent().context("Missing instance parent")?,
            false,
        ))?
        .context("Missing instance parent")?;
        ensure!(
            stage_dir.same_volume(&dest_parent)?,
            "INSTANCE_VOLUME_MISMATCH"
        );
        if let Some(source) = &source {
            ensure!(stage_dir.same_volume(source)?, "INSTANCE_VOLUME_MISMATCH");
        }
        let tree = temp.path.join("instance");
        fs::create_dir(&tree)?;
        Ok(Self {
            temp,
            tree,
            source,
            store,
            removals: BTreeMap::new(),
            originals: BTreeMap::new(),
            required: HashMap::new(),
            keep_unmanaged: HashSet::new(),
            unobtained: Vec::new(),
            unverified: false,
            repair: None,
            kept_modified: Default::default(),
            reused_overrides: BTreeMap::new(),
        })
    }

    pub fn workspace(&self) -> &Path {
        &self.temp.path
    }

    pub fn is_update(&self) -> bool {
        self.source.is_some()
    }

    pub fn require(&mut self, path: PathBuf, sha1: Option<String>) -> Result<()> {
        relative(&path)?;
        self.required.insert(path, sha1);
        Ok(())
    }

    pub fn move_requirement(&mut self, from: &Path, to: PathBuf) {
        if let Some(hash) = self.required.remove(from) {
            self.required.insert(to, hash);
        }
    }

    /// While any of these is missing, an update may not retire pack files: one of them could be
    /// the installed version of what could not be obtained
    pub fn hold_removals(&mut self, unobtained: Vec<String>) {
        self.unobtained = unobtained;
    }

    pub fn distrust_inventory(&mut self) {
        self.unverified = true;
    }

    pub fn repairing(&mut self, protected: Vec<String>) {
        self.repair = Some(protected);
    }

    pub fn kept_modified(&self) -> Vec<String> {
        self.kept_modified.iter().cloned().collect()
    }

    fn note_kept(&mut self, path: &Path) {
        let name = path.to_string_lossy().replace('\\', "/");
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("mods/") && lower.ends_with(".jar") {
            self.kept_modified.insert(name);
        }
    }

    pub fn keep_unmanaged(&mut self, path: PathBuf) {
        self.keep_unmanaged.insert(path);
    }

    pub fn stage_overrides(&mut self, source: &Path) -> Result<HashSet<String>> {
        let extracted = Directory::root(source)?;
        let staged = Directory::root(&self.tree)?;
        let mut inventory = HashSet::new();
        for entry in walkdir::WalkDir::new(source).follow_links(false) {
            super::install_cancel::check()?;
            let entry = entry?;
            if entry.file_type().is_dir() {
                continue;
            }
            let path = entry.path().strip_prefix(source)?;
            relative(path)?;
            let output = self.tree.join(path);
            let already_staged = optional(staged.read(path))?.is_some();
            if crate::modpack::is_player_settings_file(path) && already_staged {
                continue;
            }
            let incoming = crate::modpack::integrity::hash_reader(extracted.read(path)?)?;
            if self.source_hash(path)?.as_ref() == Some(&incoming) {
                if already_staged {
                    fs::remove_file(output)?;
                }
                self.reused_overrides.insert(path.to_owned(), incoming);
            } else {
                self.reused_overrides.remove(path);
                fs::create_dir_all(output.parent().context("Missing override parent")?)?;
                fs::copy(source.join(path), &output)?;
            }
            inventory.insert(
                path.to_str()
                    .context("Invalid override path encoding")?
                    .replace('\\', "/"),
            );
        }
        Ok(inventory)
    }

    pub fn plan_update(
        &mut self,
        previous: &HashMap<String, String>,
        managed: &mut HashSet<String>,
        reset: bool,
    ) -> Result<()> {
        let staged = Directory::root(&self.tree)?;
        let mut staged_paths = Vec::new();
        for entry in walkdir::WalkDir::new(&self.tree).follow_links(false) {
            let entry = entry?;
            if entry.file_type().is_dir() {
                continue;
            }
            let path = entry.path().strip_prefix(&self.tree)?.to_owned();
            relative(&path)?;
            staged_paths.push(path);
        }
        staged_paths.sort();
        let mut blocked = std::collections::BTreeSet::new();
        for path in staged_paths {
            super::install_cancel::check()?;
            let key = path
                .to_str()
                .context("Invalid modpack path encoding")?
                .replace('\\', "/");
            if [
                "instance.json",
                crate::modpack::curseforge::manual_mods::PENDING_FILE,
            ]
            .iter()
            .any(|name| key.eq_ignore_ascii_case(name))
            {
                ensure!(
                    !self.required.contains_key(&path),
                    "INSTANCE_REQUIRED_FILE_MISSING: {}",
                    path.display()
                );
                fs::remove_file(self.tree.join(&path))?;
                managed.remove(&key);
                self.keep_unmanaged.insert(path);
                continue;
            }
            let incoming = crate::modpack::integrity::hash_reader(staged.read(&path)?)?;
            let original = self.source_hash(&path)?;
            let personal = crate::modpack::is_personal_directory_file(&path)
                || crate::modpack::is_player_settings_file(&path) && original.is_some();
            let conflict = self.is_update()
                && !reset
                && original.is_some()
                && original.as_ref() != previous.get(&key)
                && original.as_ref() != Some(&incoming);
            let unresolved = conflict && !personal && !reset && (self.unverified
                || self.repair.as_ref().is_some_and(|protected| {
                    crate::modpack::integrity::is_checked_at_launch(&key, protected)
                }));
            if unresolved {
                blocked.insert(key.clone());
            }
            if self.is_update() && (personal || conflict) {
                if conflict && !personal {
                    eprintln!("Preserving local file in conflict: {}", path.display());
                    self.note_kept(&path);
                }
                ensure!(
                    !self.required.contains_key(&path),
                    "INSTANCE_REQUIRED_FILE_MISSING: {}",
                    path.display()
                );
                fs::remove_file(self.tree.join(&path))?;
                managed.remove(&key);
                self.keep_unmanaged.insert(path);
                continue;
            }
            managed.insert(key);
            if original.as_ref() == Some(&incoming) {
                fs::remove_file(self.tree.join(&path))?;
            } else if self.is_update() {
                self.originals.insert(path, original);
            }
        }
        managed.retain(|path| !self.keep_unmanaged.contains(Path::new(path)));
        // Without a file list, a JAR the package does not ship may be an older version of one
        // it does: the game would load both
        if self.is_update() && self.unverified && !reset {
            for path in self.source_files(Path::new("mods"), true)? {
                let name = path.to_str().context("Invalid mod path encoding")?.replace('\\', "/");
                if name.to_ascii_lowercase().ends_with(".jar") && !managed.contains(&name) {
                    blocked.insert(name);
                }
            }
        }
        // The reason follows the list: without a trusted inventory the way out differs
        // from the one of a repair that must not overwrite the player's changes
        ensure!(
            blocked.is_empty(),
            "INSTALL_FILE_CONFLICT: {}{}",
            serde_json::to_string(&blocked)?,
            if self.unverified { " reason=inventory" } else { " reason=repair" }
        );
        if self.is_update() && !reset {
            for (key, previous_hash) in previous {
                if !managed.contains(key) && !self.keep_unmanaged.contains(Path::new(key)) {
                    self.plan_managed_removal(Path::new(key), previous_hash)?;
                    let pack_content = ["mods/", "resourcepacks/", "shaderpacks/"]
                        .iter()
                        .any(|folder| key.starts_with(folder));
                    ensure!(
                        self.unobtained.is_empty() || !pack_content || !self.removals.contains_key(Path::new(key)),
                        "INSTANCE_OPTIONAL_FILE_UNRESOLVED: could not obtain optional files {:?}, so {} cannot be retired safely",
                        self.unobtained,
                        key
                    );
                }
            }
        }
        self.validate_required(|path| self.installed_file(path))
    }

    /// How the instance on disk spells `key`. Asked to the file system itself, folder by folder:
    /// whether names ignore case depends on the volume, not on the operating system.
    fn installed_spelling(&self, key: &str, listings: &mut Listings) -> String {
        let Some(source) = &self.source else { return key.to_owned() };
        let opens = |path: &str| {
            source.read(Path::new(path)).is_ok() || source.dir(Path::new(path), false).is_ok()
        };
        // A pack can hold thousands of files in one folder: each is listed once
        let mut names = |path: &str| -> Rc<HashSet<String>> {
            listings
                .entry(path.to_owned())
                .or_insert_with(|| {
                    let listing = if path.is_empty() {
                        source.names()
                    } else {
                        source.dir(Path::new(path), false).and_then(|dir| dir.names())
                    };
                    Rc::new(listing.into_iter().flatten().filter_map(|name| name.into_string().ok()).collect())
                })
                .clone()
        };
        let mut found = String::new();
        let mut parts = key.split('/').peekable();
        while let Some(part) = parts.next() {
            let present = names(&found);
            let asked = if found.is_empty() { part.to_owned() } else { format!("{found}/{part}") };
            let other = (!present.contains(part))
                .then(|| present.iter().find(|name| name.to_lowercase() == part.to_lowercase()))
                .flatten()
                .filter(|_| opens(&asked));
            found = match other {
                Some(name) if found.is_empty() => name.clone(),
                Some(name) => format!("{found}/{name}"),
                None => asked,
            };
            if !opens(&found) {
                for rest in parts.by_ref() {
                    found = format!("{found}/{rest}");
                }
            }
        }
        // The known top folders are always recorded in lowercase when that names the same folder
        let canonical = crate::modpack::layout::canonical_top(&found);
        let top = canonical.split('/').next().unwrap_or_default();
        if canonical != found && opens(top) && !names("").contains(top) {
            canonical
        } else {
            found
        }
    }

    fn spelled(&self, path: &Path, listings: &mut Listings) -> PathBuf {
        path.to_str()
            .map(|key| PathBuf::from(self.installed_spelling(&key.replace('\\', "/"), listings)))
            .unwrap_or_else(|| path.to_owned())
    }

    /// Where names ignore case, `Config/a` and `config/a` are one file: treating them as two
    /// retires the new version together with the old one. Everything planned takes the spelling
    /// on disk; only contents change.
    pub fn adopt_installed_spelling(
        &mut self,
        previous: &mut HashMap<String, String>,
        managed: &mut HashSet<String>,
    ) -> Result<()> {
        if !self.is_update() {
            return Ok(());
        }
        let listings = &mut Listings::new();
        let mut merged: HashMap<String, String> = HashMap::new();
        let mut contradictory = std::collections::BTreeSet::new();
        for (key, hash) in previous.iter() {
            let spelled = self.installed_spelling(key, listings);
            if let Some(other) = merged.insert(spelled.clone(), hash.clone()) {
                if !other.eq_ignore_ascii_case(hash) {
                    contradictory.insert(spelled);
                }
            }
        }
        ensure!(
            contradictory.is_empty(),
            "INSTALL_FILE_CONFLICT: {} reason=inventory",
            serde_json::to_string(&contradictory)?
        );
        *previous = merged;
        *managed = managed.iter().map(|key| self.installed_spelling(key, listings)).collect();
        self.required = std::mem::take(&mut self.required)
            .into_iter()
            .map(|(path, hash)| (self.spelled(&path, listings), hash))
            .collect();
        self.keep_unmanaged = std::mem::take(&mut self.keep_unmanaged)
            .iter()
            .map(|path| self.spelled(path, listings))
            .collect();
        self.reused_overrides = std::mem::take(&mut self.reused_overrides)
            .into_iter()
            .map(|(path, hash)| (self.spelled(&path, listings), hash))
            .collect();

        // Renaming a file does not respell its folders, so the staged tree is built again
        let mut moves = Vec::new();
        for entry in walkdir::WalkDir::new(&self.tree).follow_links(false) {
            let entry = entry?;
            if !entry.file_type().is_dir() {
                let path = entry.path().strip_prefix(&self.tree)?.to_owned();
                let spelled = self.spelled(&path, listings);
                moves.push((path, spelled));
            }
        }
        if moves.iter().all(|(from, to)| from.components().eq(to.components())) {
            return Ok(());
        }
        let rebuilt = self.temp.path.join("instance-spelled");
        fs::create_dir(&rebuilt)?;
        for (from, to) in moves {
            let target = rebuilt.join(&to);
            ensure!(!target.exists(), "INVALID_MODPACK: two files install as {}", to.display());
            fs::create_dir_all(target.parent().context("Missing staged parent")?)?;
            fs::rename(self.tree.join(from), target)?;
        }
        fs::remove_dir_all(&self.tree)?;
        fs::rename(rebuilt, &self.tree)?;
        Ok(())
    }

    fn validate_required(&self, mut open: impl FnMut(&Path) -> Result<Option<File>>) -> Result<()> {
        for (path, expected) in &self.required {
            let mut file = open(path)?
                .with_context(|| format!("INSTANCE_REQUIRED_FILE_MISSING: {}", path.display()))?;
            if let Some(expected) = expected {
                use sha1::{Digest, Sha1};
                let mut digest = Sha1::new();
                io::copy(&mut file, &mut digest)?;
                ensure!(
                    hex::encode(digest.finalize()).eq_ignore_ascii_case(expected),
                    "INSTANCE_REQUIRED_FILE_MISSING: {}",
                    path.display()
                );
            }
        }
        Ok(())
    }

    pub(crate) fn source_hash(&self, path: &Path) -> Result<Option<String>> {
        self.source_file(path)?
            .map(crate::modpack::integrity::hash_reader)
            .transpose()
    }

    fn plan_managed_removal(&mut self, path: &Path, previous_hash: &str) -> Result<()> {
        if crate::modpack::is_player_settings_file(path)
            || crate::modpack::is_personal_directory_file(path)
        {
            return Ok(());
        }
        if let Some(actual) = self.source_hash(path)? {
            if actual.eq_ignore_ascii_case(previous_hash) {
                self.removals.insert(path.to_owned(), actual);
            } else {
                eprintln!(
                    "Preserving locally modified obsolete file: {}",
                    path.display()
                );
                self.note_kept(path);
            }
        }
        Ok(())
    }

    pub fn source_file(&self, rel: &Path) -> Result<Option<File>> {
        relative(rel)?;
        self.source
            .as_ref()
            .map(|dir| optional(dir.read(rel)))
            .transpose()
            .map(Option::flatten)
    }

    pub fn source_sha1(&self, rel: &Path) -> Result<Option<String>> {
        use sha1::{Digest, Sha1};
        self.source_file(rel)?
            .map(|mut file| {
                let mut digest = Sha1::new();
                io::copy(&mut file, &mut digest)?;
                Ok(hex::encode(digest.finalize()))
            })
            .transpose()
    }

    pub fn source_dir(&self, rel: &Path) -> Result<Option<Directory>> {
        relative(rel)?;
        self.source
            .as_ref()
            .map(|dir| optional(dir.dir(rel, false)))
            .transpose()
            .map(Option::flatten)
    }

    pub fn source_files(&self, rel: &Path, recursive: bool) -> Result<Vec<PathBuf>> {
        let Some(dir) = self.source_dir(rel)? else {
            return Ok(Vec::new());
        };
        let mut files = Vec::new();
        for name in dir.names()? {
            let path = rel.join(name);
            if self.source_dir(&path).is_ok_and(|dir| dir.is_some()) {
                if recursive {
                    files.extend(self.source_files(&path, true)?);
                }
            } else if self.source_file(&path)?.is_some() {
                files.push(path);
            }
        }
        Ok(files)
    }

    pub fn check_custom_conflicts(
        &self, managed: &HashSet<String>, allow_mods: bool, allow_resources: bool,
        protected: &[String],
    ) -> Result<()> {
        use crate::modpack::integrity::{is_checked_at_launch, requires_managed_file};
        let mut paths = Vec::new();
        for path in ["mods", "resourcepacks"] {
            paths.extend(self.source_files(Path::new(path), false)?);
        }
        for path in protected {
            let path = Path::new(path);
            match self.source_file(path) {
                Ok(Some(_)) => paths.push(path.to_owned()),
                Ok(None) => (),
                Err(_) if self.source_dir(path).is_ok_and(|dir| dir.is_some()) => {
                    paths.extend(self.source_files(path, true)?);
                }
                Err(error) => return Err(error),
            }
        }
        let conflicts: std::collections::BTreeSet<_> = paths.into_iter().filter_map(|path| {
            let name = path.to_str()?.replace('\\', "/");
            (is_checked_at_launch(&name, protected)
                && requires_managed_file(&name, allow_mods, allow_resources, protected)
                && !managed.contains(&name)
                && !self.removals.contains_key(&path)).then_some(name)
        }).collect();
        ensure!(
            conflicts.is_empty(),
            "INSTALL_FILE_CONFLICT: {}{}",
            serde_json::to_string(&conflicts)?,
            if self.repair.is_some() { " reason=repair" } else { "" }
        );
        Ok(())
    }

    pub fn plan_removal(&mut self, rel: &Path) -> Result<bool> {
        if self.removals.contains_key(rel)
            || crate::modpack::is_player_settings_file(rel)
            || crate::modpack::is_personal_directory_file(rel)
        {
            return Ok(false);
        }
        let Some(file) = self.source_file(rel)? else {
            return Ok(false);
        };
        self.removals.insert(
            rel.to_owned(),
            crate::modpack::integrity::hash_reader(file)?,
        );
        Ok(true)
    }

    pub fn stage_verified_move(&mut self, from: &Path, to: &Path, sha256: &str) -> Result<()> {
        relative(from)?;
        relative(to)?;
        let mut original = self.source_file(from)?.context("Tier source is missing")?;
        ensure!(self.source_file(to)?.is_none(), "Tier destination already exists");
        let target = self.tree.join(to);
        fs::create_dir_all(target.parent().context("Tier destination parent")?)?;
        let mut out = File::create_new(&target)?;
        io::copy(&mut original, &mut out)?;
        drop(out);
        let actual = crate::modpack::integrity::hash_reader(File::open(target)?)?;
        ensure!(actual.eq_ignore_ascii_case(sha256), "Tier source changed while staging: {}", from.display());
        self.removals.insert(from.to_owned(), actual);
        self.originals.insert(to.to_owned(), None);
        Ok(())
    }

    pub fn stage_metadata(&mut self, previous: Option<&[u8]>, metadata: &crate::InstanceMetadata) -> Result<()> {
        let path = PathBuf::from("instance.json");
        self.originals.insert(path.clone(), previous.map(crate::modpack::integrity::hash_reader).transpose()?);
        serde_json::to_writer_pretty(File::create_new(self.tree.join(path))?, metadata)?;
        Ok(())
    }

    pub fn installed_file(&self, rel: &Path) -> Result<Option<File>> {
        relative(rel)?;
        let staged = Directory::root(&self.tree)?;
        if let Some(file) = optional(staged.read(rel))? {
            return Ok(Some(file));
        }
        if self.removals.contains_key(rel) {
            return Ok(None);
        }
        self.source_file(rel)
    }

    #[cfg(test)]
    pub fn publish(self) -> Result<()> {
        self.publish_validated(|_| Ok(()))
    }

    pub fn publish_validated(self, validate: impl FnOnce(&Directory) -> Result<()>) -> Result<()> {
        let source = self.source.as_ref().map(Directory::identity).transpose()?;
        install_journal::publish(
            &self.temp,
            &self.store,
            source.as_deref(),
            &self.removals,
            &self.originals,
            true,
            |live| {
                self.validate_required(|path| optional(live.read(path)))?;
                for (path, expected) in &self.reused_overrides {
                    let actual = crate::modpack::integrity::hash_reader(live.read(path)?)?;
                    ensure!(
                        actual == *expected,
                        "Reused override changed: {}",
                        path.display()
                    );
                }
                validate(live)
            },
        )?;
        self.temp.finish();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_validation_rolls_back_before_confirmation() {
        let root = tempfile::tempdir().unwrap();
        let live = root.path().join("live");
        fs::create_dir(&live).unwrap();
        fs::write(live.join("instance.json"), b"previous metadata").unwrap();
        let stage = InstallStage::new(&root.path().join("work"), live.clone()).unwrap();
        fs::write(stage.tree.join("instance.json"), b"candidate metadata").unwrap();
        let error = stage
            .publish_validated(|dir| {
                assert!(dir.read(Path::new("instance.json")).is_ok());
                anyhow::bail!("fixture validation failure")
            })
            .unwrap_err();
        assert!(format!("{error:#}").contains("fixture validation failure"));
        assert_eq!(
            fs::read(live.join("instance.json")).unwrap(),
            b"previous metadata"
        );
    }

    #[test]
    fn publishing_an_update_preserves_existing_player_settings_and_world() {
        let temp = tempfile::tempdir().unwrap();
        let live = temp.path().join("live");
        fs::create_dir_all(live.join("saves/world")).unwrap();
        fs::write(live.join("options.txt"), b"player options").unwrap();
        fs::write(live.join("servers.dat"), b"player servers").unwrap();
        fs::write(live.join("saves/world/level.dat"), b"world").unwrap();
        let stage = InstallStage::new(&temp.path().join("work"), live.clone()).unwrap();
        fs::write(stage.tree.join("options.txt"), b"pack options").unwrap();
        fs::write(stage.tree.join("servers.dat"), b"pack servers").unwrap();
        fs::write(stage.tree.join("instance.json"), b"new metadata").unwrap();
        stage.publish().unwrap();
        assert_eq!(
            fs::read(live.join("options.txt")).unwrap(),
            b"player options"
        );
        assert_eq!(
            fs::read(live.join("servers.dat")).unwrap(),
            b"player servers"
        );
        assert_eq!(
            fs::read(live.join("saves/world/level.dat")).unwrap(),
            b"world"
        );
        assert_eq!(
            fs::read(live.join("instance.json")).unwrap(),
            b"new metadata"
        );
    }

    /// An instance with one JAR the player changed after it was installed
    fn changed_jar() -> (tempfile::TempDir, InstallStage, HashMap<String, String>) {
        let root = tempfile::tempdir().unwrap();
        let live = root.path().join("live");
        fs::create_dir_all(live.join("mods")).unwrap();
        fs::write(live.join("mods/a.jar"), b"changed by the player").unwrap();
        let stage = InstallStage::new(&root.path().join("work"), live).unwrap();
        let previous = HashMap::from([("mods/a.jar".to_string(), "0".repeat(64))]);
        (root, stage, previous)
    }

    #[test]
    fn a_changed_jar_that_stays_is_reported() {
        let (_root, mut stage, previous) = changed_jar();
        stage.plan_update(&previous, &mut HashSet::new(), false).unwrap();
        assert_eq!(stage.kept_modified(), ["mods/a.jar"]);
    }

    #[test]
    fn rejections_say_why() {
        for (untrusted, reason) in [(true, "reason=inventory"), (false, "reason=repair")] {
            let (_root, mut stage, previous) = changed_jar();
            fs::create_dir_all(stage.tree.join("mods")).unwrap();
            fs::write(stage.tree.join("mods/a.jar"), b"from the pack").unwrap();
            if untrusted {
                stage.distrust_inventory();
            } else {
                stage.repairing(Vec::new());
            }
            let error = stage.plan_update(&previous, &mut HashSet::new(), false).unwrap_err().to_string();
            assert_eq!(error, format!("INSTALL_FILE_CONFLICT: [\"mods/a.jar\"] {reason}"));
        }
    }

    #[test]
    fn removal_delta_is_applied_only_on_publish() {
        let root = tempfile::tempdir().unwrap();
        let live = root.path().join("live");
        fs::create_dir_all(live.join("mods")).unwrap();
        fs::write(live.join("mods/old.jar"), b"obsolete").unwrap();
        fs::write(live.join("mods/keep.jar"), b"keep").unwrap();
        let mut stage = InstallStage::new(&root.path().join("work"), live.clone()).unwrap();
        assert!(stage.plan_removal(Path::new("mods/old.jar")).unwrap());
        assert!(live.join("mods/old.jar").exists());
        assert!(stage
            .installed_file(Path::new("mods/old.jar"))
            .unwrap()
            .is_none());
        assert_eq!(
            crate::modpack::integrity::hash_reader(
                stage
                    .installed_file(Path::new("mods/keep.jar"))
                    .unwrap()
                    .unwrap()
            )
            .unwrap(),
            crate::modpack::integrity::hash_file(&live.join("mods/keep.jar")).unwrap()
        );
        assert!(!stage.tree.join("mods").exists());
        fs::write(stage.tree.join("instance.json"), b"metadata").unwrap();
        stage.publish().unwrap();
        assert!(!live.join("mods/old.jar").exists());
        assert_eq!(fs::read(live.join("mods/keep.jar")).unwrap(), b"keep");
    }

    #[test]
    fn update_cannot_publish_its_delta_as_a_new_instance() {
        let root = tempfile::tempdir().unwrap();
        let live = root.path().join("live");
        fs::create_dir(&live).unwrap();
        let stage = InstallStage::new(&root.path().join("work"), live.clone()).unwrap();
        fs::write(stage.tree.join("instance.json"), b"new").unwrap();
        match fs::rename(&live, root.path().join("moved")) {
            Ok(()) => {
                assert!(stage.publish().is_err());
                assert!(!live.exists());
            }
            Err(error) if cfg!(windows) => {
                assert!(matches!(error.raw_os_error(), Some(5 | 32)));
                assert!(live.exists());
            }
            Err(error) => panic!("{error}"),
        }
    }

    #[test]
    fn a_linked_resourcepack_directory_is_not_treated_as_missing() {
        let root = tempfile::tempdir().unwrap();
        let live = root.path().join("live");
        let outside = root.path().join("outside");
        fs::create_dir(&live).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("pack.zip"), b"outside").unwrap();
        let linked = live.join("resourcepacks");

        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, &linked).unwrap();
        #[cfg(windows)]
        {
            let created = std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command",
                    "New-Item -ItemType Junction -Path $env:LK_TEST_JUNCTION -Target $env:LK_TEST_JUNCTION_TARGET -ErrorAction Stop | Out-Null"])
                .env("LK_TEST_JUNCTION", &linked)
                .env("LK_TEST_JUNCTION_TARGET", &outside)
                .status().unwrap();
            assert!(created.success());
        }

        let mut stage = InstallStage::new(&root.path().join("work"), live).unwrap();
        let rel = Path::new("resourcepacks/pack.zip");
        assert!(stage
            .source_file(rel)
            .unwrap_err()
            .to_string()
            .contains("INSTANCE_PATH_UNSAFE"));
        assert!(stage.installed_file(rel).is_err());
        assert!(stage.plan_removal(rel).is_err());
        fs::create_dir(stage.tree.join("resourcepacks")).unwrap();
        fs::write(stage.tree.join(rel), b"new").unwrap();
        fs::write(stage.tree.join("instance.json"), b"new metadata").unwrap();
        assert!(stage.publish().is_err());
        assert_eq!(fs::read(outside.join("pack.zip")).unwrap(), b"outside");
    }
}
