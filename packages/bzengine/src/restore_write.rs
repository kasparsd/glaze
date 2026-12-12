//! Safe local writes for `restore-account` and `restore`: a restored file is staged in a private, uniquely named,
//! exclusively created temporary file in the destination directory, then published under its final
//! name **without replacing anything**. Nothing that already exists is ever truncated, renamed away
//! or overwritten, and no path component below the chosen folder may be a link.
//!
//! Rules (docs/approach/backblaze-security-review.md, "A restore can destroy a pre-existing local
//! file"):
//!
//! - The temporary name is unpredictable (`.bzrestore-<16 hex>.tmp`) and created with
//!   `O_CREAT|O_EXCL|O_NOFOLLOW` (`create_new` on Windows), so it never touches an existing file or
//!   link. It is not derived from the final name.
//! - Every directory below the chosen folder (`root`) must be a real directory. A symbolic link, or
//!   on Windows a junction or any reparse point, is refused, so a write cannot leave the chosen
//!   folder. The chosen folder itself is the user's choice and may be a link.
//! - Publishing fails if the final name exists, even when it appeared after the restore started.
//!   Unix: `linkat` (fails with `EEXIST`), falling back to a no-replace rename on filesystems
//!   without hard links. Windows: `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING`.
//! - The modification time is set through the open file handle before publishing.
//! - A dropped, never-committed `Staged` removes its temporary file, so a failed restore leaves
//!   nothing under the final name.
//!
//! Unix walks the path with `openat(O_NOFOLLOW)` from a directory handle, so a directory swapped for
//! a link while the restore runs cannot redirect it. Windows checks each component with
//! `symlink_metadata` before use; a swap between the check and the write is a residual race there
//! (a restore into a folder an attacker can also write to is not a supported threat model on
//! Windows yet).

use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

/// Why a file could not be written.
#[derive(Debug)]
pub enum WriteError {
    /// The final name is taken (a file, a directory or a link, even a dangling one).
    Exists(PathBuf),
    /// A directory on the way is a link (symbolic link, junction or other reparse point), or
    /// something that is not a directory.
    Link(PathBuf),
    /// The relative path has a component that is not an ordinary name.
    BadName(String),
    Io(String),
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WriteError::Exists(p) => write!(f, "{} already exists; not overwritten", p.display()),
            WriteError::Link(p) => write!(
                f,
                "{} is a link or not a folder; refusing to write through it",
                p.display()
            ),
            WriteError::BadName(n) => write!(f, "unsafe path component {n:?}"),
            WriteError::Io(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for WriteError {}

fn io(ctx: &Path, e: &std::io::Error) -> WriteError {
    WriteError::Io(format!("{}: {e}", ctx.display()))
}

/// The ordinary-name components of `rel`; anything else (`..`, a root, a drive prefix, `.`) is an
/// error. An empty path is an error too.
fn components(rel: &Path) -> Result<Vec<&std::ffi::OsStr>, WriteError> {
    let mut out = Vec::new();
    for c in rel.components() {
        match c {
            Component::Normal(n) => {
                #[cfg(windows)]
                if n.to_string_lossy()
                    .chars()
                    .any(|ch| matches!(ch, ':' | '<' | '>' | '"' | '|' | '?' | '*'))
                {
                    return Err(WriteError::BadName(n.to_string_lossy().into_owned()));
                }
                out.push(n);
            }
            other => return Err(WriteError::BadName(format!("{other:?}"))),
        }
    }
    if out.is_empty() {
        return Err(WriteError::BadName(String::new()));
    }
    Ok(out)
}

/// What a name is, without following it.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Kind {
    Dir,
    Link,
    Other,
}

fn temp_name() -> String {
    use rand::RngCore;
    let mut b = [0u8; 8];
    rand::rngs::OsRng.fill_bytes(&mut b);
    format!(".bzrestore-{}.tmp", hex::encode(b))
}

/// Result of a committed write.
#[derive(Debug, Default)]
pub struct Done {
    /// Set when the modification time could not be applied (the file itself is complete).
    pub mtime_warning: Option<String>,
}

/// Check, without changing anything, that `rel` could be written under `root`: no link on the way
/// and nothing at the final name. Missing directories are fine.
///
/// # Errors
/// [`WriteError::Exists`], [`WriteError::Link`] or [`WriteError::BadName`].
pub fn preflight(root: &Path, rel: &Path) -> Result<(), WriteError> {
    let comps = components(rel)?;
    imp::preflight(root, &comps)
}

/// A file being restored: written into a private temporary in the destination directory, invisible
/// under its final name until [`Staged::commit`].
pub struct Staged(imp::Staged);

impl Staged {
    /// Create the directories below `root` (never following a link) and an exclusive temporary
    /// file for `rel`.
    ///
    /// # Errors
    /// [`WriteError::Exists`] if the final name is taken, [`WriteError::Link`] for a linked
    /// directory, [`WriteError::Io`] otherwise.
    pub fn create(root: &Path, rel: &Path) -> Result<Staged, WriteError> {
        let comps = components(rel)?;
        imp::Staged::create(root, &comps).map(Staged)
    }

    /// Append `data` to the staged file.
    ///
    /// # Errors
    /// [`WriteError::Io`].
    pub fn write_all(&mut self, data: &[u8]) -> Result<(), WriteError> {
        self.0.write_all(data)
    }

    /// Set the modification time through the file handle, flush to disk and publish under the
    /// final name, failing if that name now exists.
    ///
    /// # Errors
    /// [`WriteError::Exists`] when the final name appeared meanwhile (the staged file is removed),
    /// [`WriteError::Io`] otherwise.
    pub fn commit(self, modified: Option<SystemTime>) -> Result<Done, WriteError> {
        self.0.commit(modified)
    }
}

impl std::io::Write for Staged {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.write_all(data)
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        // `commit` flushes to disk.
        Ok(())
    }
}

#[cfg(unix)]
mod imp {
    use super::{io, temp_name, Done, Kind, WriteError};
    use std::ffi::{CStr, CString, OsStr};
    use std::fs::File;
    use std::io::Write;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    fn cstr(s: &OsStr) -> Result<CString, WriteError> {
        CString::new(s.as_bytes())
            .map_err(|_| WriteError::BadName(s.to_string_lossy().into_owned()))
    }

    fn last_err() -> std::io::Error {
        std::io::Error::last_os_error()
    }

    /// `fstatat(AT_SYMLINK_NOFOLLOW)`: `None` when the name does not exist.
    fn kind_at(dir: RawFd, name: &CStr) -> std::io::Result<Option<Kind>> {
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        let r = unsafe { libc::fstatat(dir, name.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) };
        if r != 0 {
            let e = last_err();
            return if e.kind() == std::io::ErrorKind::NotFound {
                Ok(None)
            } else {
                Err(e)
            };
        }
        Ok(Some(match st.st_mode & libc::S_IFMT {
            libc::S_IFDIR => Kind::Dir,
            libc::S_IFLNK => Kind::Link,
            _ => Kind::Other,
        }))
    }

    fn open_dir_at(dir: RawFd, name: &CStr) -> std::io::Result<OwnedFd> {
        let fd = unsafe {
            libc::openat(
                dir,
                name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            Err(last_err())
        } else {
            Ok(unsafe { OwnedFd::from_raw_fd(fd) })
        }
    }

    fn open_root(root: &Path, create: bool) -> Result<Option<OwnedFd>, WriteError> {
        if create {
            std::fs::create_dir_all(root).map_err(|e| io(root, &e))?;
        }
        let c = CString::new(root.as_os_str().as_bytes())
            .map_err(|_| WriteError::BadName(root.display().to_string()))?;
        // The chosen folder may itself be a link: it is the user's own choice.
        let fd = unsafe {
            libc::open(
                c.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            )
        };
        if fd >= 0 {
            return Ok(Some(unsafe { OwnedFd::from_raw_fd(fd) }));
        }
        let e = last_err();
        if !create && e.kind() == std::io::ErrorKind::NotFound {
            Ok(None)
        } else {
            Err(io(root, &e))
        }
    }

    /// The directory handle of the parent of the last component, walking from `root` one
    /// `openat(O_NOFOLLOW)` at a time. With `create`, missing directories are made; without, a
    /// missing one gives `None`.
    fn open_parent(
        root: &Path,
        comps: &[&OsStr],
        create: bool,
    ) -> Result<Option<OwnedFd>, WriteError> {
        let Some(mut cur) = open_root(root, create)? else {
            return Ok(None);
        };
        let mut shown: PathBuf = root.to_path_buf();
        for name in &comps[..comps.len() - 1] {
            shown.push(name);
            let c = cstr(name)?;
            let mut made = false;
            loop {
                match open_dir_at(cur.as_raw_fd(), &c) {
                    Ok(fd) => {
                        cur = fd;
                        break;
                    }
                    Err(e) => match kind_at(cur.as_raw_fd(), &c).map_err(|e| io(&shown, &e))? {
                        None if create && !made => {
                            made = true;
                            let r = unsafe { libc::mkdirat(cur.as_raw_fd(), c.as_ptr(), 0o777) };
                            if r != 0 && last_err().kind() != std::io::ErrorKind::AlreadyExists {
                                return Err(io(&shown, &last_err()));
                            }
                        }
                        None => return Ok(None),
                        Some(Kind::Dir) => return Err(io(&shown, &e)),
                        Some(Kind::Link | Kind::Other) => return Err(WriteError::Link(shown)),
                    },
                }
            }
        }
        Ok(Some(cur))
    }

    pub fn preflight(root: &Path, comps: &[&OsStr]) -> Result<(), WriteError> {
        let Some(dir) = open_parent(root, comps, false)? else {
            return Ok(());
        };
        let last = comps[comps.len() - 1];
        let full = || root.join(comps.iter().collect::<PathBuf>());
        match kind_at(dir.as_raw_fd(), &cstr(last)?).map_err(|e| io(&full(), &e))? {
            None => Ok(()),
            Some(_) => Err(WriteError::Exists(full())),
        }
    }

    pub struct Staged {
        dir: OwnedFd,
        tmp: CString,
        fin: CString,
        shown: PathBuf,
        file: File,
        /// The temporary name no longer exists (renamed away or removed).
        gone: bool,
    }

    impl Staged {
        pub fn create(root: &Path, comps: &[&OsStr]) -> Result<Staged, WriteError> {
            let shown = root.join(comps.iter().collect::<PathBuf>());
            let dir = open_parent(root, comps, true)?
                .ok_or_else(|| WriteError::Io(format!("{}: folder disappeared", root.display())))?;
            let fin = cstr(comps[comps.len() - 1])?;
            if kind_at(dir.as_raw_fd(), &fin)
                .map_err(|e| io(&shown, &e))?
                .is_some()
            {
                return Err(WriteError::Exists(shown));
            }
            for _ in 0..16 {
                let tmp = CString::new(temp_name()).expect("no NUL in a hex name");
                let fd = unsafe {
                    libc::openat(
                        dir.as_raw_fd(),
                        tmp.as_ptr(),
                        libc::O_WRONLY
                            | libc::O_CREAT
                            | libc::O_EXCL
                            | libc::O_NOFOLLOW
                            | libc::O_CLOEXEC,
                        0o666 as libc::c_uint,
                    )
                };
                if fd >= 0 {
                    return Ok(Staged {
                        dir,
                        tmp,
                        fin,
                        shown,
                        file: unsafe { File::from_raw_fd(fd) },
                        gone: false,
                    });
                }
                let e = last_err();
                if e.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(io(&shown, &e));
                }
            }
            Err(WriteError::Io(format!(
                "{}: could not find an unused temporary name",
                shown.display()
            )))
        }

        pub fn write_all(&mut self, data: &[u8]) -> Result<(), WriteError> {
            self.file.write_all(data).map_err(|e| io(&self.shown, &e))
        }

        /// Publish `tmp` as `fin` unless `fin` exists. `Ok(true)` when the temporary name is gone
        /// afterwards (a rename), `Ok(false)` for a hard link (the temporary still to remove).
        fn publish(&self) -> Result<bool, WriteError> {
            let d = self.dir.as_raw_fd();
            let r = unsafe { libc::linkat(d, self.tmp.as_ptr(), d, self.fin.as_ptr(), 0) };
            if r == 0 {
                return Ok(false);
            }
            let e = last_err();
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                return Err(WriteError::Exists(self.shown.clone()));
            }
            // No hard links here (FAT, exFAT, some network shares): rename that refuses to replace.
            let r = no_replace_rename(d, &self.tmp, &self.fin);
            match r {
                Some(0) => Ok(true),
                Some(_) => {
                    let e2 = last_err();
                    if e2.kind() == std::io::ErrorKind::AlreadyExists {
                        Err(WriteError::Exists(self.shown.clone()))
                    } else {
                        Err(io(&self.shown, &e2))
                    }
                }
                None => Err(io(&self.shown, &e)),
            }
        }

        pub fn commit(mut self, modified: Option<SystemTime>) -> Result<Done, WriteError> {
            let mut done = Done::default();
            if let Some(t) = modified {
                if let Err(e) = self.file.set_modified(t) {
                    done.mtime_warning = Some(format!("modification time not set ({e})"));
                }
            }
            self.file.sync_all().map_err(|e| io(&self.shown, &e))?;
            self.gone = self.publish()?;
            if !self.gone {
                unsafe { libc::unlinkat(self.dir.as_raw_fd(), self.tmp.as_ptr(), 0) };
                self.gone = true;
            }
            Ok(done)
        }
    }

    impl Drop for Staged {
        fn drop(&mut self) {
            if !self.gone {
                unsafe { libc::unlinkat(self.dir.as_raw_fd(), self.tmp.as_ptr(), 0) };
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn no_replace_rename(d: RawFd, from: &CStr, to: &CStr) -> Option<i32> {
        const RENAME_NOREPLACE: libc::c_uint = 1;
        let r = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                d,
                from.as_ptr(),
                d,
                to.as_ptr(),
                RENAME_NOREPLACE,
            )
        };
        Some(if r == 0 { 0 } else { -1 })
    }

    #[cfg(target_os = "macos")]
    fn no_replace_rename(d: RawFd, from: &CStr, to: &CStr) -> Option<i32> {
        const RENAME_EXCL: libc::c_uint = 0x4;
        let r = unsafe { libc::renameatx_np(d, from.as_ptr(), d, to.as_ptr(), RENAME_EXCL) };
        Some(r)
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    fn no_replace_rename(_: RawFd, _: &CStr, _: &CStr) -> Option<i32> {
        None
    }
}

#[cfg(windows)]
mod imp {
    use super::{io, temp_name, Done, Kind, WriteError};
    use std::ffi::OsStr;
    use std::fs::{File, OpenOptions};
    use std::io::Write;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::MetadataExt;
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
    }

    fn kind(p: &Path) -> std::io::Result<Option<Kind>> {
        match std::fs::symlink_metadata(p) {
            Ok(m) => Ok(Some(
                if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                    || m.file_type().is_symlink()
                {
                    Kind::Link
                } else if m.is_dir() {
                    Kind::Dir
                } else {
                    Kind::Other
                },
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The directory of the last component, every step checked not to be a link. With `create`,
    /// missing directories are made.
    fn walk(root: &Path, comps: &[&OsStr], create: bool) -> Result<Option<PathBuf>, WriteError> {
        if create {
            std::fs::create_dir_all(root).map_err(|e| io(root, &e))?;
        }
        let mut cur = root.to_path_buf();
        for name in &comps[..comps.len() - 1] {
            cur.push(name);
            match kind(&cur).map_err(|e| io(&cur, &e))? {
                Some(Kind::Dir) => {}
                Some(_) => return Err(WriteError::Link(cur)),
                None if create => {
                    if let Err(e) = std::fs::create_dir(&cur) {
                        if e.kind() != std::io::ErrorKind::AlreadyExists {
                            return Err(io(&cur, &e));
                        }
                    }
                    if kind(&cur).map_err(|e| io(&cur, &e))? != Some(Kind::Dir) {
                        return Err(WriteError::Link(cur));
                    }
                }
                None => return Ok(None),
            }
        }
        Ok(Some(cur))
    }

    pub fn preflight(root: &Path, comps: &[&OsStr]) -> Result<(), WriteError> {
        let Some(dir) = walk(root, comps, false)? else {
            return Ok(());
        };
        let fin = dir.join(comps[comps.len() - 1]);
        match kind(&fin).map_err(|e| io(&fin, &e))? {
            None => Ok(()),
            Some(_) => Err(WriteError::Exists(fin)),
        }
    }

    pub struct Staged {
        tmp: PathBuf,
        fin: PathBuf,
        file: Option<File>,
        gone: bool,
    }

    impl Staged {
        pub fn create(root: &Path, comps: &[&OsStr]) -> Result<Staged, WriteError> {
            let dir = walk(root, comps, true)?
                .ok_or_else(|| WriteError::Io(format!("{}: folder disappeared", root.display())))?;
            let fin = dir.join(comps[comps.len() - 1]);
            if kind(&fin).map_err(|e| io(&fin, &e))?.is_some() {
                return Err(WriteError::Exists(fin));
            }
            for _ in 0..16 {
                let tmp = dir.join(temp_name());
                match OpenOptions::new().write(true).create_new(true).open(&tmp) {
                    Ok(f) => {
                        return Ok(Staged {
                            tmp,
                            fin,
                            file: Some(f),
                            gone: false,
                        })
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(io(&fin, &e)),
                }
            }
            Err(WriteError::Io(format!(
                "{}: could not find an unused temporary name",
                fin.display()
            )))
        }

        pub fn write_all(&mut self, data: &[u8]) -> Result<(), WriteError> {
            let f = self.file.as_mut().expect("open until commit");
            f.write_all(data).map_err(|e| io(&self.fin, &e))
        }

        pub fn commit(mut self, modified: Option<SystemTime>) -> Result<Done, WriteError> {
            let mut done = Done::default();
            let f = self.file.take().expect("open until commit");
            if let Some(t) = modified {
                if let Err(e) = f.set_modified(t) {
                    done.mtime_warning = Some(format!("modification time not set ({e})"));
                }
            }
            f.sync_all().map_err(|e| io(&self.fin, &e))?;
            drop(f);
            let w = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain([0]).collect() };
            let (from, to) = (w(&self.tmp), w(&self.fin));
            // Flags 0: no MOVEFILE_REPLACE_EXISTING, so an existing name makes it fail. A virus
            // scanner may hold the new file for a moment: a few retries on a sharing violation.
            let mut last = std::io::Error::from_raw_os_error(0);
            for _ in 0..20 {
                if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } != 0 {
                    self.gone = true;
                    return Ok(done);
                }
                last = std::io::Error::last_os_error();
                if kind(&self.fin).ok().flatten().is_some() {
                    return Err(WriteError::Exists(self.fin.clone()));
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(io(&self.fin, &last))
        }
    }

    impl Drop for Staged {
        fn drop(&mut self) {
            if !self.gone {
                self.file.take();
                let _ = std::fs::remove_file(&self.tmp);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    fn tree() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(".bzrestore-"))
            .collect()
    }

    fn put(root: &Path, rel: &str, data: &[u8]) -> Result<Done, WriteError> {
        let mut s = Staged::create(root, Path::new(rel))?;
        s.write_all(data)?;
        s.commit(None)
    }

    #[test]
    fn writes_new_file_with_dirs_and_time() {
        let t = tree();
        let when = SystemTime::UNIX_EPOCH + Duration::from_millis(1_700_000_000_123);
        let mut s = Staged::create(t.path(), Path::new("a/b/c.txt")).unwrap();
        s.write_all(b"hello").unwrap();
        // Nothing under the final name before the commit.
        assert!(!t.path().join("a/b/c.txt").exists());
        let done = s.commit(Some(when)).unwrap();
        assert!(done.mtime_warning.is_none());
        let p = t.path().join("a/b/c.txt");
        assert_eq!(fs::read(&p).unwrap(), b"hello");
        let m = fs::metadata(&p).unwrap().modified().unwrap();
        assert_eq!(m, when);
        assert!(leftovers(&t.path().join("a/b")).is_empty());
    }

    /// The old scheme wrote `report.bzrestore-part` next to `report.pdf`: an existing file of
    /// that name was truncated and renamed away.
    #[test]
    fn existing_sibling_with_the_old_temp_name_survives() {
        let t = tree();
        fs::write(t.path().join("report.bzrestore-part"), b"my own data").unwrap();
        fs::write(t.path().join("report.tmp"), b"mine too").unwrap();
        put(t.path(), "report.pdf", b"restored").unwrap();
        assert_eq!(
            fs::read(t.path().join("report.bzrestore-part")).unwrap(),
            b"my own data"
        );
        assert_eq!(fs::read(t.path().join("report.tmp")).unwrap(), b"mine too");
        assert_eq!(fs::read(t.path().join("report.pdf")).unwrap(), b"restored");
        assert!(leftovers(t.path()).is_empty());
    }

    #[test]
    fn existing_final_file_is_never_replaced() {
        let t = tree();
        fs::write(t.path().join("a.txt"), b"original").unwrap();
        assert!(matches!(
            preflight(t.path(), Path::new("a.txt")),
            Err(WriteError::Exists(_))
        ));
        assert!(matches!(
            Staged::create(t.path(), Path::new("a.txt")),
            Err(WriteError::Exists(_))
        ));
        assert_eq!(fs::read(t.path().join("a.txt")).unwrap(), b"original");
        assert!(leftovers(t.path()).is_empty());
        // A directory at the final name counts too.
        fs::create_dir(t.path().join("d")).unwrap();
        assert!(matches!(
            put(t.path(), "d", b"x"),
            Err(WriteError::Exists(_))
        ));
    }

    #[test]
    fn final_name_created_during_the_restore_is_not_overwritten() {
        let t = tree();
        let mut s = Staged::create(t.path(), Path::new("sub/a.txt")).unwrap();
        s.write_all(b"restored bytes").unwrap();
        // The user (or another program) creates the name while the restore runs.
        fs::write(t.path().join("sub/a.txt"), b"appeared meanwhile").unwrap();
        let e = s.commit(None).unwrap_err();
        assert!(matches!(e, WriteError::Exists(_)), "{e}");
        assert_eq!(
            fs::read(t.path().join("sub/a.txt")).unwrap(),
            b"appeared meanwhile"
        );
        assert!(
            leftovers(&t.path().join("sub")).is_empty(),
            "the staged file is removed"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_link_at_the_final_name_counts_as_existing() {
        let t = tree();
        std::os::unix::fs::symlink("/nonexistent/target", t.path().join("a.txt")).unwrap();
        assert!(matches!(
            put(t.path(), "a.txt", b"x"),
            Err(WriteError::Exists(_))
        ));
        assert!(!Path::new("/nonexistent/target").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_parent_directory_is_refused() {
        let t = tree();
        let outside = tree();
        fs::create_dir(t.path().join("real")).unwrap();
        std::os::unix::fs::symlink(outside.path(), t.path().join("Users")).unwrap();
        std::os::unix::fs::symlink(outside.path(), t.path().join("real/deeper")).unwrap();
        for rel in ["Users/me/a.txt", "Users/a.txt", "real/deeper/x/a.txt"] {
            assert!(
                matches!(
                    preflight(t.path(), Path::new(rel)),
                    Err(WriteError::Link(_))
                ),
                "{rel}"
            );
            assert!(
                matches!(put(t.path(), rel, b"x"), Err(WriteError::Link(_))),
                "{rel}"
            );
        }
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    /// The chosen folder itself may be a link (`/tmp` on macOS is one).
    #[cfg(unix)]
    #[test]
    fn the_chosen_folder_may_be_a_link() {
        let t = tree();
        let real = t.path().join("real");
        fs::create_dir(&real).unwrap();
        let via = t.path().join("via");
        std::os::unix::fs::symlink(&real, &via).unwrap();
        put(&via, "a/b.txt", b"ok").unwrap();
        assert_eq!(fs::read(real.join("a/b.txt")).unwrap(), b"ok");
    }

    #[test]
    fn a_file_where_a_directory_is_needed_is_refused() {
        let t = tree();
        fs::write(t.path().join("Users"), b"i am a file").unwrap();
        assert!(put(t.path(), "Users/a.txt", b"x").is_err());
        assert_eq!(fs::read(t.path().join("Users")).unwrap(), b"i am a file");
    }

    #[test]
    fn an_interrupted_restore_leaves_nothing_under_the_final_name() {
        let t = tree();
        {
            let mut s = Staged::create(t.path(), Path::new("x/big.bin")).unwrap();
            s.write_all(&[7u8; 4096]).unwrap();
            // The process fails here: the staged file is dropped, never committed.
        }
        assert!(!t.path().join("x/big.bin").exists());
        assert!(leftovers(&t.path().join("x")).is_empty());
    }

    #[test]
    fn unsafe_components_are_refused() {
        let t = tree();
        for rel in ["../a.txt", "/abs/a.txt", "a/../../b.txt", ""] {
            assert!(
                matches!(
                    Staged::create(t.path(), Path::new(rel)),
                    Err(WriteError::BadName(_))
                ),
                "{rel:?}"
            );
        }
    }

    #[test]
    fn temp_names_are_unique_and_unrelated_to_the_final_name() {
        let t = tree();
        let a = Staged::create(t.path(), Path::new("a.txt")).unwrap();
        let b = Staged::create(t.path(), Path::new("b.txt")).unwrap();
        let names = leftovers(t.path());
        assert_eq!(names.len(), 2);
        assert!(names
            .iter()
            .all(|n| !n.contains("a.txt") && !n.contains("b.txt")));
        drop((a, b));
        assert!(leftovers(t.path()).is_empty());
    }
}
