//! The volumes a backup reports, the way the official client reports them
//! (docs/protocol/spec.md section 10; findings from static analysis of the 10.0.4.1082 macOS and
//! 10.0.4.1081 Windows clients, labelled there).
//!
//! * A volume guid is `v`, a 3-hex short id and a 24-character id built like an hguid. It is made
//!   once per volume and kept: the boot volume's short id is `000`, every other volume gets the
//!   next one (`001`..; `999` is skipped and the counter wraps above `ff9`).
//! * The official client keeps the ids in `bzdata/bzvolumes.xml`, in
//!   `bzdata/bzvol_system_volume/bzvol_id.xml` for the boot volume and in `<mount>/.bzvol/`
//!   on any other drive. **Glaze never writes into a user's drive**: every id is kept in its own
//!   state (`bzdata/glaze_volumes.json`), keyed by the volume's identity from the OS (its UUID
//!   where it has one), and the two official files are written beside it. A drive that is
//!   formatted keeps no id of its own, which is the one difference.
//! * A drive that is no longer attached stays listed, with the time it was last seen frozen.

use crate::drives::{self, Drive};
use crate::index::Index;
use crate::publish::Totals;
use crate::{Error, Result};
use bzkit::livewire;
use std::path::{Path, PathBuf};

/// One volume as the testimony and the extras report it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reported {
    pub guid: String,
    /// Three hex digits: the short id inside the guid.
    pub short: String,
    /// The mount point with a trailing separator.
    pub mount: String,
    pub name: String,
    pub filesystem: String,
    pub kind: String,
    pub boot: bool,
    pub attached: bool,
    pub included: bool,
    pub last_seen_ms: i64,
    pub free: u64,
    pub total: u64,
    pub totals: Totals,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
struct Entry {
    key: String,
    guid: String,
    mount: String,
    name: String,
    #[serde(default)]
    filesystem: String,
    #[serde(default)]
    kind: String,
    last_seen_ms: i64,
    free: u64,
    total: u64,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
struct Store {
    last_assigned: u32,
    volumes: Vec<Entry>,
}

const STORE_FILE: &str = "glaze_volumes.json";
/// The key of the boot volume in the store.
const BOOT: &str = "boot";

/// The short id after `last` (CONFIRMED in the official client's code): `0x999` is skipped to
/// `0x99a`, and above `0xff9` the counter starts again at 1.
#[must_use]
pub fn next_short_id(last: u32) -> u32 {
    let n = last + 1;
    if n == 0x999 {
        0x99a
    } else if n > 0xff9 {
        1
    } else {
        n
    }
}

/// `v` + 3-hex short id + a fresh 24-character hguid-style id (CONFIRMED format).
#[must_use]
pub fn new_volume_guid(short: u32) -> String {
    format!("v{short:03x}{}", livewire::generate_hguid())
}

/// The short id inside a guid, when it has the official shape.
#[must_use]
pub fn short_of(guid: &str) -> Option<&str> {
    (guid.len() == 28 && guid.starts_with('v') && guid[1..].bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| &guid[1..4])
}

/// A mount path as the official client keeps it: ending in a separator.
#[must_use]
pub fn with_separator(path: &str) -> String {
    let sep = if path.contains('\\') || path.ends_with(':') {
        '\\'
    } else {
        '/'
    };
    if path.ends_with('/') || path.ends_with('\\') {
        path.to_string()
    } else {
        format!("{path}{sep}")
    }
}

fn boot_mount() -> String {
    if cfg!(windows) {
        let d = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        with_separator(&d)
    } else {
        "/".into()
    }
}

/// Whether a drive root is the boot volume: `/`, its `/System/Volumes/Data` half (the
/// official client drops that mount from its list), or the system drive.
fn is_boot_root(root: &str) -> bool {
    let root = with_separator(root);
    root == boot_mount() || root.starts_with("/System/Volumes/")
}

fn space(path: &str) -> (u64, u64) {
    #[cfg(unix)]
    {
        use std::ffi::CString;
        if let Ok(c) = CString::new(path) {
            // SAFETY: `c` is a valid C string and `st` is plain data the call fills in.
            let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
            if unsafe { libc::statvfs(c.as_ptr(), &mut st) } == 0 {
                #[allow(clippy::unnecessary_cast)]
                let frag = st.f_frsize as u64;
                return (
                    u64::from(st.f_bavail).saturating_mul(frag),
                    u64::from(st.f_blocks).saturating_mul(frag),
                );
            }
        }
    }
    let _ = path;
    (0, 0)
}

/// The real filesystem name and whether the volume is local, from `statfs` (macOS only).
fn filesystem(path: &str) -> Option<(String, bool)> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::{CStr, CString};
        let c = CString::new(path).ok()?;
        // SAFETY: a zeroed statfs is a valid out-parameter; `c` is NUL-terminated.
        let mut st: libc::statfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statfs(c.as_ptr(), &mut st) } != 0 {
            return None;
        }
        // SAFETY: the kernel NUL-terminates the type name inside its array.
        let name = unsafe { CStr::from_ptr(st.f_fstypename.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        // MNT_LOCAL is 0x1000.
        Some((name, st.f_flags & 0x1000 != 0))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        None
    }
}

/// `Internal` for the boot volume, `Network` for a non-local mount, else `External` (macOS); the
/// Windows capture shows `Fixed`. The boot rule and `Network` follow the official writer; calling
/// every other local volume external is ASSUMED (the client asks the OS whether it is internal).
fn kind_of(boot: bool, local: bool) -> &'static str {
    if cfg!(windows) {
        "Fixed"
    } else if boot {
        "Internal"
    } else if !local {
        "Network"
    } else {
        "External"
    }
}

fn name_of(mount: &str, drive: Option<&Drive>) -> String {
    if cfg!(windows) {
        return mount.trim_end_matches(['\\', '/']).to_string();
    }
    if let Some(d) =
        drive.filter(|d| !d.label.is_empty() && d.label != d.root.display().to_string())
    {
        return d.label.clone();
    }
    if mount == "/" {
        return bzkit::volumes::top_level_in(Path::new("/Volumes"));
    }
    Path::new(mount.trim_end_matches('/'))
        .file_name()
        .map_or_else(|| mount.to_string(), |n| n.to_string_lossy().into_owned())
}

fn load(path: &Path) -> Store {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

/// `bzdata/bzvol_system_volume/bzvol_id.xml` (shape CONFIRMED by the Windows capture).
fn system_volume_id_xml(guid: &str, hguid: &str) -> String {
    let drive = if cfg!(windows) { "C:\\" } else { "/" };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<contents>\n<readme txt=\"WARNING: deleting this file will stop Backblaze from backing up the System Volume ({})\" />\n<bzvolume vguid=\"{guid}\" associated_hguid=\"{hguid}\" />\n</contents>\n",
        xml(drive)
    )
}

/// The attribute of a `<bzvolume>` in `bzvolumes.xml` (CONFIRMED shape).
#[must_use]
pub fn bzvolumes_xml(vols: &[Reported], now_ms: i64, now14: &str) -> String {
    let last = vols
        .iter()
        .filter_map(|v| u32::from_str_radix(&v.short, 16).ok())
        .filter(|&s| s != 0)
        .max()
        .unwrap_or(0);
    let mut x = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<contents>\n\n<bzvol_metadata lastAssignedBzVolShortId=\"{last:03x}\" gmtMillisThisFileWasWritten=\"{now_ms}\" gmtDateTimeFileWasWritten=\"{now14}\" />\n\n"
    );
    for v in vols {
        x.push_str(&format!(
            "<bzvolume bzVolumeGuid=\"{}\" mountPointPathHex=\"{}\" typeOfVolumeTwoCharCode=\"gm\" lastTimeVolumeWasSeenAttachedGmtMillis=\"{}\" numBytesFreeOnVolume=\"{}\" numBytesUsedOnVolume=\"{}\" numBytesTotalOnVolume=\"{}\" />\n\n",
            v.guid,
            livewire::hex_ascii(&v.mount),
            v.last_seen_ms,
            v.free,
            v.total.saturating_sub(v.free),
            v.total
        ));
    }
    x.push_str("</contents>\n");
    x
}

/// The volumes to report now: the boot volume and every other drive a backed-up path lives on,
/// attached or not. New volumes get their guid here, once; it is saved under `bzdata`.
///
/// # Errors
/// On a database error or when the state cannot be saved.
pub fn collect(ix: &Index, bzdata: &Path, hguid: &str, now_ms: i64) -> Result<Vec<Reported>> {
    let store_path = bzdata.join(STORE_FILE);
    let mut store = load(&store_path);
    let stored = ix.drives()?;
    let mut out: Vec<Reported> = Vec::new();

    // (key, mount, drive, last seen from the index in ms)
    let mut want: Vec<(String, String, Option<Drive>, i64)> =
        vec![(BOOT.into(), boot_mount(), None, now_ms)];
    for s in stored {
        let root = s.drive.root.to_string_lossy().into_owned();
        if is_boot_root(&root) {
            continue;
        }
        let seen = s.last_seen.saturating_mul(1000);
        want.push((
            s.drive.id.clone(),
            with_separator(&root),
            Some(s.drive),
            seen,
        ));
    }

    for (key, mount, drive, seen_ms) in want {
        let boot = key == BOOT;
        let attached = boot
            || drive
                .as_ref()
                .is_some_and(|d| drives::drive_of(&d.root).is_ok_and(|now| now.id == d.id));
        let live_drive = if attached {
            drives::drive_of(Path::new(&mount)).ok().or(drive.clone())
        } else {
            drive.clone()
        };
        let existing = store.volumes.iter().position(|e| e.key == key);
        let guid = match existing {
            Some(i) => store.volumes[i].guid.clone(),
            None => {
                let short = if boot {
                    0
                } else {
                    let n = next_short_id(store.last_assigned);
                    store.last_assigned = n;
                    n
                };
                new_volume_guid(short)
            }
        };
        let (name, fs, kind, free, total, last_seen) = if attached {
            let (fs, local) = filesystem(&mount).unwrap_or((String::new(), true));
            let (free, total) = space(&mount);
            (
                name_of(&mount, live_drive.as_ref()),
                fs,
                kind_of(boot, local).to_string(),
                free,
                total,
                now_ms,
            )
        } else {
            // Detached: everything frozen as last seen.
            let e = existing
                .map(|i| store.volumes[i].clone())
                .unwrap_or_default();
            let name = if e.name.is_empty() {
                name_of(&mount, live_drive.as_ref())
            } else {
                e.name
            };
            let last = if e.last_seen_ms > 0 {
                e.last_seen_ms
            } else {
                seen_ms
            };
            (name, e.filesystem, e.kind, e.free, e.total, last)
        };
        let entry = Entry {
            key: key.clone(),
            guid: guid.clone(),
            mount: mount.clone(),
            name: name.clone(),
            filesystem: fs.clone(),
            kind: kind.clone(),
            last_seen_ms: last_seen,
            free,
            total,
        };
        match existing {
            Some(i) => store.volumes[i] = entry,
            None => store.volumes.push(entry),
        }
        out.push(Reported {
            short: short_of(&guid).unwrap_or("000").to_string(),
            guid,
            mount,
            name,
            filesystem: fs,
            kind,
            boot,
            attached,
            included: true,
            last_seen_ms: last_seen,
            free,
            total,
            totals: Totals::default(),
        });
    }

    // Per-volume totals: a file belongs to the volume whose mount point holds its path; the
    // rest belong to the boot volume.
    let others: Vec<String> = out
        .iter()
        .filter(|v| !v.boot)
        .map(|v| v.mount.clone())
        .collect();
    for v in &mut out {
        v.totals = if v.boot {
            ix.publish_totals_where(None, &others)?
        } else {
            ix.publish_totals_where(Some(&v.mount), &[])?
        };
        // An unselected volume is still listed, with zero counts (CONFIRMED).
        v.included = v.totals.sel_files > 0 || (v.boot && others.is_empty());
    }

    save(bzdata, &store_path, &store, &out, hguid, now_ms)?;
    Ok(out)
}

fn save(
    bzdata: &Path,
    store_path: &Path,
    store: &Store,
    vols: &[Reported],
    hguid: &str,
    now_ms: i64,
) -> Result<()> {
    let io = |e: std::io::Error| Error::Other(e.to_string());
    std::fs::create_dir_all(bzdata).map_err(io)?;
    let json = serde_json::to_vec_pretty(store).map_err(|e| Error::Other(e.to_string()))?;
    std::fs::write(store_path, json).map_err(io)?;
    let now14 = chrono::DateTime::from_timestamp_millis(now_ms)
        .map(bzkit::catalog::timestamp14)
        .unwrap_or_default();
    std::fs::write(
        bzdata.join("bzvolumes.xml"),
        bzvolumes_xml(vols, now_ms, &now14),
    )
    .map_err(io)?;
    if let Some(boot) = vols.iter().find(|v| v.boot) {
        let dir: PathBuf = bzdata.join("bzvol_system_volume");
        std::fs::create_dir_all(&dir).map_err(io)?;
        std::fs::write(
            dir.join("bzvol_id.xml"),
            system_volume_id_xml(&boot.guid, hguid),
        )
        .map_err(io)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_ids_follow_the_official_counter() {
        assert_eq!(next_short_id(0), 1);
        assert_eq!(next_short_id(0x998), 0x99a);
        assert_eq!(next_short_id(0xff9), 1);
        assert_eq!(next_short_id(0x10), 0x11);
    }

    #[test]
    fn a_guid_is_v_short_id_and_an_hguid() {
        let g = new_volume_guid(0);
        assert_eq!(g.len(), 28);
        assert!(g.starts_with("v000"));
        assert!(!g[4..].starts_with("99"));
        assert!(livewire::hguid_millis(&g[4..]).is_some());
        assert_eq!(short_of(&g), Some("000"));
        assert!(new_volume_guid(0x1f).starts_with("v01f"));
        assert_eq!(short_of("v123"), None);
    }

    #[test]
    fn mount_paths_end_in_a_separator() {
        assert_eq!(with_separator("/"), "/");
        assert_eq!(
            with_separator("/Volumes/Photos SSD"),
            "/Volumes/Photos SSD/"
        );
        assert_eq!(with_separator("D:"), "D:\\");
        assert_eq!(with_separator("C:\\"), "C:\\");
    }

    #[test]
    fn data_volume_counts_as_boot() {
        assert!(is_boot_root("/System/Volumes/Data"));
        assert!(!is_boot_root("/Volumes/Photos SSD"));
    }

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vols-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_boot_volume_is_000_and_its_guid_is_kept() {
        let ix = Index::open_in_memory().unwrap();
        let d = dir("boot");
        let a = collect(&ix, &d, "0123456789abcdef01234567", 1_000).unwrap();
        assert_eq!(a.len(), 1);
        assert!(a[0].boot && a[0].guid.starts_with("v000") && a[0].mount == boot_mount());
        let b = collect(&ix, &d, "0123456789abcdef01234567", 2_000).unwrap();
        assert_eq!(a[0].guid, b[0].guid, "made once");
        let xml = std::fs::read_to_string(d.join("bzvolumes.xml")).unwrap();
        assert!(xml.contains("lastAssignedBzVolShortId=\"000\""), "{xml}");
        assert!(xml.contains(&a[0].guid));
        let id = std::fs::read_to_string(d.join("bzvol_system_volume/bzvol_id.xml")).unwrap();
        assert!(id.contains(&format!(
            "vguid=\"{}\" associated_hguid=\"0123456789abcdef01234567\"",
            a[0].guid
        )));
    }

    #[test]
    fn another_drive_gets_the_next_short_id_and_a_detached_one_stays_listed() {
        let ix = Index::open_in_memory().unwrap();
        let d = dir("ext");
        let missing = PathBuf::from("/Volumes/Gone SSD");
        let drive = Drive {
            id: "uuid-1234".into(),
            label: "Gone SSD".into(),
            root: missing.clone(),
            stable: true,
        };
        ix.record_drive(&drive, 500).unwrap();
        ix.mark_pending(
            "/Volumes/Gone SSD/a.txt",
            &crate::index::Stat {
                size: 7,
                ..Default::default()
            },
        )
        .unwrap();
        let v = collect(&ix, &d, "0123456789abcdef01234567", 9_000_000).unwrap();
        assert_eq!(v.len(), 2);
        let ext = &v[1];
        assert!(ext.guid.starts_with("v001") && !ext.boot && !ext.attached);
        assert_eq!(ext.mount, "/Volumes/Gone SSD/");
        assert_eq!(
            ext.last_seen_ms, 500_000,
            "frozen at the index's last sight"
        );
        assert_eq!(ext.totals.sel_files, 1);
        assert!(
            !v[0].included || v[0].totals.sel_files == 0,
            "the boot volume holds none of it"
        );
        let later = collect(&ix, &d, "0123456789abcdef01234567", 99_000_000).unwrap();
        assert_eq!(later[1].guid, ext.guid);
        assert_eq!(later[1].last_seen_ms, 500_000, "still frozen");
        assert!(std::fs::read_to_string(d.join("bzvolumes.xml"))
            .unwrap()
            .contains("lastAssignedBzVolShortId=\"001\""));
    }
}
