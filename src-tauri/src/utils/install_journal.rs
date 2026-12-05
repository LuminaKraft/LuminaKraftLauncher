use super::instance_fs::{self, Directory};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{self, Write},
    path::{Path, PathBuf},
};

const MARKER: &str = "owner.json";
const JOURNAL: &str = "publish.json";
const COMMIT: &str = "committed";
const ROLLED_BACK: &str = "rolled-back";
const WORK: &str = "operations";
const LEASES: &str = "operation-locks";
const FORMAT: u32 = 1;

fn recovery_message(path: &Path) -> String {
    format!("INSTANCE_RECOVERY_REQUIRED: {}", serde_json::Value::String(path.to_string_lossy().into_owned()))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Owner {
    format: u32,
    operation: String,
    directory: String,
    instance: Option<String>,
    live: Option<PathBuf>,
}

fn work_root(parent: &Path, create: bool) -> Result<(PathBuf, Directory)> {
    let base = parent.parent().context("Missing workspace parent")?;
    let name = parent
        .file_name()
        .context("Missing workspace directory name")?;
    let canonical = base.canonicalize()?;
    let root = Directory::root(&canonical)?.dir(Path::new(name), create)?;
    Ok((canonical.join(name), root))
}

pub(crate) struct Workspace {
    pub path: PathBuf,
    root: PathBuf,
    owner: Owner,
    lease: Option<File>,
    cleaned: std::sync::atomic::AtomicBool,
}

fn optional<T>(result: io::Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn read_json<T: serde::de::DeserializeOwned>(dir: &Directory, name: &str) -> Result<Option<T>> {
    optional(dir.read(Path::new(name)))?
        .map(|file| serde_json::from_reader(file).with_context(|| format!("Reading {name}")))
        .transpose()
}

fn write_json(dir: &Directory, path: &Path, name: &str, data: &impl Serialize) -> Result<()> {
    let mut temporary = tempfile::NamedTempFile::new_in(path)?;
    serde_json::to_writer(temporary.as_file_mut(), data)?;
    temporary.as_file_mut().flush()?;
    temporary.as_file().sync_all()?;
    temporary.persist_noclobber(path.join(name))?;
    dir.sync()?;
    Ok(())
}

impl Workspace {
    pub fn new(parent: &Path, instance: Option<(&str, &Path)>) -> Result<Self> {
        let (parent, root) = work_root(parent, true)?;
        let operations = root.dir(Path::new(WORK), true)?;
        let leases = root.dir(Path::new(LEASES), true)?;
        let work = tempfile::Builder::new()
            .prefix("install-")
            .rand_bytes(18)
            .tempdir_in(parent.join(WORK))?;
        let id = work
            .path()
            .file_name()
            .and_then(|name| name.to_str())
            .context("Operation ID")?;
        let lease = leases.lock_file(Path::new(id))?;
        lease.try_lock()?;
        let dir = operations.dir(Path::new(id), false)?;
        let owner = Owner {
            format: FORMAT,
            operation: id.to_owned(),
            directory: dir.identity()?,
            instance: instance.map(|(id, _)| id.to_owned()),
            live: instance.map(|(_, live)| live.to_owned()),
        };
        write_json(&dir, work.path(), MARKER, &owner)?;
        operations.sync()?;
        leases.sync()?;
        Ok(Self {
            path: work.keep(),
            root: parent,
            owner,
            lease: Some(lease),
            cleaned: false.into(),
        })
    }

    fn dir(&self) -> Result<Directory> {
        let (_, root) = work_root(&self.root, false)?;
        let dir = root.dir(&Path::new(WORK).join(&self.owner.operation), false)?;
        ensure!(
            dir.identity()? == self.owner.directory,
            "Workspace identity changed"
        );
        Ok(dir)
    }

    fn prepare(&self, journal: &Journal) -> Result<()> {
        write_json(&self.dir()?, &self.path, JOURNAL, journal)
    }

    fn commit(&self) -> Result<()> {
        write_json(&self.dir()?, &self.path, COMMIT, &self.owner.operation)
    }

    fn cleanup(&self) -> Result<()> {
        let (_, root) = work_root(&self.root, false)?;
        let operations = root.dir(Path::new(WORK), false)?;
        for attempt in 0..3 {
            match operations.clean_owned_dir(
                Path::new(&self.owner.operation),
                &self.owner.directory,
                &[JOURNAL, COMMIT, ROLLED_BACK, MARKER],
            ) {
                Ok(()) => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error)
                    if cfg!(windows)
                        && attempt < 2
                        && matches!(error.raw_os_error(), Some(5 | 32 | 33)) =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(25 * (attempt + 1)));
                }
                Err(error) => return Err(error.into()),
            }
        }
        unreachable!()
    }

    pub fn finish(self) {
        self.finish_cleanup();
    }

    fn finish_cleanup(&self) {
        match self.cleanup() {
            Ok(()) => self
                .cleaned
                .store(true, std::sync::atomic::Ordering::Relaxed),
            Err(error) => eprintln!(
                "Could not clean operation {} at {}: {error:#}",
                self.owner.operation,
                self.path.display()
            ),
        }
    }

    pub fn recover(&self, store: &Directory) -> Result<()> {
        let dir = self.dir()?;
        let journal = read_json::<Journal>(&dir, JOURNAL)?;
        ensure!(self.owner.instance.is_some() || journal.is_none(), "Unowned workspace cannot recover an instance");
        let terminal =
            read_json::<String>(&dir, COMMIT)?.or(read_json::<String>(&dir, ROLLED_BACK)?);
        if let Some(terminal) = terminal {
            ensure!(terminal == self.owner.operation, "Invalid terminal marker");
        } else if let Some(journal) = journal {
            let live = self
                .owner
                .live
                .as_deref()
                .context("Missing recovery destination")?;
            ensure!(
                journal.live == live && instance_fs::relative(live),
                "Journal destination mismatch"
            );
            journal.rollback(store, &dir)?;
            write_json(&dir, &self.path, ROLLED_BACK, &self.owner.operation)?;
        }
        drop(dir);
        self.finish_cleanup();
        Ok(())
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        if !*self.cleaned.get_mut() {
            if let Ok(dir) = self.dir() {
                let unpublished = matches!(dir.read(Path::new(JOURNAL)), Err(error) if error.kind() == io::ErrorKind::NotFound);
                drop(dir);
                if unpublished {
                    self.finish_cleanup();
                }
            }
        }
        if *self.cleaned.get_mut() {
            let Some(lease) = self.lease.take() else {
                return;
            };
            let identity = instance_fs::identity(&lease);
            drop(lease);
            let retire = || -> Result<()> {
                let (_, root) = work_root(&self.root, false)?;
                let locks = root.dir(Path::new(LEASES), false)?;
                locks.retire_regular(Path::new(&self.owner.operation), &identity?)?;
                Ok(())
            };
            if let Err(error) = retire() {
                eprintln!(
                    "Could not retire operation lock {}: {error:#}",
                    self.owner.operation
                );
            }
        }
    }
}

/// Run under the instance guard, before resolving a directory from mutable instance.json.
pub fn recover_for(parent: &Path, instance: Option<&str>, store: &Directory) -> Result<()> {
    let (parent, root) = match work_root(parent, false) {
        Ok(root) => root,
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::NotFound) =>
        {
            return Ok(())
        }
        Err(error) => return Err(error),
    };
    let Some(operations) = optional(root.dir(Path::new(WORK), false))? else {
        return Ok(());
    };
    let leases = root.dir(Path::new(LEASES), false)?;
    for entry in operations.names()? {
        let Some(id) = entry.to_str().filter(|id| id.starts_with("install-")) else {
            eprintln!(
                "Preserving unrecognized install workspace: {}",
                parent.join(WORK).join(entry).display()
            );
            continue;
        };
        let path = Path::new(id);
        let dir = match operations.dir(path, false) {
            Ok(dir) => dir,
            Err(error) => {
                eprintln!("Leaving unrecognized install workspace {id}: {error}");
                continue;
            }
        };
        let owner = match read_json::<Owner>(&dir, MARKER) {
            Ok(Some(owner))
                if owner.format == FORMAT
                    && owner.operation == id
                    && owner.directory == dir.identity()? =>
            {
                owner
            }
            Ok(_) => {
                eprintln!("Preserving install workspace {id} without a valid ownership marker");
                continue;
            }
            Err(error) => {
                eprintln!("Leaving unrecognized install workspace {id}: {error:#}");
                continue;
            }
        };
        if owner.instance.as_deref() != instance {
            continue;
        }
        // Reading the marker proves association; the external lease proves it is inactive.
        let Some(lease) = optional(leases.existing_lock_file(path))? else {
            eprintln!("Leaving install workspace {id} without an ownership lock");
            continue;
        };
        match lease.try_lock() {
            Ok(()) => (),
            Err(std::fs::TryLockError::WouldBlock) => continue,
            Err(error) => return Err(error.into()),
        }
        drop(dir);
        let workspace = Workspace {
            path: parent.join(WORK).join(id),
            root: parent.clone(),
            owner,
            lease: Some(lease),
            cleaned: false.into(),
        };
        let _publication = workspace.owner.instance.as_ref()
            .map(|_| publication_locks(store, &workspace.owner)).transpose()?;
        workspace
            .recover(store)
            .with_context(|| recovery_message(&workspace.path))?;
    }
    Ok(())
}

fn publication_locks(store: &Directory, owner: &Owner) -> Result<(File, File)> {
    let id = owner.instance.as_deref().context("Missing publication instance ID")?;
    let live = owner.live.as_deref().context("Missing publication destination")?;
    let parent = store.dir(live.parent().context("Missing publication parent")?, false)?;
    let id_lock = crate::filesystem::id_metadata_lock(store, id)?;
    id_lock.lock()?;
    let folder = crate::filesystem::folder_metadata_lock(store, &parent, live.file_name().context("Missing publication folder")?)?;
    folder.lock()?;
    Ok((id_lock, folder))
}

pub fn check_movable(parent: &Path) -> Result<()> {
    let (_, root) = match work_root(parent, false) {
        Ok(root) => root,
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::NotFound) =>
        {
            return Ok(())
        }
        Err(error) => return Err(error),
    };
    let Some(operations) = optional(root.dir(Path::new(WORK), false))? else {
        return Ok(());
    };
    for entry in operations.names()? {
        let dir = operations.dir(Path::new(&entry), false)?;
        if optional(dir.read(Path::new(JOURNAL)))?.is_some()
            && read_json::<String>(&dir, COMMIT)?.as_deref() != entry.to_str()
            && read_json::<String>(&dir, ROLLED_BACK)?.as_deref() != entry.to_str()
        {
            bail!("{}", recovery_message(&parent.join(WORK).join(entry)));
        }
    }
    Ok(())
}

pub fn recover_on_start() -> Result<()> {
    let root = crate::filesystem::get_launcher_data_dir()?;
    let store = Directory::root(&root)?;
    let _lock = crate::launcher::lock_store(&store, &root)?;
    let parent = root.join("temp");
    recover_for(&parent, None, &store)?;
    let Some(operations) = optional(store.dir(&Path::new("temp").join(WORK), false))? else {
        return Ok(());
    };
    let mut ids = BTreeSet::new();
    for entry in operations.names()? {
        let Ok(dir) = operations.dir(Path::new(&entry), false) else {
            continue;
        };
        if let Ok(Some(owner)) = read_json::<Owner>(&dir, MARKER) {
            if owner.format == FORMAT
                && owner.directory == dir.identity()?
                && entry.to_str() == Some(&owner.operation)
            {
                ids.extend(owner.instance);
            }
        }
    }
    for id in ids {
        if let Err(error) = crate::launcher::InstallGuard::acquire(&id) {
            eprintln!("Installer startup recovery for {id}: {error:#}");
        }
    }
    Ok(())
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Stamp {
    identity: String,
    sha256: String,
}

fn stamp(dir: &Directory, path: &Path, sync: bool) -> Result<Option<Stamp>> {
    let file = if sync {
        dir.read_for_sync(path)
    } else {
        dir.read(path)
    };
    optional(file)?
        .map(|mut file| {
            if sync {
                file.sync_all()?;
            }
            let identity = instance_fs::identity(&file)?;
            let mut digest = Sha256::new();
            io::copy(&mut file, &mut digest)?;
            Ok(Stamp {
                identity,
                sha256: hex::encode(digest.finalize()),
            })
        })
        .transpose()
}

#[derive(Deserialize, Serialize)]
struct FileChange {
    path: PathBuf,
    original: Option<Stamp>,
    incoming: Option<Stamp>,
}

#[derive(Deserialize, Serialize)]
struct DirectoryChange {
    path: PathBuf,
    staged: PathBuf,
    identity: String,
}

#[derive(Deserialize, Serialize)]
struct Journal {
    live: PathBuf,
    operation: Plan,
}

#[derive(Deserialize, Serialize)]
enum Plan {
    New {
        identity: String,
        files: BTreeMap<PathBuf, Stamp>,
        dirs: BTreeSet<PathBuf>,
    },
    Update {
        identity: String,
        dirs: Vec<DirectoryChange>,
        files: Vec<FileChange>,
    },
}

const TREE: &str = "instance";
const PREVIOUS: &str = "previous";
const CREATED: &str = "created-dirs";

fn snapshot(
    dir: &Directory,
    path: &Path,
    sync: bool,
    files: &mut BTreeMap<PathBuf, Stamp>,
    dirs: &mut BTreeSet<PathBuf>,
) -> Result<()> {
    let parent = dir.dir(path, false)?;
    for entry in parent.names()? {
        let path = path.join(entry);
        match dir.dir(&path, false) {
            Ok(_) => {
                dirs.insert(path.clone());
                snapshot(dir, &path, sync, files, dirs)?;
            }
            Err(_) => {
                let info = stamp(dir, &path, sync)?
                    .context("File disappeared while inspecting installation")?;
                files.insert(path, info);
            }
        }
    }
    if sync {
        parent.sync()?;
    }
    Ok(())
}

impl Journal {
    pub fn plan(
        work: &Workspace,
        store: &Directory,
        existing: Option<&str>,
        removals: &BTreeMap<PathBuf, String>,
        originals: &BTreeMap<PathBuf, Option<String>>,
    ) -> Result<Self> {
        let live = work
            .owner
            .live
            .clone()
            .context("Missing publication destination")?;
        let private = work.dir()?;
        let stage = private.dir(Path::new(TREE), false)?;
        let mut staged = BTreeMap::new();
        let mut dirs = BTreeSet::new();
        snapshot(&stage, Path::new(""), true, &mut staged, &mut dirs)?;
        ensure!(
            staged.contains_key(Path::new("instance.json")),
            "Staging is missing instance.json"
        );
        let Some(existing) = existing else {
            return Ok(Self {
                live,
                operation: Plan::New {
                    identity: stage.identity()?,
                    files: staged,
                    dirs,
                },
            });
        };
        let source = store.dir(&live, false)?;
        ensure!(source.identity()? == existing, "Instance directory changed");
        let mut candidates: BTreeSet<_> = staged.keys().chain(removals.keys()).cloned().collect();
        let metadata = PathBuf::from("instance.json");
        candidates.remove(&metadata);
        let previous = private.dir(Path::new(PREVIOUS), true)?;
        let empty_dirs = private.dir(Path::new(CREATED), true)?;
        let mut new_dirs = Vec::new();
        let mut planned_dirs = BTreeSet::new();
        let mut changes = Vec::new();
        for path in candidates.into_iter().chain([metadata]) {
            if crate::modpack::is_personal_directory_file(&path) {
                continue;
            }
            let original = stamp(&source, &path, false)?;
            if let Some(expected) = originals.get(&path) {
                ensure!(
                    original.as_ref().map(|value| &value.sha256) == expected.as_ref(),
                    "Instance file changed after planning: {}", path.display()
                );
            }
            if let Some(expected) = removals.get(&path) {
                ensure!(
                    original
                        .as_ref()
                        .is_some_and(|stamp| stamp.sha256 == *expected),
                    "Instance file changed during install: {}",
                    path.display()
                );
            }
            let incoming = staged.remove(&path);
            if crate::modpack::is_player_settings_file(&path)
                && (original.is_some() || incoming.is_none())
            {
                continue;
            }
            if original.is_some() {
                previous.dir(path.parent().unwrap(), true)?;
            }
            if incoming.is_some() {
                let mut parents: Vec<_> = path
                    .ancestors()
                    .skip(1)
                    .filter(|p| !p.as_os_str().is_empty())
                    .collect();
                parents.reverse();
                for parent in parents {
                    if planned_dirs.insert(parent.to_owned())
                        && optional(source.dir(parent, false))?.is_none()
                    {
                        let placeholder = PathBuf::from(new_dirs.len().to_string());
                        let dir = empty_dirs.dir(&placeholder, true)?;
                        new_dirs.push(DirectoryChange {
                            path: parent.to_owned(),
                            staged: placeholder,
                            identity: dir.identity()?,
                        });
                    }
                }
            }
            changes.push(FileChange {
                path,
                original,
                incoming,
            });
        }
        Ok(Self {
            live,
            operation: Plan::Update {
                identity: source.identity()?,
                dirs: new_dirs,
                files: changes,
            },
        })
    }

    pub fn apply(&self, store: &Directory, work: &Workspace) -> Result<()> {
        let private = work.dir()?;
        match &self.operation {
            Plan::New { .. } => {
                private.rename(Path::new(TREE), store, &self.live)?;
                #[cfg(test)]
                tests::checkpoint("new");
            }
            Plan::Update {
                identity,
                dirs,
                files,
            } => {
                let live = store.dir(&self.live, false)?;
                ensure!(&live.identity()? == identity, "Instance directory changed");
                let new_dirs = private.dir(Path::new(CREATED), false)?;
                let previous = private.dir(Path::new(PREVIOUS), false)?;
                let stage = private.dir(Path::new(TREE), false)?;
                for dir in dirs {
                    new_dirs.rename(&dir.staged, &live, &dir.path)?;
                }
                for step in files {
                    let path = &step.path;
                    ensure!(
                        stamp(&live, path, false)? == step.original,
                        "Instance file changed: {}",
                        path.display()
                    );
                    if step.original.is_some() {
                        live.rename(path, &previous, path)?;
                        ensure!(
                            stamp(&previous, path, false)? == step.original,
                            "Original changed during publication"
                        );
                        #[cfg(test)]
                        tests::checkpoint("backup");
                    }
                    if step.incoming.is_some() {
                        stage.rename(path, &live, path)?;
                        ensure!(
                            stamp(&live, path, false)? == step.incoming,
                            "Published file changed"
                        );
                        #[cfg(test)]
                        tests::checkpoint("replace");
                    }
                }
            }
        }
        Ok(())
    }

    fn rollback(&self, store: &Directory, private: &Directory) -> Result<()> {
        match &self.operation {
            Plan::New {
                identity,
                files,
                dirs,
            } => {
                if let Some(live) = optional(store.dir(&self.live, false))? {
                    ensure!(
                        &live.identity()? == identity,
                        "Conflicting instance directory"
                    );
                    let mut actual_files = BTreeMap::new();
                    let mut actual_dirs = BTreeSet::new();
                    snapshot(
                        &live,
                        Path::new(""),
                        false,
                        &mut actual_files,
                        &mut actual_dirs,
                    )?;
                    ensure!(
                        &actual_files == files && &actual_dirs == dirs,
                        "Published instance has changed"
                    );
                    drop(live);
                    store.rename(&self.live, private, Path::new(TREE))?;
                }
            }
            Plan::Update {
                identity,
                dirs,
                files,
            } => {
                let live = store.dir(&self.live, false)?;
                ensure!(&live.identity()? == identity, "Instance directory changed");
                let new_dirs = private.dir(Path::new(CREATED), false)?;
                let previous = private.dir(Path::new(PREVIOUS), false)?;
                let stage = private.dir(Path::new(TREE), false)?;
                for step in files.iter().rev() {
                    let path = &step.path;
                    let backup = stamp(&previous, path, false)?;
                    let found = stamp(&live, path, false)?;
                    if backup.is_none() && found == step.original {
                        continue;
                    }
                    ensure!(
                        backup == step.original,
                        "Conflicting backup at {}",
                        path.display()
                    );
                    if found.is_some() {
                        ensure!(
                            found == step.incoming,
                            "Conflicting live file at {}",
                            path.display()
                        );
                        stage.dir(path.parent().unwrap(), true)?;
                        live.rename(path, &stage, path)?;
                    }
                    if backup.is_some() {
                        previous.rename(path, &live, path)?;
                        #[cfg(test)]
                        tests::checkpoint("restore");
                    }
                }
                for dir in dirs.iter().rev() {
                    if let Some(created) = optional(live.dir(&dir.path, false))? {
                        ensure!(
                            created.identity()? == dir.identity && created.names()?.is_empty(),
                            "Conflicting directory at {}",
                            dir.path.display()
                        );
                        drop(created);
                        live.rename(&dir.path, &new_dirs, &dir.staged)?;
                    }
                }
            }
        }
        Ok(())
    }
}

pub(super) fn publish(
    workspace: &Workspace,
    store: &Directory,
    existing: Option<&str>,
    removals: &BTreeMap<PathBuf, String>,
    originals: &BTreeMap<PathBuf, Option<String>>,
    check_space: bool,
    validate: impl FnOnce(&Directory) -> Result<()>,
) -> Result<()> {
    let journal = Journal::plan(workspace, store, existing, removals, originals)?;
    if check_space {
        // Backups are renamed on the same volume. Reserve blocks for the journal and terminal metadata.
        let journal_bytes = serde_json::to_vec(&journal)?.len() as u64;
        crate::launcher::check_operation_space(&workspace.path, journal_bytes.saturating_add(64 * 1024))?;
    }
    workspace.prepare(&journal)?;
    let _publication = publication_locks(store, &workspace.owner)?;
    #[cfg(test)]
    tests::checkpoint("prepared");
    if let Err(error) = journal
        .apply(store, workspace)
        .and_then(|()| {
            #[cfg(test)]
            tests::checkpoint("validate");
            let live = store.dir(&journal.live, false)?;
            validate(&live)
        })
        .and_then(|()| workspace.commit())
    {
        match workspace.recover(store) {
            Ok(()) => bail!("Publishing instance: {error:#}"),
            Err(rollback) => {
                eprintln!("Publication failed: {error:#}; recovery failed: {rollback:#}");
                return Err(rollback.context(recovery_message(&workspace.path)));
            }
        }
    }
    #[cfg(test)]
    tests::checkpoint("commit");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };

    const STEP: &str = "LK_TEST_JOURNAL_STEP";
    const ROOT: &str = "LK_TEST_JOURNAL_ROOT";
    const LIVE: &str = "LK_TEST_JOURNAL_LIVE";
    const CHILD: &str = "utils::install_journal::tests::interruption_child";

    pub(super) fn checkpoint(step: &str) {
        if std::env::var(STEP).as_deref() == Ok(step) {
            let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
            fs::write(root.join("checkpoint"), step).unwrap();
            loop {
                std::thread::park_timeout(Duration::from_secs(1));
            }
        }
    }

    #[test]
    fn interruption_child() {
        let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else {
            return;
        };
        let store = Directory::root(&root).unwrap();
        let parent = root.join("temp");
        if std::env::var(STEP).as_deref() == Ok("restore") {
            recover_for(&parent, Some("fixture"), &store).unwrap();
            return;
        }
        let destination = std::env::var_os(LIVE).map_or_else(|| PathBuf::from("live"), PathBuf::from);
        let live = destination.as_path();
        let workspace = Workspace::new(&parent, Some(("fixture", live))).unwrap();
        let tree = workspace.path.join(TREE);
        fs::create_dir_all(tree.join("mods/new-group")).unwrap();
        fs::write(tree.join("mods/game.jar"), b"new").unwrap();
        fs::write(tree.join("mods/new-group/add.jar"), b"add").unwrap();
        fs::create_dir_all(tree.join("saves/world")).unwrap();
        fs::write(tree.join("saves/world/level.dat"), b"pack level").unwrap();
        fs::write(tree.join("saves/world/new.dat"), b"pack addition").unwrap();
        fs::write(tree.join("instance.json"), b"new metadata").unwrap();
        let source = optional(store.dir(live, false))
            .unwrap()
            .map(|dir| dir.identity().unwrap());
        checkpoint("download");
        publish(&workspace, &store, source.as_deref(), &BTreeMap::new(), &BTreeMap::new(), false, |_| Ok(())).unwrap();
        workspace.finish();
    }

    struct PausedPublication(std::process::Child);

    impl Drop for PausedPublication {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn pause(root: &Path, live: &Path, step: &str) -> PausedPublication {
        let checkpoint = root.join("checkpoint");
        if checkpoint.is_file() {
            fs::remove_file(&checkpoint).unwrap();
        }
        let mut child = PausedPublication(Command::new(std::env::current_exe().unwrap())
            .args(["--exact", CHILD, "--nocapture"])
            .env(ROOT, root)
            .env(STEP, step)
            .env(LIVE, live)
            .stdout(Stdio::inherit())
            .spawn()
            .unwrap());
        let deadline = Instant::now() + Duration::from_secs(15);
        while !checkpoint.exists() {
            assert!(
                child.0.try_wait().unwrap().is_none(),
                "Child exited before {step}"
            );
            if Instant::now() > deadline {
                panic!("Timed out waiting for {step}");
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        child
    }

    fn interrupt(root: &Path, step: &str) {
        let _child = pause(root, Path::new("live"), step);
        let store = Directory::root(root).unwrap();
        if step != "download" {
            assert_eq!(
                crate::filesystem::required_metadata_lock(&crate::filesystem::id_metadata_lock(&store, "fixture").unwrap())
                    .unwrap_err()
                    .to_string(),
                "INSTALL_IN_PROGRESS"
            );
        }
        if step == "backup" {
            assert!(check_movable(&root.join("temp"))
                .unwrap_err()
                .to_string()
                .contains("INSTANCE_RECOVERY_REQUIRED"));
        }
        recover_for(&root.join("temp"), Some("fixture"), &store).unwrap();
        assert_eq!(
            fs::read_dir(root.join("temp/operations")).unwrap().count(),
            1,
            "Recovery must not touch the live child workspace at {step}"
        );
    }

    #[tokio::test]
    async fn another_pack_can_read_and_publish_while_first_pack_is_paused() {
        for step in ["backup", "new"] {
            let fixture = tempfile::tempdir().unwrap();
            let root = fixture.path();
            let live = Path::new("instances/legacy-fixture");
            let other = root.join("instances/other");
            fs::create_dir_all(&other).unwrap();
            let make_metadata = |id: &str, version: &str| crate::filesystem::create_instance_metadata(
                id.into(), format!("Pack {id}"), version.into(), "vanilla".into(), "".into(), "1.21".into(),
            );
            fs::write(other.join("instance.json"), serde_json::to_vec(&make_metadata("other", "1")).unwrap()).unwrap();
            if step == "backup" {
                fs::create_dir_all(root.join(live).join("mods")).unwrap();
                fs::write(root.join(live).join("mods/game.jar"), b"original").unwrap();
                fs::write(root.join(live).join("instance.json"), serde_json::to_vec(&make_metadata("fixture", "1")).unwrap()).unwrap();
            }
            let child = pause(root, live, step);
            crate::paths::TEST_ROOT.scope(root.to_owned(), async {
                use crate::{filesystem, launcher::InstallGuard, utils::install_stage::InstallStage};
                let same = filesystem::get_instance_metadata("fixture").await.unwrap_err();
                assert_eq!(same.to_string(), "INSTALL_IN_PROGRESS");
                assert!(matches!(InstallGuard::acquire("fixture"), Err(error) if error.to_string() == "INSTALL_IN_PROGRESS"));
                let direct_alias = filesystem::get_instance_metadata("legacy-fixture").await.unwrap_err();
                assert_eq!(direct_alias.to_string(), "INSTALL_IN_PROGRESS");
                assert_eq!(filesystem::list_instances().await.unwrap_err().to_string(), "INSTALL_IN_PROGRESS");
                assert_eq!(filesystem::get_instance_metadata("other").await.unwrap().unwrap().version, "1");
                let _guard = InstallGuard::acquire("other").unwrap();
                let stage = InstallStage::for_instance(&root.join("temp"), other.clone(), "other").unwrap();
                fs::write(stage.tree.join("instance.json"), serde_json::to_vec(&make_metadata("other", "2")).unwrap()).unwrap();
                stage.publish().unwrap();
                assert_eq!(filesystem::get_instance_metadata("other").await.unwrap().unwrap().version, "2");
            }).await;
            drop(child);
            let store = Directory::root(root).unwrap();
            recover_for(&root.join("temp"), Some("fixture"), &store).unwrap();
            if step == "backup" {
                assert_eq!(fs::read(root.join(live).join("mods/game.jar")).unwrap(), b"original");
            } else {
                assert!(!root.join(live).exists());
            }
        }
    }

    #[test]
    fn interrupted_publication_restores_old_files_and_personal_data() {
        for step in ["download", "prepared", "backup", "replace", "validate", "commit"] {
            let root = tempfile::tempdir().unwrap();
            let live = root.path().join("live");
            fs::create_dir_all(live.join("mods")).unwrap();
            fs::create_dir_all(live.join("saves/world")).unwrap();
            fs::write(live.join("mods/game.jar"), b"original").unwrap();
            fs::write(live.join("mods/personal.jar"), b"personal").unwrap();
            fs::write(live.join("saves/world/level.dat"), b"world").unwrap();
            fs::write(live.join("options.txt"), b"keybinds").unwrap();
            fs::write(live.join("instance.json"), b"old metadata").unwrap();
            interrupt(root.path(), step);
            if step == "replace" {
                interrupt(root.path(), "restore");
            }
            let store = Directory::root(root.path()).unwrap();
            for _ in 0..2 {
                recover_for(&root.path().join("temp"), Some("fixture"), &store).unwrap();
            }
            let committed = step == "commit";
            assert_eq!(
                fs::read(live.join("mods/game.jar")).unwrap(),
                if committed {
                    &b"new"[..]
                } else {
                    &b"original"[..]
                }
            );
            assert_eq!(
                fs::read(live.join("instance.json")).unwrap(),
                if committed {
                    b"new metadata"
                } else {
                    b"old metadata"
                }
            );
            assert_eq!(live.join("mods/new-group").exists(), committed);
            assert!(!live.join("saves/world/new.dat").exists());
            assert_eq!(
                fs::read(live.join("mods/personal.jar")).unwrap(),
                b"personal"
            );
            assert_eq!(
                fs::read(live.join("saves/world/level.dat")).unwrap(),
                b"world"
            );
            assert_eq!(fs::read(live.join("options.txt")).unwrap(), b"keybinds");
            assert_eq!(
                fs::read_dir(root.path().join("temp/operations"))
                    .unwrap()
                    .count(),
                0
            );
        }
    }

    #[test]
    fn interrupted_new_install_is_unpublished() {
        let root = tempfile::tempdir().unwrap();
        interrupt(root.path(), "new");
        let store = Directory::root(root.path()).unwrap();
        let parent = root.path().join("temp");
        let unknown = parent.join("operations/install-unknown");
        fs::create_dir(&unknown).unwrap();
        fs::write(unknown.join("personal.part"), b"unknown").unwrap();
        recover_for(&parent, Some("fixture"), &store).unwrap();
        assert!(!root.path().join("live").exists());
        assert_eq!(fs::read(unknown.join("personal.part")).unwrap(), b"unknown");
    }

    #[cfg(windows)]
    #[test]
    fn abandoned_workspace_with_a_locked_partial_is_recovered_later() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = tempfile::tempdir().unwrap();
        let store = Directory::root(root.path()).unwrap();
        let parent = root.path().join("temp");
        let workspace = Workspace::new(&parent, None).unwrap();
        let work = workspace.path.clone();
        let partial = work.join("pack.zip.part");
        fs::write(&partial, b"partial bytes").unwrap();
        let locked = File::options()
            .read(true)
            .share_mode(0)
            .open(&partial)
            .unwrap();
        drop(workspace);
        assert!(work.join(MARKER).is_file() && partial.is_file());
        recover_for(&parent, None, &store).unwrap();
        assert!(partial.is_file());
        drop(locked);
        recover_for(&parent, None, &store).unwrap();
        assert!(!work.exists());
    }

    #[test]
    fn updating_one_thousand_files_persists_a_single_plan() {
        let root = tempfile::tempdir().unwrap();
        let store = Directory::root(root.path()).unwrap();
        let live = root.path().join("live");
        fs::create_dir_all(live.join("mods")).unwrap();
        let workspace = Workspace::new(
            &root.path().join("temp"),
            Some(("fixture", Path::new("live"))),
        )
        .unwrap();
        let tree = workspace.path.join(TREE);
        fs::create_dir_all(tree.join("mods")).unwrap();
        for index in 0..1000 {
            let file = format!("mods/{index}.jar");
            fs::write(live.join(&file), b"old bytes").unwrap();
            fs::write(tree.join(&file), b"new bytes").unwrap();
        }
        fs::write(tree.join("instance.json"), b"new metadata").unwrap();
        let source = store
            .dir(Path::new("live"), false)
            .unwrap()
            .identity()
            .unwrap();
        let start = Instant::now();
        publish(&workspace, &store, Some(&source), &BTreeMap::new(), &BTreeMap::new(), false, |_| Ok(())).unwrap();
        eprintln!(
            "Published 1000 replacements and instance.json in {:?}",
            start.elapsed()
        );
        let records = fs::read_dir(&workspace.path)
            .unwrap()
            .filter_map(std::result::Result::ok)
            .filter(|entry| entry.file_name() == JOURNAL)
            .count();
        assert_eq!(records, 1);
        assert_eq!(fs::read(live.join("mods/999.jar")).unwrap(), b"new bytes");
        workspace.finish();
    }
}
