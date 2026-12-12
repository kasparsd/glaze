//! Owner-only state.
//!
//! A host profile (keys, identity, index, `bzdata`) is a credential: with it another writer can
//! resume backups under this computer's identity (docs/approach/backblaze-security-review.md,
//! "Host installation data can confer write access"). Everything Glaze creates under the
//! state directory is therefore owner-only: directories `0700`, files `0600`.
//!
//! * [`create_dir_all`] makes missing directories `0700`.
//! * [`options`] opens files that are created `0600`.
//! * [`tighten_tree`] is the startup check: it finds anything looser (written by an earlier
//!   version, copied in, or changed by hand), fixes it and reports what it fixed.
//!
//! Windows: no mode bits are set. State under `%USERPROFILE%` inherits the profile's ACL
//! (the user, `SYSTEM` and administrators). A `--data` directory elsewhere inherits that
//! parent's ACL, and Glaze neither checks nor changes it. Setting an explicit owner-only ACL
//! is not done.

use std::fs::OpenOptions;
use std::io;
use std::path::{Path, PathBuf};

/// `OpenOptions` whose created files are owner-only (`0600` on Unix).
#[must_use]
pub fn options() -> OpenOptions {
    let mut o = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o
}

/// Write `bytes` to `path` (truncating), creating it owner-only.
///
/// # Errors
/// On an I/O error.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let mut f = options()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?;
    f.write_all(bytes)
}

/// `std::fs::create_dir_all`, with each directory it creates owner-only (`0700` on Unix).
///
/// # Errors
/// On an I/O error.
pub fn create_dir_all(path: &Path) -> io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(path)
}

/// One thing that was looser than owner-only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loose {
    pub path: PathBuf,
    /// The mode it had (Unix permission bits).
    pub mode: u32,
    pub is_dir: bool,
}

/// Make `root` and everything below it owner-only, and return what was looser. Symbolic links
/// are neither followed nor changed. On Windows nothing is checked and the list is empty.
///
/// With `fix` false nothing is changed (a read-only check).
///
/// # Errors
/// If `root` itself can't be examined. Entries that vanish or can't be changed while walking
/// are skipped: a startup check must not stop a backup.
pub fn tighten_tree(root: &Path, fix: bool) -> io::Result<Vec<Loose>> {
    tighten(root, fix, true)
}

/// [`tighten_tree`] for `path` alone, not what is below it.
///
/// # Errors
/// If `path` can't be examined.
pub fn tighten_one(path: &Path, fix: bool) -> io::Result<Vec<Loose>> {
    tighten(path, fix, false)
}

fn tighten(root: &Path, fix: bool, recursive: bool) -> io::Result<Vec<Loose>> {
    let mut out = Vec::new();
    #[cfg(unix)]
    {
        std::fs::symlink_metadata(root)?;
        walk(root, fix, recursive, &mut out);
    }
    #[cfg(not(unix))]
    {
        let _ = (root, fix, recursive);
    }
    Ok(out)
}

#[cfg(unix)]
fn walk(path: &Path, fix: bool, recursive: bool, out: &mut Vec<Loose>) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return;
    };
    let ft = meta.file_type();
    if ft.is_symlink() {
        return;
    }
    let is_dir = ft.is_dir();
    if !is_dir && !ft.is_file() {
        return; // sockets, fifos
    }
    let mode = meta.permissions().mode() & 0o7777;
    if mode & 0o077 != 0 {
        // keep the owner bits a file already had (a read-only 0444 key stays unwritable)
        let new = if is_dir {
            0o700
        } else {
            (mode & 0o700).max(0o400)
        };
        if !fix || std::fs::set_permissions(path, std::fs::Permissions::from_mode(new)).is_ok() {
            out.push(Loose {
                path: path.to_path_buf(),
                mode,
                is_dir,
            });
        }
    }
    if is_dir && recursive {
        if let Ok(rd) = std::fs::read_dir(path) {
            for e in rd.flatten() {
                walk(&e.path(), fix, true, out);
            }
        }
    }
}

/// A one-line warning for what [`tighten_tree`] found, for the person running the command.
#[must_use]
pub fn warning(root: &Path, loose: &[Loose], fixed: bool) -> Option<String> {
    let first = loose.first()?;
    Some(format!(
        "{} file(s) or folder(s) under {} were readable by other users (for example {}, mode {:o}); {}. \
         The profile holds this computer's backup keys and identity: keep it owner-only.",
        loose.len(),
        root.display(),
        first.path.display(),
        first.mode,
        if fixed { "made owner-only" } else { "not changed" },
    ))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn mode(p: &Path) -> u32 {
        std::fs::metadata(p).unwrap().permissions().mode() & 0o7777
    }

    #[test]
    fn created_dirs_and_files_are_owner_only_whatever_the_umask() {
        let d = tempfile::tempdir().unwrap();
        let deep = d.path().join("a/b/c");
        create_dir_all(&deep).unwrap();
        for p in [d.path().join("a"), d.path().join("a/b"), deep.clone()] {
            assert_eq!(mode(&p), 0o700, "{}", p.display());
        }
        let f = deep.join("f");
        write(&f, b"x").unwrap();
        assert_eq!(mode(&f), 0o600);
    }

    #[test]
    fn loose_modes_are_found_fixed_and_reported() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("p");
        std::fs::create_dir_all(root.join("keys")).unwrap();
        std::fs::write(root.join("keys/k"), b"k").unwrap();
        std::fs::write(root.join("index.sqlite-wal"), b"w").unwrap();
        let set =
            |p: &Path, m| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
        set(&root, 0o755);
        set(&root.join("keys"), 0o755);
        set(&root.join("keys/k"), 0o644);
        set(&root.join("index.sqlite-wal"), 0o660);
        // a link is left alone, and so is what it points at
        let outside = d.path().join("outside");
        std::fs::write(&outside, b"o").unwrap();
        set(&outside, 0o644);
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();

        // a check changes nothing
        let seen = tighten_tree(&root, false).unwrap();
        assert_eq!(seen.len(), 4, "{seen:?}");
        assert_eq!(mode(&root.join("keys/k")), 0o644);

        let fixed = tighten_tree(&root, true).unwrap();
        assert_eq!(fixed.len(), 4);
        assert_eq!(mode(&root), 0o700);
        assert_eq!(mode(&root.join("keys")), 0o700);
        assert_eq!(mode(&root.join("keys/k")), 0o600);
        assert_eq!(mode(&root.join("index.sqlite-wal")), 0o600);
        assert_eq!(
            mode(&outside),
            0o644,
            "a link's target is not ours to change"
        );
        assert!(
            tighten_tree(&root, true).unwrap().is_empty(),
            "nothing left"
        );
        let w = warning(&root, &fixed, true).unwrap();
        assert!(w.contains("owner-only") && w.contains("4 file"), "{w}");
    }

    #[test]
    fn a_read_only_key_stays_read_only() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("k");
        std::fs::write(&f, b"k").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o444)).unwrap();
        tighten_tree(d.path(), true).unwrap();
        assert_eq!(mode(&f), 0o400);
        std::fs::set_permissions(d.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}
