//! Directory-relative access to files participating in an instance transaction.
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io,
    path::{Component, Path},
};

pub fn relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path.components().all(|part| match part {
            Component::Normal(name) => valid_name(name),
            _ => false,
        })
}

fn valid_name(name: &OsStr) -> bool {
    if !cfg!(windows) {
        return true;
    }
    let name = name.to_string_lossy();
    let stem = name.split('.').next().unwrap_or("").trim_end();
    let upper = stem.to_ascii_uppercase();
    !name.ends_with(['.', ' '])
        && !name.contains([':', '<', '>', '|', '?', '*', '"'])
        && !name.chars().any(|c| c.is_control())
        && !matches!(
            upper.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].into_iter().any(|prefix| {
            upper.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
}

pub fn invalid_path(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("INSTANCE_PATH_UNSAFE: {}", path.display()),
    )
}

pub struct Directory {
    fd: File,
    #[cfg(windows)]
    path: std::path::PathBuf,
    #[cfg(windows)]
    _parent: Option<Box<Directory>>,
}

#[derive(Clone, Copy)]
enum FileMode {
    Read,
    Sync,
    Lock,
    ExistingLock,
}

impl Directory {
    /// Only call with the configured, explicitly authorized root.
    pub fn root(path: &Path) -> io::Result<Self> {
        let canonical = path.canonicalize()?;
        let mut ancestors: Vec<_> = canonical.ancestors().filter(|p| p.has_root()).collect();
        let base = ancestors.pop().ok_or_else(|| invalid_path(path))?;
        let mut dir = native::root(base)?;
        for path in ancestors.into_iter().rev() {
            dir = dir.child(path.file_name().ok_or_else(|| invalid_path(path))?, false)?;
        }
        Ok(dir)
    }

    fn duplicate(&self) -> io::Result<Self> {
        Ok(Self {
            fd: self.fd.try_clone()?,
            #[cfg(windows)]
            path: self.path.clone(),
            #[cfg(windows)]
            _parent: self
                ._parent
                .as_deref()
                .map(Self::duplicate)
                .transpose()?
                .map(Box::new),
        })
    }

    pub fn dir(&self, path: &Path, create: bool) -> io::Result<Self> {
        if !path.as_os_str().is_empty() && !relative(path) {
            return Err(invalid_path(path));
        }
        let mut dir = self.duplicate()?;
        for name in path {
            dir = dir.child(name, create)?;
        }
        Ok(dir)
    }

    fn child(&self, name: &OsStr, create: bool) -> io::Result<Self> {
        match native::open_dir(self, name) {
            Err(error) if create && error.kind() == io::ErrorKind::NotFound => {
                match native::mkdir(self, name) {
                    Ok(()) => self.sync()?,
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
                    Err(error) => return Err(error),
                }
                native::open_dir(self, name)
            }
            result => result,
        }
    }

    fn entry<'p>(&self, path: &'p Path) -> io::Result<(Self, &'p OsStr)> {
        if !relative(path) {
            return Err(invalid_path(path));
        }
        Ok((
            self.dir(path.parent().unwrap_or(Path::new("")), false)?,
            path.file_name().unwrap(),
        ))
    }

    pub fn read(&self, path: &Path) -> io::Result<File> {
        self.file(path, FileMode::Read)
    }

    pub fn read_for_sync(&self, path: &Path) -> io::Result<File> {
        self.file(path, FileMode::Sync)
    }

    fn file(&self, path: &Path, mode: FileMode) -> io::Result<File> {
        let (dir, name) = self.entry(path)?;
        let file = native::open_file(&dir, name, mode)?;
        if file.metadata()?.is_file() {
            Ok(file)
        } else {
            Err(invalid_path(path))
        }
    }

    pub fn lock_file(&self, path: &Path) -> io::Result<File> {
        self.file(path, FileMode::Lock)
    }

    pub fn existing_lock_file(&self, path: &Path) -> io::Result<File> {
        self.file(path, FileMode::ExistingLock)
    }

    pub fn names(&self) -> io::Result<Vec<OsString>> {
        native::names(self)
    }

    pub fn identity(&self) -> io::Result<String> {
        native::identity(&self.fd)
    }

    pub fn same_volume(&self, other: &Self) -> io::Result<bool> {
        let ours = self.identity()?;
        let theirs = other.identity()?;
        Ok(ours.split_once(':').zip(theirs.split_once(':'))
            .is_some_and(|((our_volume, _), (their_volume, _))| our_volume == their_volume))
    }

    /// Alias comparison only. The caller must take the folder lock before pinning it.
    pub fn probe_child_identity(&self, name: &OsStr) -> io::Result<String> {
        let path = Path::new(name);
        if !relative(path) || path.components().count() != 1 {
            return Err(invalid_path(path));
        }
        #[cfg(unix)]
        return self.child(name, false)?.identity();
        #[cfg(windows)]
        native::probe_child_identity(self, name)
    }

    pub fn case_sensitive(&self) -> io::Result<bool> {
        native::case_sensitive(&self.fd)
    }

    pub fn rename(&self, source: &Path, dest_dir: &Self, dest: &Path) -> io::Result<()> {
        let (from, source) = self.entry(source)?;
        let (to, dest) = dest_dir.entry(dest)?;
        native::rename(&from, source, &to, dest)?;
        from.sync()?;
        to.sync()
    }

    pub fn clean_owned_dir(
        &self,
        path: &Path,
        expected: &str,
        state_files: &[&str],
    ) -> io::Result<()> {
        let (parent, name) = self.entry(path)?;
        let owned = parent.child(name, false)?;
        if owned.identity()? != expected {
            return Err(invalid_path(path));
        }
        owned.clean_children(state_files)?;
        for state in state_files {
            match native::remove(&owned, OsStr::new(state), false) {
                Ok(()) => (),
                Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                Err(error) => return Err(error),
            }
        }
        drop(owned);
        native::remove(&parent, name, true)?;
        parent.sync()
    }

    pub fn retire_regular(&self, path: &Path, expected: &str) -> io::Result<()> {
        let file = self.read(path)?;
        if native::identity(&file)? != expected {
            return Err(invalid_path(path));
        }
        drop(file);
        let (parent, name) = self.entry(path)?;
        native::remove(&parent, name, false)
    }

    fn clean_children(&self, state_files: &[&str]) -> io::Result<()> {
        for entry in self.names()? {
            if entry
                .to_str()
                .is_some_and(|name| state_files.contains(&name))
            {
                continue;
            }
            let path = Path::new(&entry);
            if !relative(path) {
                return Err(invalid_path(path));
            }
            match self.child(&entry, false) {
                Ok(dir) => {
                    dir.clean_children(&[])?;
                    drop(dir);
                    native::remove(self, &entry, true)?;
                }
                Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
                    drop(self.read(path)?);
                    native::remove(self, &entry, false)?;
                }
                Err(error) => return Err(error),
            }
        }
        self.sync()
    }

    pub fn sync(&self) -> io::Result<()> {
        // Windows does not support POSIX directory fsync. File contents and the
        // transaction journal are synced separately; recovery also checks identities.
        #[cfg(unix)]
        self.fd.sync_all()?;
        Ok(())
    }
}

pub fn identity(file: &File) -> io::Result<String> {
    native::identity(file)
}

#[cfg(unix)]
mod native {
    use super::*;
    use std::{
        ffi::{CStr, CString},
        os::{
            fd::{AsRawFd, FromRawFd, IntoRawFd},
            unix::{
                ffi::{OsStrExt, OsStringExt},
                fs::{MetadataExt, OpenOptionsExt},
            },
        },
    };

    const DIR_FLAGS: libc::c_int = libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;

    fn c_name(name: &OsStr) -> io::Result<CString> {
        CString::new(name.as_bytes()).map_err(|_| invalid_path(Path::new(name)))
    }

    pub(super) fn root(path: &Path) -> io::Result<Directory> {
        let fd = File::options()
            .read(true)
            .custom_flags(DIR_FLAGS)
            .open(path)?;
        Ok(Directory { fd })
    }

    fn open(dir: &Directory, name: &OsStr, flags: i32) -> io::Result<File> {
        let name_c = c_name(name)?;
        // The parent descriptor and NUL-terminated name live through the call.
        let fd = unsafe { libc::openat(dir.fd.as_raw_fd(), name_c.as_ptr(), flags, 0o600) };
        if fd < 0 {
            let error = io::Error::last_os_error();
            return if matches!(error.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR)) {
                Err(invalid_path(Path::new(name)))
            } else {
                Err(error)
            };
        }
        // openat returned a new descriptor owned by this File.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    pub(super) fn open_dir(dir: &Directory, name: &OsStr) -> io::Result<Directory> {
        let fd = open(dir, name, libc::O_RDONLY | DIR_FLAGS)?;
        Ok(Directory { fd })
    }

    pub(super) fn mkdir(dir: &Directory, name: &OsStr) -> io::Result<()> {
        let name = c_name(name)?;
        // Calls mkdir relative to the already-open parent.
        status(unsafe { libc::mkdirat(dir.fd.as_raw_fd(), name.as_ptr(), 0o700) })
    }

    pub(super) fn remove(dir: &Directory, name: &OsStr, directory: bool) -> io::Result<()> {
        let name = c_name(name)?;
        let flags = if directory { libc::AT_REMOVEDIR } else { 0 };
        // unlinkat targets a name in the held parent without following the leaf.
        status(unsafe { libc::unlinkat(dir.fd.as_raw_fd(), name.as_ptr(), flags) })
    }

    pub(super) fn open_file(dir: &Directory, name: &OsStr, mode: FileMode) -> io::Result<File> {
        let mode = match mode {
            FileMode::Read => libc::O_RDONLY,
            FileMode::Sync => libc::O_RDWR,
            FileMode::Lock => libc::O_CREAT | libc::O_RDWR,
            FileMode::ExistingLock => libc::O_RDWR,
        };
        open(
            dir,
            name,
            mode | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
        )
    }

    pub(super) fn identity(file: &File) -> io::Result<String> {
        let metadata = file.metadata()?;
        Ok(format!("{}:{}", metadata.dev(), metadata.ino()))
    }

    pub(super) fn case_sensitive(_file: &File) -> io::Result<bool> {
        #[cfg(target_os = "macos")]
        {
            // SAFETY: _file owns the descriptor for the whole call.
            let result = unsafe { libc::fpathconf(_file.as_raw_fd(), libc::_PC_CASE_SENSITIVE) };
            if result < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(result != 0)
        }
        #[cfg(target_os = "linux")]
        Ok(true)
    }

    pub(super) fn rename(
        from: &Directory,
        source: &OsStr,
        to: &Directory,
        dest: &OsStr,
    ) -> io::Result<()> {
        let source = c_name(source)?;
        let dest = c_name(dest)?;
        // Neither the source leaf nor the destination leaf is dereferenced. The
        // no-replace flag also prevents an external writer from losing its file.
        #[cfg(target_os = "linux")]
        let result = unsafe {
            libc::renameat2(
                from.fd.as_raw_fd(),
                source.as_ptr(),
                to.fd.as_raw_fd(),
                dest.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        #[cfg(target_os = "macos")]
        let result = unsafe {
            libc::renameatx_np(
                from.fd.as_raw_fd(),
                source.as_ptr(),
                to.fd.as_raw_fd(),
                dest.as_ptr(),
                libc::RENAME_EXCL,
            )
        };
        status(result)
    }

    fn status(result: libc::c_int) -> io::Result<()> {
        if result == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    pub(super) fn names(dir: &Directory) -> io::Result<Vec<OsString>> {
        // A fresh descriptor keeps the enumeration cursor independent of `dir`.
        let fd = open(dir, OsStr::new("."), libc::O_RDONLY | DIR_FLAGS)?.into_raw_fd();
        // fdopendir takes ownership only on success.
        let entries = unsafe { libc::fdopendir(fd) };
        if entries.is_null() {
            let error = io::Error::last_os_error();
            drop(unsafe { File::from_raw_fd(fd) });
            return Err(error);
        }
        let mut result = Vec::new();
        // errno is thread-local and readdir distinguishes EOF from error with it.
        #[cfg(target_os = "linux")]
        let errno = unsafe { libc::__errno_location() };
        #[cfg(target_os = "macos")]
        let errno = unsafe { libc::__error() };
        let result = loop {
            unsafe { *errno = 0 };
            let entry = unsafe { libc::readdir(entries) };
            if entry.is_null() {
                break if unsafe { *errno } == 0 {
                    Ok(result)
                } else {
                    Err(io::Error::last_os_error())
                };
            }
            // d_name is NUL terminated and remains valid until the next call.
            let name = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) }.to_bytes();
            if !matches!(name, b"." | b"..") {
                result.push(OsString::from_vec(name.to_vec()));
            }
        };
        unsafe { libc::closedir(entries) };
        result
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{
        fs,
        os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle},
    };
    use windows_sys::Win32::{
        Storage::FileSystem::{
            FileAttributeTagInfo, FileCaseSensitiveInfo, FileIdInfo, GetFileInformationByHandleEx,
            MoveFileExW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO,
            FILE_CASE_SENSITIVE_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_ID_INFO, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
            FILE_SHARE_WRITE, MOVEFILE_WRITE_THROUGH,
        },
        System::SystemServices::{
            FILE_CS_FLAG_CASE_SENSITIVE_DIR, IO_REPARSE_TAG_CLOUD, IO_REPARSE_TAG_CLOUD_MASK,
            IO_REPARSE_TAG_MOUNT_POINT, IO_REPARSE_TAG_SYMLINK,
        },
    };

    fn check_tag(file: &File, path: &Path) -> io::Result<bool> {
        let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
        // The output pointer is to the correctly sized, initialized information record.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileAttributeTagInfo,
                (&mut info as *mut FILE_ATTRIBUTE_TAG_INFO).cast(),
                size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        if info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
            Ok(false)
        } else if info.ReparseTag & !IO_REPARSE_TAG_CLOUD_MASK == IO_REPARSE_TAG_CLOUD {
            Ok(true)
        } else {
            let kind = match info.ReparseTag {
                IO_REPARSE_TAG_MOUNT_POINT => "junction or mount point",
                IO_REPARSE_TAG_SYMLINK => "symbolic link",
                _ => "unsupported reparse point",
            };
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "INSTANCE_PATH_UNSAFE: {kind} 0x{:08x} at {}",
                    info.ReparseTag,
                    path.display()
                ),
            ))
        }
    }

    fn open_directory_with_sharing(path: &Path, sharing: u32) -> io::Result<File> {
        let fd = File::options()
            .access_mode(FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY)
            .share_mode(sharing)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        check_tag(&fd, path)?;
        if !fd.metadata()?.is_dir() {
            return Err(invalid_path(path));
        }
        Ok(fd)
    }

    fn open_directory(path: &Path) -> io::Result<File> {
        open_directory_with_sharing(path, FILE_SHARE_READ | FILE_SHARE_WRITE)
    }

    pub(super) fn probe_child_identity(dir: &Directory, name: &OsStr) -> io::Result<String> {
        let file = open_directory_with_sharing(
            &dir.path.join(name),
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        )?;
        identity(&file)
    }

    pub(super) fn root(path: &Path) -> io::Result<Directory> {
        Ok(Directory {
            fd: open_directory(path)?,
            path: path.into(),
            _parent: None,
        })
    }

    pub(super) fn open_dir(dir: &Directory, name: &OsStr) -> io::Result<Directory> {
        let path = dir.path.join(name);
        Ok(Directory {
            fd: open_directory(&path)?,
            path,
            _parent: Some(Box::new(dir.duplicate()?)),
        })
    }

    pub(super) fn mkdir(dir: &Directory, name: &OsStr) -> io::Result<()> {
        fs::create_dir(dir.path.join(name))
    }

    pub(super) fn remove(dir: &Directory, name: &OsStr, directory: bool) -> io::Result<()> {
        if directory {
            fs::remove_dir(dir.path.join(name))
        } else {
            fs::remove_file(dir.path.join(name))
        }
    }

    pub(super) fn open_file(dir: &Directory, name: &OsStr, mode: FileMode) -> io::Result<File> {
        let path = dir.path.join(name);
        let mut options = File::options();
        options
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        match mode {
            FileMode::Lock => options
                .write(true)
                .create(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE),
            FileMode::ExistingLock => options
                .write(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE),
            FileMode::Read => options.share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE),
            FileMode::Sync => options.write(true).share_mode(FILE_SHARE_READ),
        };
        let fd = options.open(&path)?;
        if check_tag(&fd, &path)? {
            if !matches!(mode, FileMode::Read) {
                return Err(invalid_path(&path));
            }
            let hydrated = File::options()
                .read(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
                .open(&path)?;
            if identity(&hydrated)? != identity(&fd)? {
                return Err(invalid_path(&path));
            }
            return Ok(hydrated);
        }
        Ok(fd)
    }

    pub(super) fn identity(file: &File) -> io::Result<String> {
        let mut info = FILE_ID_INFO::default();
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileIdInfo,
                (&mut info as *mut FILE_ID_INFO).cast(),
                size_of::<FILE_ID_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(format!(
            "{}:{}",
            info.VolumeSerialNumber,
            hex::encode(info.FileId.Identifier)
        ))
    }

    pub(super) fn case_sensitive(file: &File) -> io::Result<bool> {
        let mut info = FILE_CASE_SENSITIVE_INFO::default();
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileCaseSensitiveInfo,
                (&mut info as *mut FILE_CASE_SENSITIVE_INFO).cast(),
                size_of::<FILE_CASE_SENSITIVE_INFO>() as u32,
            )
        };
        if ok == 0 {
            let error = io::Error::last_os_error();
            if matches!(error.raw_os_error(), Some(1 | 50 | 87)) {
                return Ok(false); // Filesystem does not expose per-directory case sensitivity.
            }
            return Err(error);
        }
        Ok(info.Flags & FILE_CS_FLAG_CASE_SENSITIVE_DIR != 0)
    }

    pub(super) fn rename(
        from: &Directory,
        source: &OsStr,
        to: &Directory,
        dest: &OsStr,
    ) -> io::Result<()> {
        let source: Vec<u16> = from
            .path
            .join(source)
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        let dest: Vec<u16> = to
            .path
            .join(dest)
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        // Both parents are pinned; MoveFileEx renames a leaf itself and does
        // not replace an existing target or copy between volumes with these flags.
        let ok = unsafe { MoveFileExW(source.as_ptr(), dest.as_ptr(), MOVEFILE_WRITE_THROUGH) };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub(super) fn names(dir: &Directory) -> io::Result<Vec<OsString>> {
        fs::read_dir(&dir.path)?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect()
    }
}
