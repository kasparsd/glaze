//! Offline audit of local files against the backup index.

use crate::excludes::Excludes;
use crate::index::{FileState, Index, Stat};
use crate::{scan::hash_file, Result};
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct VerifyReport {
    pub verified: u64,
    pub pending: u64,
    pub rejected: u64,
    pub untracked: u64,
    pub modified: u64,
    pub excluded: u64,
    pub unreadable: u64,
}

impl VerifyReport {
    pub fn is_clean(&self) -> bool {
        self.pending == 0
            && self.rejected == 0
            && self.untracked == 0
            && self.modified == 0
            && self.unreadable == 0
    }
}

pub fn verify(
    index: &Index,
    roots: &[PathBuf],
    excludes: &Excludes,
    check_sha1: bool,
) -> Result<VerifyReport> {
    let mut report = VerifyReport::default();
    let mut seen = HashSet::new();
    for root in roots {
        let excluded = std::cell::Cell::new(0);
        let walker = walkdir::WalkDir::new(root)
            .follow_links(false)
            .follow_root_links(false)
            .into_iter()
            .filter_entry(|entry| {
                let keep = entry.depth() == 0
                    || !excludes.is_excluded(entry.path(), entry.file_type().is_dir());
                if !keep {
                    excluded.set(excluded.get() + 1);
                }
                keep
            });
        for entry in walker {
            let Ok(entry) = entry else {
                report.unreadable += 1;
                continue;
            };
            if !entry.file_type().is_file() || !seen.insert(entry.path().to_path_buf()) {
                continue;
            }
            let (Some(key), Ok(meta)) = (
                entry.path().to_str(),
                std::fs::symlink_metadata(entry.path()),
            ) else {
                report.unreadable += 1;
                continue;
            };
            if !meta.is_file() {
                report.unreadable += 1;
                continue;
            }
            match index.get(key)? {
                None => report.untracked += 1,
                // Back after a deletion and not scanned yet: it needs a new version.
                Some(row) if row.deleted_at.is_some() => report.pending += 1,
                Some(row) => match row.state {
                    FileState::Pending => report.pending += 1,
                    FileState::Rejected => report.rejected += 1,
                    FileState::Uploaded if row.stat != Stat::of(&meta) => report.modified += 1,
                    FileState::Uploaded if check_sha1 => match hash_file(entry.path()) {
                        Ok(sha1) if row.sha1.as_deref() == Some(sha1.as_slice()) => {
                            report.verified += 1
                        }
                        Ok(_) => report.modified += 1,
                        Err(_) => report.unreadable += 1,
                    },
                    FileState::Uploaded => report.verified += 1,
                },
            }
        }
        report.excluded += excluded.get();
    }
    Ok(report)
}
