//! Exclusion rules. Built-in rules mirror the real `bzexcluderules_*.xml` predicate shape
//! (contains / endsWith / file extension) as in client-swift's `ExcludeRuleSet`; users add glob
//! patterns. Paths are matched lowercased with `/` separators, so one rule set works on every OS.

use crate::error::Result;
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    Contains(String),
    EndsWith(String),
    Extension(String),
    /// Compound rule matching Backblaze's `bzexcluderules_*.xml` schema: every `Some` clause must
    /// match simultaneously (and `does_not_contain`, when set, must NOT match).
    Compound {
        starts_with: Option<String>,
        contains_1: Option<String>,
        contains_2: Option<String>,
        does_not_contain: Option<String>,
        ends_with: Option<String>,
        has_file_extension: Option<String>,
    },
}

impl Rule {
    fn matches(&self, norm: &str, is_dir: bool) -> bool {
        match self {
            Rule::Contains(s) => norm.contains(s.as_str()),
            Rule::EndsWith(s) => norm.ends_with(s.as_str()),
            Rule::Extension(x) => norm.rsplit_once('.').is_some_and(|(_, e)| e == x),
            Rule::Compound {
                starts_with,
                contains_1,
                contains_2,
                does_not_contain,
                ends_with,
                has_file_extension,
            } => {
                // Never prune a whole directory when a file-level or negative clause could pass
                // on descendants inside it.
                if is_dir
                    && (does_not_contain.is_some()
                        || ends_with.is_some()
                        || has_file_extension.is_some())
                {
                    return false;
                }
                let trimmed = norm.trim_start_matches('/');
                // `map_or(true, …)` instead of `is_none_or` (stabilized in Rust 1.82; the
                // workspace MSRV is 1.80).
                starts_with
                    .as_ref()
                    .is_none_or(|s| norm.starts_with(s.as_str()) || trimmed.starts_with(s.as_str()))
                    && contains_1
                        .as_ref()
                        .is_none_or(|c| norm.contains(c.as_str()))
                    && contains_2
                        .as_ref()
                        .is_none_or(|c| norm.contains(c.as_str()))
                    && does_not_contain
                        .as_ref()
                        .is_none_or(|d| !norm.contains(d.as_str()))
                    && ends_with
                        .as_ref()
                        .is_none_or(|e| norm.ends_with(e.as_str()))
                    && has_file_extension.as_ref().is_none_or(|x| {
                        norm.trim_end_matches('/')
                            .rsplit_once('.')
                            .is_some_and(|(_, ext)| ext == x)
                    })
            }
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
        }) || self.rules.iter().any(|r| r.matches(&norm, is_dir))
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

    #[test]
    fn compound_rule_supports_multi_clause_and_does_not_contain() {
        let rule = Rule::Compound {
            starts_with: Some("users/".into()),
            contains_1: Some("/appdata/".into()),
            contains_2: Some("/cache/".into()),
            does_not_contain: Some("/keep/".into()),
            ends_with: None,
            has_file_extension: Some("dat".into()),
        };
        let ex = Excludes::new(vec![rule], &[], &[]).unwrap();
        assert!(ex.is_excluded(
            Path::new("/Users/alice/AppData/Local/Cache/state.dat"),
            false
        ));
        assert!(
            !ex.is_excluded(
                Path::new("/Users/alice/AppData/Local/Cache/keep/state.dat"),
                false
            ),
            "does_not_contain prevents exclusion"
        );
        assert!(
            !ex.is_excluded(Path::new("/Users/alice/AppData/Local/Cache"), true),
            "directory is not pruned when does_not_contain or extension is present"
        );
        assert!(!ex.is_excluded(
            Path::new("/Users/alice/AppData/Local/Cache/state.txt"),
            false
        ));
    }
}
