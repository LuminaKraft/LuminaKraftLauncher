//! Persist the launcher's stdout/stderr to a file.
//!
//! Release builds on Windows have no console (`windows_subsystem = "windows"`), so every
//! `println!`/`eprintln!` in the backend was lost and there was no way to help a player
//! after a failed install. Instead of rewriting ~200 print calls, we point the process's
//! stdout/stderr at `<data_dir>/LKLauncher/logs/launcher.log`. The previous session is kept
//! as `launcher.old.log` so a crash that closed the launcher can still be inspected.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

/// `<data_dir>/LKLauncher/logs`
pub fn logs_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("LKLauncher").join("logs"))
}

/// Rotate the previous log and redirect stdout/stderr into a fresh one.
/// Failures are ignored: logging must never stop the launcher from starting.
pub fn init() {
    let Some(dir) = logs_dir() else { return };
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let current = dir.join("launcher.log");
    if current.exists() {
        let _ = fs::rename(&current, dir.join("launcher.old.log"));
    }
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&current) else { return };

    let _ = writeln!(
        file,
        "=== LuminaKraft Launcher v{} | {} {} | started {} ===",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
    );

    redirect_std_streams(file);
}

#[cfg(windows)]
fn redirect_std_streams(file: File) {
    use std::os::windows::io::IntoRawHandle;

    // Rust's stdout/stderr look up the process std handle on every write, so replacing
    // the handle is enough for all existing println!/eprintln! calls to land in the file.
    extern "system" {
        fn SetStdHandle(n_std_handle: u32, handle: *mut core::ffi::c_void) -> i32;
    }
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;

    let Ok(err_file) = file.try_clone() else { return };
    // The handles are intentionally leaked: they must live for the whole process.
    let out = file.into_raw_handle();
    let err = err_file.into_raw_handle();
    unsafe {
        SetStdHandle(STD_OUTPUT_HANDLE, out);
        SetStdHandle(STD_ERROR_HANDLE, err);
    }
}

#[cfg(unix)]
fn redirect_std_streams(file: File) {
    use std::os::unix::io::IntoRawFd;

    extern "C" {
        fn dup2(oldfd: i32, newfd: i32) -> i32;
    }
    let fd = file.into_raw_fd();
    unsafe {
        dup2(fd, 1);
        dup2(fd, 2);
    }
}
