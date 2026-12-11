//! What the official client keeps besides the `bz_done` logs, read for `inherit` (read-only).
//!
//! Layout and evidence are in docs/protocol/spec.md ("The official client's local state"). The
//! short version, as seen on 10.0.4.1081 under Windows (CONFIRMED on two installs):
//!
//! | what | where |
//! |---|---|
//! | hguid | `bzdata/bzreports/bzhost_testimony_x.xml` (`hguid=`), `<install dir>/bzinstall.xml` |
//! | cluster | the same two files (`cluster_num=`), every fguid's `_c<NNN>` |
//! | host name sent as `nqhost` | `bzhost_testimony_x.xml` (`nqhost_hex=`), `bzdata/bzinfo.xml` (`online_hostname=`) |
//! | host public key (`bzpostp`) | `<install dir>/userPub.pem` |
//! | host private key | **nowhere on the machine**: Backblaze holds it (escrow) |
//! | fileId counter | `bzdata/bzbackup/bzlastassignedfileid.dat`: the last id, lowercase hex, no padding, no newline |
//! | path to fileId | `bzdata/bzbackup/bzfileids.dat`: `<16 hex>\t<path>` and `x<16 hex>_<n>_<5 hex>\t<path>` |
//!
//! Nothing here is written, locked or changed. Values are read leniently and every disagreement
//! between two sources is reported, because two clients running on one hguid, or a half-copied
//! folder, would corrupt the backup.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// Most of a small state file we are willing to read.
const SMALL_FILE_MAX: u64 = 4 << 20;

pub(crate) fn read_small(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > SMALL_FILE_MAX {
        return None;
    }
    std::fs::read(path)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// The text between `<tag` and the next `>`.
fn element<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let mut from = 0;
    while let Some(i) = text[from..].find(&open) {
        let start = from + i + open.len();
        // `<bzcluster` must not match `<bzclusters`.
        if text[start..]
            .chars()
            .next()
            .is_some_and(|c| c.is_whitespace() || c == '/' || c == '>')
        {
            let end = text[start..].find('>').map_or(text.len(), |e| start + e);
            return Some(&text[start..end]);
        }
        from = start;
    }
    None
}

/// The value of `name="…"` in `text` (the first one, whole-word).
pub(crate) fn attr(text: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let mut from = 0;
    while let Some(i) = text[from..].find(&needle) {
        let at = from + i;
        let boundary = at == 0
            || text[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_whitespace() || c == '<');
        let vstart = at + needle.len();
        if boundary {
            let end = text[vstart..].find('"')?;
            return Some(text[vstart..vstart + end].to_string());
        }
        from = vstart;
    }
    None
}

pub(crate) fn valid_hguid(s: &str) -> bool {
    s.len() == 24
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(crate) fn valid_cluster(s: &str) -> bool {
    s.len() == 3 && s.bytes().all(|b| b.is_ascii_digit())
}

/// One value and where it was read.
#[derive(Clone, Debug)]
pub(crate) struct Sourced {
    pub value: String,
    pub source: &'static str,
}

/// Collects candidate values for one fact and judges them together.
#[derive(Debug, Default)]
pub(crate) struct Candidates(Vec<Sourced>);

impl Candidates {
    pub fn add(&mut self, source: &'static str, value: Option<String>) {
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            self.0.push(Sourced { value, source });
        }
    }

    /// The agreed value, or the problem. `valid` filters malformed values into problems too.
    pub fn decide(
        &self,
        what: &str,
        valid: impl Fn(&str) -> bool,
        problems: &mut Vec<String>,
    ) -> Option<String> {
        if self.0.is_empty() {
            problems.push(format!("no {what} found in the official client's state"));
            return None;
        }
        let mut ok = true;
        for c in &self.0 {
            if !valid(&c.value) {
                problems.push(format!(
                    "{what} in {} is not in the expected form",
                    c.source
                ));
                ok = false;
            }
        }
        let distinct: BTreeSet<&str> = self.0.iter().map(|c| c.value.as_str()).collect();
        if distinct.len() > 1 {
            let detail: Vec<String> = self
                .0
                .iter()
                .map(|c| format!("{} says {}", c.source, c.value))
                .collect();
            problems.push(format!(
                "the official state disagrees about the {what}: {}",
                detail.join("; ")
            ));
            ok = false;
        }
        ok.then(|| self.0[0].value.clone())
    }
}

/// The identity facts read from the files (not the log).
#[derive(Debug, Default)]
pub(crate) struct IdentityFiles {
    pub hguid: Candidates,
    pub cluster: Candidates,
    pub nqhost: Option<String>,
    pub account_id: Option<String>,
    /// `ibs_code` in `bzhost_testimony_x.xml`: `ibs_` and 24 hex on a host that used "Inherit
    /// Backup State", `none` otherwise (CONFIRMED, official sync_host_info sends it). `None` here
    /// for `none` or anything that doesn't have that shape.
    pub ibs_code: Option<String>,
    /// The cluster authority URL in `bzinstall.xml`, to compare with the one Glaze derives.
    pub ca_url: Option<String>,
    pub install_dir: Option<PathBuf>,
    pub bzinstall_found: bool,
    pub testimony_found: bool,
}

/// Where an install keeps `userPub.pem` and `bzinstall.xml`: `--install-dir`, next to or above
/// the `bzdata` folder, then the places the Windows installer uses. macOS places are ASSUMED
/// (no Mac install has been inspected): `bzdata` sits inside `/Library/Backblaze.bzpkg`.
pub(crate) fn install_candidates(bzdata: &Path, explicit: Option<&Path>) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    if let Some(e) = explicit {
        v.push(e.to_path_buf());
    }
    v.push(bzdata.to_path_buf());
    if let Some(parent) = bzdata.parent() {
        v.push(parent.to_path_buf());
    }
    if cfg!(windows) {
        v.push(PathBuf::from(r"C:\Program Files\Backblaze"));
        v.push(PathBuf::from(r"C:\Program Files (x86)\Backblaze"));
    }
    if cfg!(target_os = "macos") {
        v.push(PathBuf::from("/Library/Backblaze.bzpkg"));
    }
    let mut seen = BTreeSet::new();
    v.retain(|p| seen.insert(p.clone()));
    v
}

/// The first candidate directory holding `name`.
pub(crate) fn find_in(candidates: &[PathBuf], name: &str) -> Option<PathBuf> {
    candidates
        .iter()
        .map(|d| d.join(name))
        .find(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file()))
}

/// `ibs_` followed by 24 lowercase hex.
pub(crate) fn valid_ibs_code(c: &str) -> bool {
    c.strip_prefix("ibs_")
        .is_some_and(|h| h.len() == 24 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

pub(crate) fn read_identity_files(bzdata: &Path, candidates: &[PathBuf]) -> IdentityFiles {
    let mut out = IdentityFiles::default();
    if let Some(t) = read_small(&bzdata.join("bzreports").join("bzhost_testimony_x.xml")) {
        if let Some(e) = element(&t, "host_testimony") {
            out.testimony_found = true;
            out.hguid.add("bzhost_testimony_x.xml", attr(e, "hguid"));
            out.cluster
                .add("bzhost_testimony_x.xml", attr(e, "cluster_num"));
            out.nqhost = attr(e, "nqhost_hex")
                .and_then(|h| hex::decode(h).ok())
                .and_then(|b| String::from_utf8(b).ok())
                .filter(|s| !s.is_empty());
            out.ibs_code = attr(e, "ibs_code").filter(|c| valid_ibs_code(c));
        }
    }
    if let Some(path) = find_in(candidates, "bzinstall.xml") {
        if let Some(t) = read_small(&path) {
            out.bzinstall_found = true;
            out.install_dir = path.parent().map(Path::to_path_buf);
            if let Some(e) = element(&t, "bzuniqueid") {
                out.hguid.add("bzinstall.xml", attr(e, "hguid"));
            }
            if let Some(e) = element(&t, "bzcluster") {
                out.cluster.add("bzinstall.xml", attr(e, "cluster_num"));
                out.ca_url = attr(e, "bzcaurl");
            }
        }
    }
    if out.nqhost.is_none() {
        out.nqhost = read_small(&bzdata.join("bzinfo.xml"))
            .and_then(|t| element(&t, "myidentity").and_then(|e| attr(e, "online_hostname")))
            .filter(|s| !s.is_empty());
    }
    // The reply the client last got from `sync_host_info`, cached. Its tokens are not read: a
    // fresh one needs only the host key (spec §5). The account id and cluster help cross-check.
    if let Some(t) = read_small(&bzdata.join("bzreports").join("bzdc_synchostinfo.xml")) {
        out.cluster
            .add("bzdc_synchostinfo.xml", attr(&t, "cluster_num"));
        out.account_id = attr(&t, "hexAccountId").filter(|s| !s.is_empty());
    }
    out
}

/// Whether the log or the id files say anything else is wrong, as one line per reading.
#[derive(Debug, Default)]
pub(crate) struct FileIds {
    pub present: bool,
    /// `(path, id)` for the plain lines: slot 0.
    pub plain: Vec<(String, u64)>,
    /// `(path, part index, id)` for the `x…` lines: slot `part + 1`.
    pub parts: Vec<(String, u64, u64)>,
    pub unparsed: u64,
    pub lines: u64,
    pub versions: BTreeSet<String>,
    pub max: Option<u64>,
}

/// Parse `bzfileids.dat`. Streams the file; a line that does not fit the two shapes is counted.
pub(crate) fn read_bzfileids(path: &Path) -> std::io::Result<FileIds> {
    let mut out = FileIds::default();
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e),
    };
    out.present = true;
    let mut r = BufReader::with_capacity(1 << 20, file);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        if r.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        let mut line = buf.as_slice();
        line = line.strip_suffix(b"\n").unwrap_or(line);
        line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        out.lines += 1;
        let Ok(text) = std::str::from_utf8(line) else {
            out.unparsed += 1;
            continue;
        };
        let Some((key, p)) = text.split_once('\t') else {
            out.unparsed += 1;
            continue;
        };
        if let Some(rest) = key.strip_prefix('x') {
            // x<16 hex>_<n>_<5 hex>
            let mut it = rest.splitn(3, '_');
            let (id, ver, part) = (it.next(), it.next(), it.next());
            match (
                id.filter(|s| s.len() == 16)
                    .and_then(|s| u64::from_str_radix(s, 16).ok()),
                ver.filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())),
                part.filter(|s| s.len() == 5)
                    .and_then(|s| u64::from_str_radix(s, 16).ok()),
            ) {
                (Some(id), Some(ver), Some(part)) => {
                    out.versions.insert(ver.to_string());
                    out.max = Some(out.max.map_or(id, |m| m.max(id)));
                    out.parts.push((p.to_string(), part, id));
                }
                _ => out.unparsed += 1,
            }
        } else if key.len() == 16 {
            match u64::from_str_radix(key, 16) {
                Ok(id) => {
                    out.max = Some(out.max.map_or(id, |m| m.max(id)));
                    out.plain.push((p.to_string(), id));
                }
                Err(_) => out.unparsed += 1,
            }
        } else {
            out.unparsed += 1;
        }
    }
    Ok(out)
}

/// `bzlastassignedfileid.dat`: the last id given out, lowercase hex without padding.
pub(crate) fn read_last_assigned(path: &Path) -> Result<Option<u64>, String> {
    let Some(text) = read_small(path) else {
        return Ok(None);
    };
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    u64::from_str_radix(t, 16)
        .map(Some)
        .map_err(|_| "bzlastassignedfileid.dat is not a hexadecimal number".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attr_matches_whole_words_only() {
        let t = r#"<a nohguid="x" hguid="abc" other="1"/>"#;
        assert_eq!(attr(t, "hguid").as_deref(), Some("abc"));
        assert_eq!(attr(t, "missing"), None);
    }

    #[test]
    fn element_does_not_match_a_longer_tag() {
        let t = r#"<bzclusters x="1"/><bzcluster cluster_num="003"/>"#;
        let e = element(t, "bzcluster").unwrap();
        assert_eq!(attr(e, "cluster_num").as_deref(), Some("003"));
    }

    #[test]
    fn candidates_disagreeing_is_a_problem() {
        let mut c = Candidates::default();
        c.add("a", Some("1".into()));
        c.add("b", Some("2".into()));
        let mut p = Vec::new();
        assert!(c.decide("thing", |_| true, &mut p).is_none());
        assert_eq!(p.len(), 1);
    }
}
