//! `bzclient restore-account`: restore files from a Backblaze account's backups the way the
//! official Restore App does (docs/protocol/spec.md section 6): sign in with password and a
//! second factor as device `restoreclient`, pick a computer, browse and tick files in the
//! server-side tree, have the server build a candidate list, download each file from the vault,
//! check it against the list's SHA-1, and write it under `--to`. It needs no local backup state.

use crate::restore_write::{self, Staged, WriteError};
use crate::{Answers, AnyResult};
use bzkit::live_client::restore::{Computer, RestoreSession, RestoreStats, TreeFolder};
use bzkit::live_client::{LiveClient, LiveEndpoints};
use bzkit::restore::Candidate;
use sha1::{Digest, Sha1};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub struct Args {
    pub server: String,
    pub email: String,
    pub password: Option<String>,
    pub code: Option<String>,
    pub computer: Option<String>,
    pub browse: Option<String>,
    pub paths: Vec<String>,
    pub to: Option<PathBuf>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn pick_computer<'a>(list: &'a [Computer], want: Option<&str>) -> AnyResult<&'a Computer> {
    match want {
        Some(w) => {
            let hits: Vec<&Computer> = list
                .iter()
                .filter(|c| c.hguid == w || c.name.to_lowercase().contains(&w.to_lowercase()))
                .collect();
            match hits.as_slice() {
                [one] => Ok(one),
                [] => Err(format!("no computer matches {w:?} (see the list above)").into()),
                _ => Err(format!("several computers match {w:?}; use its hguid").into()),
            }
        }
        None => match list {
            [one] => Ok(one),
            [] => Err("this account has no computers with a backup".into()),
            _ => Err("several computers: choose one with --computer <hguid or name>".into()),
        },
    }
}

fn norm(s: &str) -> String {
    s.trim_end_matches(':').to_lowercase()
}

/// Where a typed path lands in the server's tree.
enum Target {
    Folder(String),
    File(String),
}

/// The root level of the tree, loaded once per run. The Restore App makes its one `load_tree` of
/// folder `0` with `reload: true` when it opens the tree; reloading again after something was
/// ticked is not something the app does, and a reload may well drop the server-side selection
/// (production, 2026-12-12: a run naming two files restored only the last; see
/// `docs/approach/backblaze-security-review.md`). So the root is read once and reused.
#[derive(Default)]
struct Root(Option<Vec<TreeFolder>>);

/// Walk `path` from the root (`load_tree` then `folders_and_files` per level, the app's order).
/// The segments are matched case-insensitively against folder names; `C:\users\me` and
/// `C:/users/me` are the same. A macOS host's tree has one top folder named `/` (production,
/// 2026-12-11), so an absolute path such as `/Users/me/a.txt` starts in it.
fn resolve(
    rt: &tokio::runtime::Runtime,
    c: &LiveClient,
    s: &RestoreSession,
    hguid: &str,
    root: &mut Root,
    path: &str,
) -> AnyResult<Target> {
    let mut level: Vec<TreeFolder> = match &root.0 {
        Some(l) => l.clone(),
        None => {
            let l = rt.block_on(c.tree_load(s, hguid, "0", true))?;
            let _ = rt.block_on(c.tree_folders_and_files(s, hguid, "0"))?;
            root.0 = Some(l.clone());
            l
        }
    };
    let mut segs: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    if path.starts_with('/') && level.iter().any(|f| f.name == "/") {
        segs.insert(0, "/");
    }
    let mut parent = "0".to_string();
    for (i, seg) in segs.iter().enumerate() {
        let last = i + 1 == segs.len();
        if let Some(f) = level.iter().find(|f| norm(&f.name) == norm(seg)) {
            if last {
                return Ok(Target::Folder(f.id.clone()));
            }
            parent.clone_from(&f.id);
            // The app's order on opening a folder: its subfolders, then its own listing.
            level = rt.block_on(c.tree_load(s, hguid, &parent, false))?;
            let _ = rt.block_on(c.tree_folders_and_files(s, hguid, &parent))?;
            continue;
        }
        if last {
            let (_, files) = rt.block_on(c.tree_folders_and_files(s, hguid, &parent))?;
            if let Some(f) = files
                .iter()
                .find(|f| f.name.to_lowercase() == seg.to_lowercase())
            {
                return Ok(Target::File(f.fid.clone()));
            }
        }
        let names: Vec<&str> = level.iter().map(|f| f.name.as_str()).collect();
        return Err(format!("{path:?}: nothing called {seg:?} here; folders: {names:?}").into());
    }
    Err(format!("{path:?} names no folder or file").into())
}

fn relative(server_path: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for seg in server_path.split(['/', '\\']).filter(|p| !p.is_empty()) {
        let seg = seg.trim_end_matches(':');
        if seg.is_empty() || seg == ".." || seg == "." {
            continue;
        }
        out.push(seg);
    }
    out
}

pub fn run(a: Args) -> AnyResult<std::process::ExitCode> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let client = LiveClient::new(LiveEndpoints::from_destination(&a.server)?, None)?;
    let answers = Answers {
        password: a.password.clone(),
        code: a.code.clone(),
    };
    let s = rt.block_on(client.restore_sign_in(&a.email, |c| answers.answer(c)))?;
    let computers = rt.block_on(client.list_computers(&s))?;
    println!("computers:");
    for c in &computers {
        println!(
            "  {}  {}  {} files, {} bytes{}",
            c.hguid,
            c.name,
            c.files,
            c.bytes,
            if c.private_encryption {
                "  (private encryption key: not supported)"
            } else {
                ""
            }
        );
    }
    if a.paths.is_empty() && a.browse.is_none() && a.computer.is_none() {
        return Ok(std::process::ExitCode::SUCCESS);
    }
    let comp = pick_computer(&computers, a.computer.as_deref())?;
    if comp.private_encryption {
        return Err(
            "this computer uses a private encryption key; restoring it is not supported yet".into(),
        );
    }
    let hguid = comp.hguid.clone();

    if let Some(b) = &a.browse {
        let (folders, files) = if b.is_empty() {
            let f = rt.block_on(client.tree_load(&s, &hguid, "0", true))?;
            (f, Vec::new())
        } else {
            match resolve(&rt, &client, &s, &hguid, &mut Root::default(), b)? {
                Target::Folder(id) => {
                    rt.block_on(client.tree_folders_and_files(&s, &hguid, &id))?
                }
                Target::File(_) => return Err(format!("{b:?} is a file").into()),
            }
        };
        for f in folders {
            println!("  dir   {}", f.name);
        }
        for f in files {
            println!("  file  {}  {} bytes", f.name, f.size);
        }
        return Ok(std::process::ExitCode::SUCCESS);
    }
    let to =
        a.to.as_deref()
            .ok_or("--to <destination> is required to restore")?;
    if a.paths.is_empty() {
        return Err("name what to restore: one or more paths (see --browse)".into());
    }

    let start = now_ms();
    let mut root = Root::default();
    let mut selected = 0;
    for p in &a.paths {
        let n = match resolve(&rt, &client, &s, &hguid, &mut root, p)? {
            Target::Folder(id) => rt.block_on(client.tree_check(&s, &hguid, &id, false, true))?,
            Target::File(fid) => rt.block_on(client.tree_check(&s, &hguid, &fid, true, true))?,
        };
        // Ticking only adds. A smaller count means the server lost an earlier pick: stop before
        // restoring a different set of files than was asked for.
        if n < selected {
            return Err(format!(
                "the server's selection shrank from {selected} to {n} files after {p:?}; nothing was restored"
            )
            .into());
        }
        selected = n;
    }
    let restore_id = rt.block_on(client.create_candidate_list(&s, &hguid))?;
    let mut urls = None;
    for i in 0..120 {
        if i > 0 {
            std::thread::sleep(Duration::from_secs(1));
        }
        if let Some(u) = rt.block_on(client.candidate_list_status(&s, &hguid, &restore_id))? {
            urls = Some(u);
            break;
        }
    }
    let urls = urls.ok_or("the server did not finish the candidate list in two minutes")?;
    let mut cands = Vec::new();
    for u in &urls {
        cands.extend(rt.block_on(client.fetch_candidates(u))?);
    }
    if cands.is_empty() {
        return Err("nothing to restore: the selection holds no files".into());
    }

    let plan = plan(&cands);
    let mut st = RestoreStats {
        start_ms: start,
        selected_files: (plan.restore.len() + plan.refused.len()) as u64,
        ..RestoreStats::default()
    };
    st.selected_bytes = cands.iter().map(|c| c.size).sum();
    let mut failures = Vec::new();
    // Multipart files are refused up front, before any byte is written, and say so by name.
    for r in &plan.refused {
        st.failed_files += 1;
        st.failed_bytes += r.bytes;
        eprintln!("failed {}: {}", r.path, r.message());
        failures.push(r.path.clone());
    }
    for c in plan.restore {
        // As the Restore App: `--to` is a folder, and each file lands under its full path.
        let rel = relative(&c.path);
        match fetch_one(&rt, &client, &s, &hguid, c, to, &rel) {
            Ok((n, warn)) => {
                let dest = to.join(&rel);
                if let Some(w) = warn {
                    eprintln!("warning: {}: {w}", dest.display());
                }
                st.restored_files += 1;
                st.restored_bytes += n;
                println!(
                    "restored {} -> {} ({n} bytes, SHA-1 verified)",
                    c.path,
                    dest.display()
                );
            }
            Err((e, corrupt)) => {
                st.failed_files += 1;
                st.failed_bytes += c.size;
                if corrupt {
                    st.corrupted_files += 1;
                    st.corrupted_bytes += c.size;
                }
                eprintln!("failed {}: {e}", c.path);
                failures.push(c.path.clone());
            }
        }
    }
    st.finish_ms = now_ms();
    if let Err(e) = rt.block_on(client.upload_restore_stats(&s, &hguid, &restore_id, &st)) {
        eprintln!("warning: restore statistics were not accepted ({e})");
    }
    if failures.is_empty() {
        Ok(std::process::ExitCode::SUCCESS)
    } else {
        Err(format!(
            "{} of {} files failed",
            failures.len(),
            st.selected_files
        )
        .into())
    }
}

/// A file the candidate list holds in several entries, or as something other than a whole file.
/// Restoring it needs the parts put back together, and how the server lists them is not settled
/// (see [`plan`]), so it is refused instead of guessed.
#[derive(Debug, PartialEq, Eq)]
struct Refused {
    path: String,
    /// Candidate entries the list holds for the path.
    entries: usize,
    bytes: u64,
}

impl Refused {
    fn message(&self) -> String {
        format!(
            "this file is stored in {} parts; multipart restore is not supported yet (nothing was written for it)",
            self.entries
        )
    }
}

struct Plan<'a> {
    restore: Vec<&'a Candidate>,
    refused: Vec<Refused>,
}

/// Split the candidate list into whole files to restore and multipart files to refuse.
///
/// A file over 100 MiB is uploaded as 10 MiB parts, each with its own fileId and fguid
/// (docs/protocol/spec.md section 4), and production's list for a 200 MiB file held one candidate
/// per part under the same path (observed 2026-12-12: 20 parts of one path; the list's order, the
/// completion record and the total size are not captured, UNKNOWN). So a path is multipart when
/// the list holds more than one entry for it, or when an entry's chunk column is not a whole
/// file's `k0_...`. Anything doubtful is refused: writing one part under the final name looks
/// like a complete file.
fn plan(cands: &[Candidate]) -> Plan<'_> {
    let mut order: Vec<&str> = Vec::new();
    let mut groups: std::collections::HashMap<&str, Vec<&Candidate>> = Default::default();
    for c in cands {
        groups
            .entry(c.path.as_str())
            .or_insert_with(|| {
                order.push(c.path.as_str());
                Vec::new()
            })
            .push(c);
    }
    let mut out = Plan {
        restore: Vec::new(),
        refused: Vec::new(),
    };
    for path in order {
        let g = &groups[path];
        let whole = |c: &Candidate| c.chunk.split('_').next() == Some("k0");
        if g.len() == 1 && whole(g[0]) {
            out.restore.push(g[0]);
        } else {
            out.refused.push(Refused {
                path: path.to_string(),
                entries: g.len(),
                bytes: g.iter().map(|c| c.size).sum(),
            });
        }
    }
    out
}

/// Download one file, check its SHA-1 and size against the candidate record, and write it under
/// `root` without overwriting anything (see `restore_write`). The error's flag says whether the
/// bytes came back but did not match. On success: the size and a warning if the modification time
/// could not be set.
fn fetch_one(
    rt: &tokio::runtime::Runtime,
    c: &LiveClient,
    s: &RestoreSession,
    hguid: &str,
    cand: &Candidate,
    root: &Path,
    rel: &Path,
) -> Result<(u64, Option<String>), (String, bool)> {
    let plain = |e: String| (e, false);
    let werr = |e: WriteError| plain(format!("{e} (server path {:?})", cand.path));
    // Before the download: a name that is taken, or a linked folder on the way, ends it here.
    restore_write::preflight(root, rel).map_err(werr)?;
    let got = rt
        .block_on(c.download_from_vault(s, hguid, &[(cand.fguid.clone(), cand.sha1.clone())]))
        .map_err(|e| plain(e.to_string()))?;
    let f = got
        .iter()
        .find(|f| f.fguid == cand.fguid)
        .ok_or_else(|| plain("the vault did not answer for this file".into()))?;
    if !f.ok {
        return Err(plain(format!("the vault refused it: {}", f.reason)));
    }
    if f.sealed {
        return Err(plain(
            "the vault returned the file encrypted (private encryption key): not supported".into(),
        ));
    }
    let data = f
        .data
        .as_ref()
        .ok_or_else(|| plain("the vault reply holds no file".into()))?;
    if data.len() as u64 != cand.size || hex::encode(Sha1::digest(data)) != cand.sha1 {
        return Err((
            "the downloaded bytes do not match the SHA-1 or size in the candidate list".into(),
            true,
        ));
    }
    // The modification time, as the Restore App restores it (Unix ms, CONFIRMED).
    let when = u64::from_str_radix(&cand.modified, 16)
        .ok()
        .map(|ms| std::time::UNIX_EPOCH + Duration::from_millis(ms));
    let mut staged = Staged::create(root, rel).map_err(werr)?;
    staged.write_all(data).map_err(werr)?;
    let done = staged.commit(when).map_err(werr)?;
    Ok((data.len() as u64, done.mtime_warning))
}

#[cfg(test)]
mod dest_tests {
    use super::relative;
    use std::path::Path;

    #[test]
    fn files_land_under_their_full_path() {
        let to = Path::new("/tmp/out");
        assert_eq!(
            to.join(relative("/Users/me/a-b/c.txt")),
            Path::new("/tmp/out/Users/me/a-b/c.txt")
        );
        assert_eq!(
            to.join(relative("C:\\users\\wine\\x.txt")),
            Path::new("/tmp/out/C/users/wine/x.txt")
        );
    }

    use super::{plan, Candidate};

    fn cand(path: &str, chunk: &str, n: u8, size: u64) -> Candidate {
        Candidate {
            file_id: format!("{n:016x}"),
            chunk: chunk.into(),
            fguid: format!("g{n}"),
            sha1: "ab".repeat(20),
            create: "0".repeat(16),
            modified: "0".repeat(16),
            size,
            path: path.into(),
        }
    }

    #[test]
    fn whole_files_are_restored() {
        let l = vec![
            cand("/a.txt", "k0_n00000", 1, 10),
            cand("/b.txt", "k0_n00000", 2, 20),
        ];
        let p = plan(&l);
        assert_eq!(p.restore.len(), 2);
        assert!(p.refused.is_empty());
    }

    /// 20 parts of one path (as production listed a 200 MiB file) are one refused file, however
    /// the parts' chunk column is spelled, and the whole files beside it still restore.
    #[test]
    fn multipart_is_refused_and_small_files_still_restore() {
        let mut l = vec![cand("/small.txt", "k0_n00000", 1, 43)];
        for i in 0..20u8 {
            l.push(cand("/large.bin", &format!("k5_n{i:05x}"), 10 + i, 10_485_760));
        }
        let p = plan(&l);
        assert_eq!(p.restore.len(), 1);
        assert_eq!(p.restore[0].path, "/small.txt");
        assert_eq!(p.refused.len(), 1);
        assert_eq!(p.refused[0].entries, 20);
        assert_eq!(p.refused[0].bytes, 20 * 10_485_760);
        assert_eq!(
            p.refused[0].message(),
            "this file is stored in 20 parts; multipart restore is not supported yet (nothing was written for it)"
        );
        // Same path repeated with whole-file chunk columns is refused too: shape unknown.
        let l2 = vec![
            cand("/x", "k0_n00000", 1, 5),
            cand("/x", "k0_n00000", 2, 5),
        ];
        assert_eq!(plan(&l2).refused.len(), 1);
        // A lone entry that is not a whole file (a part or a reassembly record) is refused.
        for chunk in ["k5_n00000", "k1_n00014", "k-_n-----"] {
            let l3 = vec![cand("/y", chunk, 1, 5)];
            assert_eq!(plan(&l3).refused.len(), 1, "{chunk}");
        }
    }
}
