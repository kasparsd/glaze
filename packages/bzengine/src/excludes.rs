//! Exclusion rules. Built-in rules mirror the real `bzexcluderules_*.xml` predicate shape
//! (contains / endsWith / file extension) as in client-swift's `ExcludeRuleSet`; users add glob
//! patterns. Paths are matched lowercased with `/` separators, so one rule set works on every OS.

use crate::error::Result;
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use std::path::Path;

#[derive(Clone, Debug)]
pub enum Rule {
    Contains(String),
    EndsWith(String),
    Extension(String),
}

impl Rule {
    fn matches(&self, norm: &str) -> bool {
        match self {
            Rule::Contains(s) => norm.contains(s.as_str()),
            Rule::EndsWith(s) => norm.ends_with(s.as_str()),
            Rule::Extension(x) => norm.rsplit_once('.').is_some_and(|(_, e)| e == x),
        }
    }
}

/// Built-in rules: caches, trash, swap/hibernation, OS metadata, temp files and VM disks —
/// churn the stock client also skips. Windows, macOS and Linux entries all apply everywhere
/// (they are path-shape rules, harmless on other systems).
#[must_use]
pub fn default_rules() -> Vec<Rule> {
    use Rule::{Contains as C, EndsWith as E, Extension as X};
    let c = |s: &str| C(s.into());
    let e = |s: &str| E(s.into());
    vec![
        // macOS
        c("/library/caches/"),
        c("/.trash/"),
        c("/.trashes/"),
        c("/.spotlight-v100/"),
        c("/.fseventsd/"),
        e("/.ds_store"),
        // Windows
        c("/$recycle.bin/"),
        c("/system volume information/"),
        c("/appdata/local/temp/"),
        e("/pagefile.sys"),
        e("/hiberfil.sys"),
        e("/swapfile.sys"),
        e("/thumbs.db"),
        e("/desktop.ini"),
        // Linux / XDG
        c("/.cache/"),
        c("/.local/share/trash/"),
        // dev churn (reproducible from source), as in client-swift's defaults
        c("/node_modules/"),
        c("/.vscode/"),
        e(".tmp"),
        X("vmdk".into()),
    ]
}

#[derive(Clone, Debug)]
pub struct Excludes {
    rules: Vec<Rule>,
    globs: GlobSet,
    /// Normalized absolute prefixes that are always skipped (e.g. bzclient's own data dir).
    prefixes: Vec<String>,
}

/// Lowercased, `/`-separated form of a path, used for matching.
#[must_use]
pub fn normalize(path: &Path) -> String {
    let s = path.to_string_lossy().to_lowercase();
    if std::path::MAIN_SEPARATOR == '\\' {
        s.replace('\\', "/")
    } else {
        s
    }
}

impl Excludes {
    /// # Errors
    /// If a glob pattern is invalid.
    pub fn new(rules: Vec<Rule>, globs: &[String], always_skip: &[&Path]) -> Result<Self> {
        let mut b = GlobSetBuilder::new();
        for g in globs {
            b.add(
                GlobBuilder::new(&g.to_lowercase())
                    .literal_separator(false)
                    .build()?,
            );
        }
        Ok(Excludes {
            rules,
            globs: b.build()?,
            prefixes: always_skip.iter().map(|p| normalize(p)).collect(),
        })
    }

    /// Default rules plus user `globs`, always skipping `always_skip` (bzclient's own state).
    ///
    /// # Errors
    /// If a glob pattern is invalid.
    pub fn with_defaults(globs: &[String], always_skip: &[&Path]) -> Result<Self> {
        Self::new(default_rules(), globs, always_skip)
    }

    /// Is `path` excluded? `is_dir` lets directory rules like `/node_modules/` prune the walk.
    #[must_use]
    pub fn is_excluded(&self, path: &Path, is_dir: bool) -> bool {
        let mut norm = normalize(path);
        if is_dir && !norm.ends_with('/') {
            norm.push('/');
        }
        self.prefixes.iter().any(|p| {
            norm.starts_with(p.as_str())
                && (norm.len() == p.len() || p.ends_with('/') || norm.as_bytes()[p.len()] == b'/')
        }) || self.rules.iter().any(|r| r.matches(&norm))
            || self.globs.is_match(norm.trim_end_matches('/'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn defaults_and_globs() {
        let ex = Excludes::with_defaults(
            &["**/*.log".into(), "**/build/**".into()],
            &[Path::new("/home/u/.bzclient")],
        )
        .unwrap();
        let f = |p: &str| ex.is_excluded(&PathBuf::from(p), false);
        let d = |p: &str| ex.is_excluded(&PathBuf::from(p), true);
        assert!(
            d("/home/u/proj/node_modules"),
            "dir rule prunes the directory itself"
        );
        assert!(f("/home/u/proj/node_modules/x/index.js"));
        assert!(f("/Users/U/Library/Caches/thing.db"), "case-insensitive");
        assert!(f("/home/u/.DS_Store"));
        assert!(f("/home/u/vm/disk.VMDK"));
        assert!(f("/home/u/a.tmp"));
        assert!(f("/home/u/app.log"), "user glob");
        assert!(f("/home/u/proj/build/out.o"), "user glob");
        assert!(f("/home/u/.bzclient/index.sqlite"), "own data dir");
        assert!(d("/home/u/.bzclient"));
        assert!(
            !f("/home/u/.bzclientx/keep.txt"),
            "prefix match respects path boundaries"
        );
        assert!(!f("/home/u/docs/report.pdf"));
        assert!(!f("/home/u/notes.tmpl"));
    }
}
