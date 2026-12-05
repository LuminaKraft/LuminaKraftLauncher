use super::instance_fs::Directory;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

const SESSIONS: &str = ".game-sessions";

#[derive(Deserialize, Serialize)]
struct Started {
    pid: u32,
    start_time: u64,
}

#[derive(Deserialize, Serialize)]
struct Session {
    uptime: u64,
    instance_dir: PathBuf,
    started: Option<Started>,
}

pub struct GameSession {
    path: PathBuf,
    data: Session,
}

fn process(pid: Pid) -> System {
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::new(),
    );
    system
}

impl GameSession {
    pub fn begin(root: &Path, id: &str, instance_dir: PathBuf) -> Result<Self> {
        let folder = Directory::root(root)?.dir(Path::new(SESSIONS), true)?;
        let session = Self {
            path: root.canonicalize()?.join(SESSIONS).join(id),
            data: Session {
                uptime: uptime()?,
                instance_dir,
                started: None,
            },
        };
        session.persist(&folder, false)?;
        Ok(session)
    }

    fn persist(&self, parent: &Directory, replace: bool) -> Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(
            self.path
                .parent()
                .context("Missing game session directory")?,
        )?;
        serde_json::to_writer(file.as_file_mut(), &self.data)?;
        file.as_file_mut().flush()?;
        file.as_file().sync_all()?;
        if replace {
            file.persist(&self.path)?;
        } else {
            file.persist_noclobber(&self.path)?;
        }
        parent.sync()?;
        Ok(())
    }

    pub fn started(&mut self, pid: Option<u32>) -> Result<()> {
        let pid = pid.context("Minecraft process ID unavailable")?;
        let system = process(Pid::from_u32(pid));
        let start = system
            .process(Pid::from_u32(pid))
            .context("Minecraft process unavailable")?;
        self.data.started = Some(Started {
            pid,
            start_time: start.start_time(),
        });
        let dir = Directory::root(
            self.path
                .parent()
                .context("Missing game session directory")?,
        )?;
        self.persist(&dir, true)
    }

    pub fn finish(self) {
        if let Err(error) = fs::remove_file(&self.path) {
            if error.kind() != io::ErrorKind::NotFound {
                eprintln!(
                    "Could not clear Minecraft session {}: {error}",
                    self.path.display()
                );
            }
        }
    }
}

fn read(store: &Directory, id: &str) -> Result<Option<Session>> {
    match store.read(&Path::new(SESSIONS).join(id)) {
        Ok(file) => Ok(Some(
            serde_json::from_reader(file).context("INSTANCE_GAME_UNVERIFIED")?,
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn rebooted(session: &Session) -> Result<bool> {
    // A boot-relative monotonic clock cannot go backwards in the same boot.
    // If the marker predates a much longer new boot, fall back to process proof.
    Ok(uptime()? < session.uptime)
}

pub fn check(store: &Directory, root: &Path, id: &str, locked: bool) -> Result<()> {
    let Some(session) = read(store, id)? else {
        return Ok(());
    };
    if locked {
        bail!("INSTANCE_RUNNING");
    }
    if !rebooted(&session)? {
        let Some(started) = &session.started else {
            bail!("INSTANCE_GAME_UNVERIFIED: {id}")
        };
        if !process_absent(started.pid)? {
            let pid = Pid::from_u32(started.pid);
            match process(pid).process(pid) {
                Some(process) if process.start_time() == 0 => {
                    bail!("INSTANCE_GAME_UNVERIFIED: {id}")
                }
                Some(process) if process.start_time() == started.start_time => {
                    bail!("INSTANCE_RUNNING")
                }
                Some(_) => (),
                None if process_absent(started.pid)? => (),
                None => bail!("INSTANCE_GAME_UNVERIFIED: {id}"),
            }
        }
    }
    fs::remove_file(root.join(SESSIONS).join(id))?;
    Ok(())
}

#[cfg(unix)]
fn uptime() -> io::Result<u64> {
    #[cfg(target_os = "linux")]
    let clock = libc::CLOCK_BOOTTIME;
    #[cfg(target_os = "macos")]
    let clock = libc::CLOCK_MONOTONIC_RAW;
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: time is a live writable timespec and clock is the OS clock constant.
    if unsafe { libc::clock_gettime(clock, &mut time) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(time.tv_sec as u64 * 1_000 + time.tv_nsec as u64 / 1_000_000)
}

#[cfg(windows)]
fn uptime() -> io::Result<u64> {
    // GetTickCount64 reports milliseconds since the system started.
    Ok(unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() })
}

pub fn check_all(store: &Directory, root: &Path) -> Result<()> {
    let sessions = match store.dir(Path::new(SESSIONS), false) {
        Ok(dir) => dir,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    for entry in sessions.names()? {
        let id = entry.to_str().context("INSTANCE_GAME_UNVERIFIED")?;
        if crate::validate_modpack_id(id).is_err() {
            continue;
        }
        check(store, root, id, false)?;
    }
    Ok(())
}

#[cfg(unix)]
fn process_absent(pid: u32) -> io::Result<bool> {
    let pid = i32::try_from(pid).map_err(io::Error::other)?;
    // Signal 0 queries existence; it never terminates the process.
    if unsafe { libc::kill(pid, 0) } == 0 {
        return Ok(false);
    }
    match io::Error::last_os_error().raw_os_error() {
        Some(libc::ESRCH) => Ok(true),
        Some(libc::EPERM) => Ok(false),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(windows)]
fn process_absent(pid: u32) -> io::Result<bool> {
    use windows_sys::Win32::{
        Foundation::{
            CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0, WAIT_TIMEOUT,
        },
        Storage::FileSystem::SYNCHRONIZE,
        System::Threading::{OpenProcess, WaitForSingleObject},
    };
    // SAFETY: this opens a read-only synchronization handle and uses it only until CloseHandle.
    // A held handle can refer to an exited process. Test its signaled state.
    let handle = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
    if !handle.is_null() {
        let state = unsafe { WaitForSingleObject(handle, 0) };
        let error = io::Error::last_os_error();
        unsafe { CloseHandle(handle) };
        return match state {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(error),
        };
    }
    match io::Error::last_os_error()
        .raw_os_error()
        .map(|code| code as u32)
    {
        Some(ERROR_INVALID_PARAMETER) => Ok(true),
        Some(ERROR_ACCESS_DENIED) => Ok(false),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn a_retained_session_blocks_updates_until_its_child_exits() {
        let root = tempfile::tempdir().unwrap();
        let store = Directory::root(root.path()).unwrap();
        let mut marker =
            GameSession::begin(root.path(), "fixture", root.path().join("live")).unwrap();
        assert!(check(&store, root.path(), "fixture", false)
            .unwrap_err()
            .to_string()
            .contains("INSTANCE_GAME_UNVERIFIED"));
        #[cfg(windows)]
        let mut child = Command::new("ping.exe")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        #[cfg(unix)]
        let mut child = Command::new("sleep")
            .arg("30")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let recorded = marker.started(Some(child.id()));
        let while_running = check(&store, root.path(), "fixture", false);
        child.kill().unwrap();
        child.wait().unwrap();
        recorded.unwrap();
        assert_eq!(while_running.unwrap_err().to_string(), "INSTANCE_RUNNING");
        check(&store, root.path(), "fixture", false).unwrap();
        assert!(!marker.path.exists());
    }
}
