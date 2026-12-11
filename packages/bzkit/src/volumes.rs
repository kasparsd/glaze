//! The name the official client reports for the computer's top-level (boot) drive.
//!
//! `top_level_drive_name_hex` in `sync_host_info` and in the host testimony (function 0x10011fcb8
//! of macOS `bztransmit` 10.0.4.1082, read by static analysis: CONFIRMED in code, no macOS wire
//! sample). The default is `none`; on a Mac it becomes `Macintosh HD`, then `/Volumes` is listed
//! and, when exactly one entry holds a `System` folder, that entry's name is used instead.
//! Windows keeps `none` (CONFIRMED by the Windows capture).

use std::path::Path;

/// The macOS default when `/Volumes` does not name one startup volume.
pub const MAC_DEFAULT_NAME: &str = "Macintosh HD";

/// The top-level drive name, or `none` off macOS.
#[must_use]
pub fn top_level_drive_name() -> String {
    if cfg!(target_os = "macos") {
        top_level_in(Path::new("/Volumes"))
    } else {
        "none".into()
    }
}

/// The macOS rule applied to `volumes_dir`: the one entry that holds a `System` folder, else the
/// default. Entries that cannot be read are skipped.
#[must_use]
pub fn top_level_in(volumes_dir: &Path) -> String {
    let mut found = Vec::new();
    if let Ok(entries) = std::fs::read_dir(volumes_dir) {
        for e in entries.flatten() {
            // `metadata` follows the `/Volumes/Macintosh HD -> /` link.
            if std::fs::metadata(e.path().join("System")).is_ok_and(|m| m.is_dir()) {
                found.push(e.file_name().to_string_lossy().into_owned());
            }
        }
    }
    match found.as_slice() {
        [one] => one.clone(),
        _ => MAC_DEFAULT_NAME.into(),
    }
}

/// What `sync_host_info` sends: the hex of the name, or the literal `none` for an empty or `none`
/// name (CONFIRMED in code).
#[must_use]
pub fn sync_field(name: &str) -> String {
    if name.is_empty() || name == "none" {
        "none".into()
    } else {
        hex::encode(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_system_folder_names_the_startup_volume() {
        let d = tempfile_dir("one");
        std::fs::create_dir_all(d.join("Mac SSD/System")).unwrap();
        std::fs::create_dir_all(d.join("Photos")).unwrap();
        assert_eq!(top_level_in(&d), "Mac SSD");
    }

    #[test]
    fn none_or_several_fall_back_to_the_default() {
        let d = tempfile_dir("two");
        std::fs::create_dir_all(d.join("A/System")).unwrap();
        std::fs::create_dir_all(d.join("B/System")).unwrap();
        assert_eq!(top_level_in(&d), MAC_DEFAULT_NAME);
        assert_eq!(top_level_in(&d.join("missing")), MAC_DEFAULT_NAME);
    }

    #[test]
    fn the_sync_field_is_hex_or_none() {
        assert_eq!(sync_field("Macintosh HD"), "4d6163696e746f7368204844");
        assert_eq!(sync_field("none"), "none");
        assert_eq!(sync_field(""), "none");
    }

    fn tempfile_dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("volumes-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
}
