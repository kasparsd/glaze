//! Drives: which volume a path lives on (docs/approach/backups-and-drives.md §5.2).
//!
//! Identity comes from the volume, not the mount point: volume GUID (Windows), volume UUID
//! (macOS `getattrlist`), filesystem UUID (Linux `/dev/disk/by-uuid`). Without one the id falls
//! back to a hash of the mount point and `stable` is false.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sha1::{Digest, Sha1};

/// One volume of this machine, as a backup sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    /// `uuid-<lowercase uuid>` for a stable volume identity, else `mnt-<16 hex>`; `[a-z0-9-]+`.
    pub id: String,
    /// Human label (volume name), e.g. `Macintosh HD`, `Photos SSD`, `C:`.
    pub label: String,
    /// The mount point / volume root containing the path.
    pub root: PathBuf,
    /// Whether `id` comes from the volume itself (survives remounts / letter changes).
    pub stable: bool,
}

impl Drive {
    /// Build a drive from its root, an optional stable uuid and an optional label.
    fn new(root: PathBuf, uuid: Option<String>, label: Option<String>) -> Self {
        let uuid: Option<String> = uuid
            .map(|u| {
                u.trim_matches(|c| c == '{' || c == '}')
                    .to_ascii_lowercase()
            })
            .filter(|u| !u.is_empty() && u.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
        let (id, stable) = match uuid {
            Some(u) => (format!("uuid-{u}"), true),
            None => {
                let digest = Sha1::digest(root.to_string_lossy().as_bytes());
                (format!("mnt-{}", &hex::encode(digest)[..16]), false)
            }
        };
        let label = label
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| root.display().to_string());
        Self {
            id,
            label,
            root,
            stable,
        }
    }
}

/// The drive containing `path` (a file or directory that must exist).
///
/// # Errors
/// If the path does not exist or cannot be inspected.
pub fn drive_of(path: &Path) -> std::io::Result<Drive> {
    imp::drive_of(path)
}

/// Memoizing [`drive_of`]: one real lookup per volume (keyed by `st_dev` on unix, by volume root
/// on Windows), so scanning a million files costs a `stat` each, not a mount-table parse.
#[derive(Default)]
pub struct DriveCache {
    map: HashMap<imp::Key, Drive>,
    /// The volume key of each directory already asked about, for [`DriveCache::drive_of_file`].
    dirs: HashMap<std::path::PathBuf, imp::Key>,
}

impl DriveCache {
    pub(crate) fn into_observed(self) -> impl Iterator<Item = Drive> {
        self.map.into_values()
    }

    /// [`DriveCache::drive_of`] for a path that is not a directory (a file, or a link to one).
    /// A file is on its parent directory's volume, so the lookup is remembered per directory:
    /// a million files in 50,000 directories cost 50,000 `stat`s (on Windows, canonicalisations),
    /// not a million. Don't use it for a directory: a mount point is on another volume than its
    /// parent.
    ///
    /// # Errors
    /// If the path does not exist or cannot be inspected.
    // `Key` is a `Copy` integer on unix and a path on Windows: the clones are for Windows.
    #[allow(clippy::clone_on_copy)]
    pub fn drive_of_file(&mut self, file: &Path) -> std::io::Result<Drive> {
        let Some(parent) = file.parent().filter(|p| !p.as_os_str().is_empty()) else {
            return self.drive_of(file);
        };
        let key = if let Some(k) = self.dirs.get(parent) {
            k.clone()
        } else {
            let k = imp::key(file)?;
            self.dirs.insert(parent.to_path_buf(), k.clone());
            k
        };
        self.drive_for_key(&key, file)
    }

    #[allow(clippy::clone_on_copy)]
    fn drive_for_key(&mut self, key: &imp::Key, path: &Path) -> std::io::Result<Drive> {
        if let Some(d) = self.map.get(key) {
            return Ok(d.clone());
        }
        let d = imp::drive_of(path)?;
        self.map.insert(key.clone(), d.clone());
        Ok(d)
    }

    /// # Errors
    /// If the path does not exist or cannot be inspected.
    pub fn drive_of(&mut self, path: &Path) -> std::io::Result<Drive> {
        let key = imp::key(path)?;
        if let Some(d) = self.map.get(&key) {
            return Ok(d.clone());
        }
        let d = imp::drive_of(path)?;
        self.map.insert(key, d.clone());
        Ok(d)
    }
}

/// Topmost ancestor of `canon` that is still on device `dev`: the mount point when the mount
/// table is unavailable.
#[cfg(unix)]
fn root_by_dev(canon: &Path, dev: u64) -> PathBuf {
    use std::os::unix::fs::MetadataExt;
    let mut root = canon.to_path_buf();
    for a in canon.ancestors() {
        match std::fs::metadata(a) {
            Ok(m) if m.dev() == dev => root = a.to_path_buf(),
            _ => break,
        }
    }
    root
}

#[cfg(unix)]
mod imp {
    use super::{root_by_dev, Drive};
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    pub type Key = u64;

    pub fn key(path: &Path) -> std::io::Result<Key> {
        Ok(std::fs::metadata(path)?.dev())
    }

    pub fn drive_of(path: &Path) -> std::io::Result<Drive> {
        let canon = path.canonicalize()?;
        let dev = std::fs::metadata(&canon)?.dev();
        Ok(platform(&canon, dev))
    }

    #[cfg(target_os = "macos")]
    fn platform(canon: &Path, dev: u64) -> Drive {
        use std::ffi::{CStr, CString, OsStr};
        use std::os::unix::ffi::OsStrExt;
        let fallback = || Drive::new(root_by_dev(canon, dev), None, None);
        let Ok(c) = CString::new(canon.as_os_str().as_bytes()) else {
            return fallback();
        };
        // SAFETY: zeroed statfs is a valid out-parameter; `c` is a NUL-terminated path.
        let mut st: libc::statfs = unsafe { std::mem::zeroed() };
        // SAFETY: both pointers are valid for the duration of the call.
        if unsafe { libc::statfs(c.as_ptr(), &mut st) } != 0 {
            return fallback();
        }
        // SAFETY: the kernel NUL-terminates f_mntonname within its array.
        let root = unsafe { CStr::from_ptr(st.f_mntonname.as_ptr()) };
        let root = std::path::PathBuf::from(OsStr::from_bytes(root.to_bytes()));
        let Ok(rc) = CString::new(root.as_os_str().as_bytes().to_vec()) else {
            return fallback();
        };
        // SAFETY: zeroed attrlist is valid; fields are set below.
        let mut al: libc::attrlist = unsafe { std::mem::zeroed() };
        al.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
        al.volattr = libc::ATTR_VOL_INFO | libc::ATTR_VOL_NAME | libc::ATTR_VOL_UUID;
        // Reply: u32 length, attrreference (name), then the 16-byte uuid; name bytes follow.
        let mut buf = [0u32; 512];
        // SAFETY: `buf` is writable for the size passed; `al` and `rc` are valid.
        let rv = unsafe {
            libc::getattrlist(
                rc.as_ptr(),
                std::ptr::addr_of_mut!(al).cast(),
                buf.as_mut_ptr().cast(),
                std::mem::size_of_val(&buf),
                0,
            )
        };
        if rv != 0 {
            return Drive::new(root, None, None);
        }
        // SAFETY: reinterpreting the u32 buffer as bytes (alignment 1, same length).
        let bytes: &[u8] = unsafe {
            std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), std::mem::size_of_val(&buf))
        };
        let total = (buf[0] as usize).min(bytes.len());
        let (off, len) = (buf[1] as i32, buf[2] as usize);
        let label = usize::try_from(off)
            .ok()
            .and_then(|o| bytes.get(4 + o..4 + o + len.saturating_sub(1)))
            .filter(|_| 4 + len <= total.max(12))
            .map(|n| String::from_utf8_lossy(n).into_owned());
        let uuid = bytes.get(12..28).filter(|_| total >= 28).map(|u| {
            let h = hex::encode(u);
            format!(
                "{}-{}-{}-{}-{}",
                &h[..8],
                &h[8..12],
                &h[12..16],
                &h[16..20],
                &h[20..]
            )
        });
        Drive::new(root, uuid, label)
    }

    #[cfg(target_os = "linux")]
    fn platform(canon: &Path, dev: u64) -> Drive {
        let (maj, min) = (libc::major(dev), libc::minor(dev));
        let table = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
        let mut best: Option<(std::path::PathBuf, bool)> = None;
        for line in table.lines() {
            let mut f = line.split(' ');
            let (Some(mm), Some(mp)) = (f.nth(2), f.nth(1)) else {
                continue;
            };
            let mp = std::path::PathBuf::from(unescape_octal(mp));
            if !canon.starts_with(&mp) {
                continue;
            }
            let dev_ok = mm == format!("{maj}:{min}");
            let better = match &best {
                None => true,
                Some((b, b_ok)) => {
                    (dev_ok, mp.as_os_str().len()) >= (*b_ok, b.as_os_str().len())
                        && (dev_ok || !*b_ok)
                }
            };
            if better {
                best = Some((mp, dev_ok));
            }
        }
        let Some((root, true)) = best else {
            return Drive::new(root_by_dev(canon, dev), None, None);
        };
        let uuid = by_link("/dev/disk/by-uuid", dev);
        let label = by_link("/dev/disk/by-label", dev).map(|l| unescape_hex(&l));
        Drive::new(root, uuid, label)
    }

    /// Name of the entry in `dir` whose symlink target is the block device `dev`.
    #[cfg(target_os = "linux")]
    fn by_link(dir: &str, dev: u64) -> Option<String> {
        std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
            let rdev = std::fs::metadata(e.path()).ok()?.rdev();
            (rdev == dev).then(|| e.file_name().to_string_lossy().into_owned())
        })
    }

    /// `\040` -> ' ' (mountinfo escapes space, tab, newline and backslash as octal).
    #[cfg(target_os = "linux")]
    fn unescape_octal(s: &str) -> std::ffi::OsString {
        use std::os::unix::ffi::OsStringExt;
        let b = s.as_bytes();
        let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
        while i < b.len() {
            let oct = b
                .get(i + 1..i + 4)
                .filter(|d| b[i] == b'\\' && d.iter().all(|c| (b'0'..=b'7').contains(c)));
            if let Some(d) = oct {
                out.push(d.iter().fold(0u32, |a, c| a * 8 + u32::from(c - b'0')) as u8);
                i += 4;
            } else {
                out.push(b[i]);
                i += 1;
            }
        }
        std::ffi::OsString::from_vec(out)
    }

    /// `\x20` -> ' ' (udev escaping in /dev/disk/by-label).
    #[cfg(target_os = "linux")]
    fn unescape_hex(s: &str) -> String {
        let b = s.as_bytes();
        let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
        while i < b.len() {
            let v = (b[i] == b'\\' && b.get(i + 1) == Some(&b'x'))
                .then(|| {
                    s.get(i + 2..i + 4)
                        .and_then(|h| u8::from_str_radix(h, 16).ok())
                })
                .flatten();
            if let Some(v) = v {
                out.push(v);
                i += 4;
            } else {
                out.push(b[i]);
                i += 1;
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    fn platform(canon: &Path, dev: u64) -> Drive {
        Drive::new(root_by_dev(canon, dev), None, None)
    }

    #[cfg(all(test, target_os = "linux"))]
    mod tests {
        #[test]
        fn escapes() {
            assert_eq!(super::unescape_octal("/mnt/my\\040disk"), "/mnt/my disk");
            assert_eq!(super::unescape_hex("My\\x20Disk"), "My Disk");
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::Drive;
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};
    use windows_sys::Win32::Storage::FileSystem::{
        GetVolumeInformationW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
    };

    pub type Key = PathBuf;

    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    fn string(buf: &[u16]) -> String {
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        OsString::from_wide(&buf[..n])
            .to_string_lossy()
            .into_owned()
    }

    fn root_of(canon: &Path) -> std::io::Result<PathBuf> {
        let src = wide(canon);
        let mut buf = [0u16; 1024];
        // SAFETY: `src` is NUL-terminated; `buf` is writable for the length passed.
        let ok = unsafe { GetVolumePathNameW(src.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(PathBuf::from(string(&buf)))
    }

    pub fn key(path: &Path) -> std::io::Result<Key> {
        root_of(&path.canonicalize()?)
    }

    pub fn drive_of(path: &Path) -> std::io::Result<Drive> {
        let root = root_of(&path.canonicalize()?)?;
        // The Win32 volume calls want `C:\`, not the verbatim `\\?\C:\` form.
        let plain = root.to_string_lossy().replace(r"\\?\", "");
        let plain_w = wide(Path::new(&plain));
        let mut guid = [0u16; 128];
        // SAFETY: `plain_w` is NUL-terminated; `guid` is writable for the length passed.
        let ok = unsafe {
            GetVolumeNameForVolumeMountPointW(
                plain_w.as_ptr(),
                guid.as_mut_ptr(),
                guid.len() as u32,
            )
        };
        let uuid = (ok != 0)
            .then(|| string(&guid))
            .and_then(|g| Some(g.split_once("Volume{")?.1.split_once('}')?.0.to_owned()));
        let mut name = [0u16; 261];
        // SAFETY: `plain_w` is NUL-terminated; `name` is writable; the other out-pointers are null.
        let ok = unsafe {
            GetVolumeInformationW(
                plain_w.as_ptr(),
                name.as_mut_ptr(),
                name.len() as u32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
            )
        };
        let label = (ok != 0).then(|| string(&name)).filter(|l| !l.is_empty());
        let label = label.unwrap_or_else(|| plain.trim_end_matches('\\').to_owned());
        Ok(Drive::new(root, uuid, Some(label)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id_ok(id: &str) -> bool {
        !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    }

    #[test]
    fn tempdir_drive() {
        let dir = tempfile::tempdir().unwrap();
        let canon = dir.path().canonicalize().unwrap();
        let d = drive_of(dir.path()).unwrap();
        // macOS firmlinks: /private/var/... lives on the volume mounted at /System/Volumes/Data.
        let rel = canon.strip_prefix("/").unwrap_or(&canon);
        let firmlinked = cfg!(target_os = "macos") && d.root.join(rel).exists();
        assert!(
            canon.starts_with(&d.root) || firmlinked,
            "{canon:?} not under {:?}",
            d.root
        );
        assert!(id_ok(&d.id), "{}", d.id);
        assert!(d.id.starts_with(if d.stable { "uuid-" } else { "mnt-" }));
        assert!(!d.label.is_empty());
        #[cfg(target_os = "macos")]
        assert!(d.stable, "{d:?}");
        std::fs::write(dir.path().join("f"), b"x").unwrap();
        assert_eq!(drive_of(&dir.path().join("f")).unwrap().id, d.id);
        let mut c = DriveCache::default();
        assert_eq!(c.drive_of(dir.path()).unwrap(), d);
        assert_eq!(c.drive_of(&dir.path().join("f")).unwrap(), d);
    }

    #[test]
    fn a_file_has_its_directorys_drive_and_the_lookup_is_remembered_per_directory() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        for f in ["a", "b"] {
            std::fs::write(sub.join(f), "x").unwrap();
        }
        let want = drive_of(&sub.join("a")).unwrap();
        let mut c = DriveCache::default();
        assert_eq!(c.drive_of_file(&sub.join("a")).unwrap(), want);
        // The second file of the directory needs no lookup of its own: it works even if the file
        // is gone by then, which a per-file `stat` could not.
        std::fs::remove_file(sub.join("b")).unwrap();
        assert_eq!(c.drive_of_file(&sub.join("b")).unwrap(), want);
        assert!(DriveCache::default().drive_of_file(&sub.join("b")).is_err());
        assert_eq!(c.into_observed().count(), 1);
    }

    #[test]
    fn missing_path_errors() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("nope");
        assert!(drive_of(&p).is_err());
        assert!(DriveCache::default().drive_of(&p).is_err());
    }
}
