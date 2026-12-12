//! Exclusion rules: the official Backblaze client's own list (`official_excludes.tsv`), used for
//! every destination. It has two tiers, as there: *fixed* rules always apply, and *editable*
//! rules (including the file types) are defaults a user can override. Users add glob patterns to
//! skip more; a pattern starting with `!` keeps files an editable rule would skip. Paths are
//! matched lowercased with `/` separators.
//!
//! User patterns work like JavaScript and `.gitignore` globs: `*` and `?` stay within one name,
//! `**` crosses folders, a pattern not starting with `/` matches at any depth, and a matched
//! folder takes everything in it.

use crate::error::{Error, Result};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use std::path::Path;

const OFFICIAL: &str = include_str!("official_excludes.tsv");

/// Which operating system's rules apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Mac,
    Windows,
    Linux,
}

impl Os {
    #[must_use]
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        }
    }

    fn column(self) -> &'static str {
        match self {
            Os::Mac => "mac",
            Os::Windows => "win",
            Os::Linux => "linux",
        }
    }
}

/// One rule in the shape of the official `excludefname_rule`: every clause that is set must match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    editable: bool,
    /// Matched after the path's first character: `/` on macOS, the drive letter on Windows.
    starts_with: Option<String>,
    contains: Vec<String>,
    does_not_contain: Vec<String>,
    ends_with: Option<String>,
    extension: Option<String>,
}

impl Rule {
    /// A line of `official_excludes.tsv` that applies to `os`.
    fn parse(line: &str, os: Os) -> Option<Self> {
        let mut f = line.split('\t');
        let editable = match f.next()? {
            "fixed" => false,
            "editable" => true,
            _ => return None, // comments
        };
        let platform = f.next()?;
        if platform != "all" && platform != os.column() {
            return None;
        }
        let mut clause = || f.next().filter(|s| *s != "*").map(str::to_owned);
        let starts_with = clause();
        let contains = [clause(), clause()].into_iter().flatten().collect();
        let does_not_contain =
            clause().map_or_else(Vec::new, |s| s.split('|').map(str::to_owned).collect());
        Some(Rule {
            editable,
            starts_with,
            contains,
            does_not_contain,
            ends_with: clause(),
            extension: clause(),
        })
    }

    /// `roots` are the strings `starts_with` is tried against.
    fn matches(&self, norm: &str, roots: &[&str], is_dir: bool) -> bool {
        // A directory is pruned only when everything inside it would match too, which a clause
        // about the file name (or a negative one) can't promise.
        if is_dir
            && (!self.does_not_contain.is_empty()
                || self.ends_with.is_some()
                || self.extension.is_some())
        {
            return false;
        }
        self.starts_with
            .as_ref()
            .is_none_or(|s| roots.iter().any(|r| r.starts_with(s.as_str())))
            && self.contains.iter().all(|c| contains(norm, c))
            && !self.does_not_contain.iter().any(|d| contains(norm, d))
            && self
                .ends_with
                .as_ref()
                .is_none_or(|e| norm.ends_with(e.as_str()))
            && self
                .extension
                .as_ref()
                .is_none_or(|x| norm.rsplit_once('.').is_some_and(|(_, e)| e == x))
    }
}

/// `hay.contains(needle)` without `str::contains`, whose searcher computes a two-way table on every
/// call: with a few hundred rules tried per path that setup was a quarter of a scan's CPU. The
/// needles here are short, so a scan for the first byte and a compare is faster.
fn contains(hay: &str, needle: &str) -> bool {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    let Some((&first, rest)) = n.split_first() else {
        return true;
    };
    if h.len() < n.len() {
        return false;
    }
    let last_start = h.len() - n.len();
    let mut i = 0;
    while i <= last_start {
        match h[i..=last_start].iter().position(|&b| b == first) {
            None => return false,
            Some(p) => {
                i += p;
                if &h[i + 1..i + n.len()] == rest {
                    return true;
                }
                i += 1;
            }
        }
    }
    false
}

/// The official rules for `os`.
#[must_use]
pub fn official_rules(os: Os) -> Vec<Rule> {
    OFFICIAL
        .lines()
        .filter_map(|l| Rule::parse(l, os))
        .collect()
}

#[derive(Clone, Debug)]
pub struct Excludes {
    os: Os,
    rules: Vec<Rule>,
    /// The user's patterns: what to skip, and (`!`) what to keep despite an editable rule.
    skip: GlobSet,
    /// Skip patterns written with a trailing `/`, which name folders only.
    skip_dirs: GlobSet,
    keep: GlobSet,
    /// Normalized absolute prefixes that are always skipped (e.g. bzclient's own data dir).
    prefixes: Vec<String>,
}

/// Lowercased, `/`-separated form of a path, used for matching.
#[must_use]
pub fn normalize(path: &Path) -> String {
    let s = path.to_string_lossy().to_lowercase();
    if std::path::MAIN_SEPARATOR == '\\' {
        let s = s.replace('\\', "/");
        // Canonical Windows paths carry a `\\?\` prefix, which would hide the drive letter.
        s.strip_prefix("//?/").map(str::to_owned).unwrap_or(s)
    } else {
        s
    }
}

/// One user pattern, ready to match whole paths.
struct Pattern {
    /// Matches the named file or folder itself.
    item: String,
    folders_only: bool,
}

impl Pattern {
    /// `None` for a blank pattern.
    fn parse(written: &str) -> Result<Option<Self>> {
        // These would otherwise be taken literally and silently match nothing.
        let extglob = ["!(", "@(", "+("].iter().any(|s| written.contains(s))
            || ["*(", "?("].iter().any(|s| {
                written
                    .split_once(s)
                    .and_then(|(_, rest)| rest.split_once(')'))
                    .is_some_and(|(group, _)| group.contains('|'))
            });
        if extglob {
            return Err(Error::Other(format!(
                "exclude pattern: {written}: extended globs such as !(a) and +(a|b) are not \
                 supported; use {{a,b}} or several patterns"
            )));
        }
        let mut p = written.to_lowercase();
        if std::path::MAIN_SEPARATOR == '\\' {
            p = p.replace('\\', "/");
        }
        let folders_only = p.ends_with('/');
        let p = p.trim_end_matches('/');
        if p.is_empty() {
            return Ok(None);
        }
        let drive = p.as_bytes().get(1) == Some(&b':');
        let item = if p.starts_with('/') || p.starts_with("**/") || drive {
            p.to_owned()
        } else {
            format!("**/{p}")
        };
        Ok(Some(Pattern { item, folders_only }))
    }

    /// Matches everything inside a matched folder.
    fn contents(&self) -> String {
        format!("{}/**", self.item)
    }
}

fn glob(pattern: &str) -> Result<globset::Glob> {
    Ok(GlobBuilder::new(pattern).literal_separator(true).build()?)
}

impl Excludes {
    /// # Errors
    /// If a glob pattern is invalid.
    pub fn new(rules: Vec<Rule>, globs: &[String], always_skip: &[&Path]) -> Result<Self> {
        let mut skip = GlobSetBuilder::new();
        let mut skip_dirs = GlobSetBuilder::new();
        let mut keep = GlobSetBuilder::new();
        for g in globs {
            // `!(` is an extended glob, not a "keep" pattern starting with `(`.
            let (keeps, written) = match g.strip_prefix('!') {
                Some(rest) if !rest.starts_with('(') => (true, rest),
                _ => (false, g.as_str()),
            };
            let Some(p) = Pattern::parse(written)? else {
                continue;
            };
            let set = if keeps { &mut keep } else { &mut skip };
            set.add(glob(&p.contents())?);
            if !p.folders_only {
                set.add(glob(&p.item)?);
            } else if !keeps {
                skip_dirs.add(glob(&p.item)?);
            }
        }
        Ok(Excludes {
            os: Os::current(),
            rules,
            skip: skip.build()?,
            skip_dirs: skip_dirs.build()?,
            keep: keep.build()?,
            prefixes: always_skip.iter().map(|p| normalize(p)).collect(),
        })
    }

    /// The official rules for this OS plus user `globs`, always skipping `always_skip`
    /// (bzclient's own state).
    ///
    /// # Errors
    /// If a glob pattern is invalid.
    pub fn with_defaults(globs: &[String], always_skip: &[&Path]) -> Result<Self> {
        Self::new(official_rules(Os::current()), globs, always_skip)
    }

    /// Is `path` excluded? `is_dir` lets directory rules prune the walk.
    #[must_use]
    pub fn is_excluded(&self, path: &Path, is_dir: bool) -> bool {
        let mut norm = normalize(path);
        if is_dir && !norm.ends_with('/') {
            norm.push('/');
        }
        let own = self.prefixes.iter().any(|p| {
            norm.starts_with(p.as_str())
                && (norm.len() == p.len() || p.ends_with('/') || norm.as_bytes()[p.len()] == b'/')
        });
        let bare = norm.trim_end_matches('/');
        if own || self.skip.is_match(bare) || (is_dir && self.skip_dirs.is_match(bare)) {
            return true;
        }
        let mut chars = norm.chars();
        chars.next();
        let after_first = chars.as_str();
        // The official rules apply to every volume, so on a Mac they are also tried from the
        // top of an external one.
        let in_volume = (self.os == Os::Mac)
            .then(|| norm.strip_prefix("/volumes/")?.split_once('/'))
            .flatten()
            .map_or(after_first, |(_, rest)| rest);
        let roots = [after_first, in_volume];
        // A kept file may sit in a folder an editable rule names, so with any `!` pattern those
        // rules stop pruning folders.
        let kept = !self.keep.is_empty() && (is_dir || self.keep.is_match(bare));
        self.rules
            .iter()
            .any(|r| !(r.editable && kept) && r.matches(&norm, &roots, is_dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(os: Os, globs: &[&str]) -> Excludes {
        let globs: Vec<String> = globs.iter().map(|g| (*g).to_owned()).collect();
        let mut ex = Excludes::new(official_rules(os), &globs, &[]).unwrap();
        ex.os = os;
        ex
    }

    fn file(ex: &Excludes, p: &str) -> bool {
        ex.is_excluded(Path::new(p), false)
    }

    fn dir(ex: &Excludes, p: &str) -> bool {
        ex.is_excluded(Path::new(p), true)
    }

    #[test]
    fn contains_agrees_with_str_contains() {
        let hays = [
            "",
            "a",
            "abc",
            "/users/a/library/caches/x",
            "aab",
            "abab",
            "ñandú/ünï",
        ];
        let needles = [
            "",
            "a",
            "ab",
            "b",
            "abc",
            "aab",
            "/caches/",
            "ba",
            "abd",
            "ü",
            "ñandú/ünï!",
        ];
        for h in hays {
            for n in needles {
                assert_eq!(contains(h, n), h.contains(n), "{h:?} {n:?}");
            }
        }
    }

    #[test]
    fn every_line_of_the_list_parses() {
        for line in OFFICIAL.lines().filter(|l| !l.starts_with('#')) {
            assert_eq!(line.split('\t').count(), 8, "{line}");
        }
        for os in [Os::Mac, Os::Windows, Os::Linux] {
            for r in official_rules(os) {
                assert!(
                    r.starts_with.is_some()
                        || !r.contains.is_empty()
                        || r.ends_with.is_some()
                        || r.extension.is_some(),
                    "a rule with no clause would exclude everything: {r:?}"
                );
            }
        }
    }

    #[test]
    fn mac_rules() {
        let ex = on(Os::Mac, &[]);
        for p in [
            "/Users/a/Library/Caches/thing.db",
            "/Users/a/Library/CloudStorage/Dropbox/a.txt",
            "/Users/a/.Trash/a.txt",
            "/Users/a/Downloads/Xcode.xip",
            "/Users/a/Downloads/installer.DMG",
            "/Users/a/.DS_Store",
            "/System/Library/a.txt",
            "/Applications/Safari.app/Contents/Info.plist",
            "/Volumes/USB/.Spotlight-V100/a",
            "/Volumes/USB/Backups.backupdb/a",
        ] {
            assert!(file(&ex, p), "{p}");
        }
        for p in [
            "/Users/a/Documents/report.pdf",
            "/Users/a/proj/node_modules/x/index.js",
            "/Users/a/proj/.vscode/settings.json",
            "/Users/a/scratch.tmp",
            "/Volumes/USB/Photos/a.jpg",
        ] {
            assert!(!file(&ex, p), "{p}");
        }
        assert!(dir(&ex, "/Users/a/Library/Caches"), "prunes the folder");
    }

    #[test]
    fn windows_rules() {
        let ex = on(Os::Windows, &[]);
        assert!(file(&ex, "C:/Windows/notepad.txt"));
        assert!(file(&ex, "D:/$Recycle.Bin/a.txt"));
        assert!(file(&ex, "C:/Users/a/AppData/Local/Temp/a.txt"));
        assert!(file(&ex, "C:/Users/a/NTUSER.DAT"));
        assert!(!file(&ex, "C:/Users/a/Documents/report.pdf"));
        let chrome = "C:/Users/a/AppData/Local/Google/Chrome/User Data/Default";
        assert!(file(&ex, &format!("{chrome}/History")));
        assert!(
            !file(&ex, &format!("{chrome}/Bookmarks")),
            "doesNotContain keeps it"
        );
    }

    #[test]
    fn linux_has_the_file_types_and_its_own_two_folders() {
        let ex = on(Os::Linux, &[]);
        assert!(file(&ex, "/home/u/.cache/a"));
        assert!(file(&ex, "/home/u/.local/share/Trash/a"));
        assert!(file(&ex, "/home/u/disk.iso"));
        assert!(!file(&ex, "/home/u/Library/Caches/a"));
    }

    #[test]
    fn user_patterns_add_to_the_list_and_override_only_editable_rules() {
        let ex = on(Os::Mac, &["**/node_modules/**", "!*.dmg", "!*.xip"]);
        assert!(file(&ex, "/Users/a/proj/node_modules/x.js"), "added");
        assert!(!file(&ex, "/Users/a/Downloads/a.dmg"), "editable: kept");
        assert!(file(&ex, "/Users/a/Downloads/a.iso"), "still skipped");
        assert!(file(&ex, "/Users/a/Downloads/a.xip"), "fixed: not kept");
    }

    #[test]
    fn user_globs_work_like_javascript_and_gitignore_ones() {
        let skips = |pattern: &str, path: &str| file(&on(Os::Linux, &[pattern]), path);
        // A name matches at any depth, and a matched folder takes what is in it.
        assert!(skips("build", "/home/u/p/build"));
        assert!(skips("build", "/home/u/p/src/build/out.dat"));
        assert!(!skips("build", "/home/u/p/rebuild/out.dat"));
        assert!(skips("build/**", "/home/u/p/build/a/b.dat"));
        assert!(!skips("build/**", "/home/u/p/build"));
        // `*` and `?` stay within one name; `**` crosses folders.
        assert!(skips("photos/*.jpg", "/home/u/photos/b.jpg"));
        assert!(!skips("photos/*.jpg", "/home/u/photos/raw/d.jpg"));
        assert!(skips("photos/**/*.jpg", "/home/u/photos/raw/d.jpg"));
        assert!(skips("*.MKV", "/home/u/a/b.mkv"));
        assert!(skips("*.{jpg,cr2}", "/home/u/a.cr2"));
        assert!(skips("a?.txt", "/home/u/ab.txt"));
        assert!(skips("[ab].txt", "/home/u/b.txt"));
        // A leading `/` anchors at the top.
        assert!(skips("/home/u/tmp", "/home/u/tmp/a"));
        assert!(!skips("/u/tmp", "/home/u/tmp/a"));
        // A trailing `/` names folders only.
        let ex = on(Os::Linux, &["out/"]);
        assert!(dir(&ex, "/home/u/out"));
        assert!(file(&ex, "/home/u/out/a"));
        assert!(!file(&ex, "/home/u/out"), "a file called `out`");
    }

    #[test]
    fn extended_globs_are_an_error_but_brackets_in_names_are_not() {
        for g in ["!(a).txt", "+(a|b).txt", "@(a).txt", "*(a|b).txt", "!!(a)"] {
            assert!(Excludes::with_defaults(&[g.into()], &[]).is_err(), "{g}");
        }
        for g in ["report (1).pdf", "*(copy).txt", "!keep (1).dmg", ""] {
            assert!(Excludes::with_defaults(&[g.into()], &[]).is_ok(), "{g}");
        }
    }

    #[test]
    fn own_data_dir_is_skipped_on_path_boundaries() {
        let ex = Excludes::with_defaults(&[], &[Path::new("/data/u/.bzclient")]).unwrap();
        assert!(file(&ex, "/data/u/.bzclient/index.sqlite"));
        assert!(dir(&ex, "/data/u/.bzclient"));
        assert!(!file(&ex, "/data/u/.bzclientx/keep.txt"));
    }
}
