//! `bzclient restore-account`: restore files from a Backblaze account's backups the way the
//! official Restore App does (docs/protocol/spec.md section 6): sign in with password and a
//! second factor as device `restoreclient`, pick a computer, browse and tick files in the
//! server-side tree, have the server build a candidate list, download each file from the vault,
//! check it against the list's SHA-1, and write it under `--to`. It needs no local backup state.

use crate::{Answers, AnyResult};
use bzengine::restore_write::{self, Staged, WriteError};
use bzkit::live_client::restore::{Computer, RestoreSession, RestoreStats, TreeFolder};
use bzkit::live_client::{LiveClient, LiveEndpoints};
use bzkit::restore::Candidate;
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;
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
    /// Save the server's candidate list here and download nothing.
    pub save_list: Option<PathBuf>,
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
    if a.to.is_none() && a.save_list.is_none() {
        return Err("--to <destination> is required to restore".into());
    }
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
    if let Some(file) = &a.save_list {
        let mut text = String::new();
        for u in &urls {
            text.push_str(&rt.block_on(client.fetch_candidate_text(u))?);
        }
        std::fs::write(file, &text).map_err(|e| format!("{}: {e}", file.display()))?;
        println!(
            "saved {} candidate lines to {}; nothing was downloaded",
            text.lines().count(),
            file.display()
        );
        return Ok(std::process::ExitCode::SUCCESS);
    }
    let to = a.to.as_deref().ok_or("--to <destination> is required")?;
    let mut cands = Vec::new();
    for u in &urls {
        cands.extend(rt.block_on(client.fetch_candidates(u))?);
    }
    if cands.is_empty() {
        return Err("nothing to restore: the selection holds no files".into());
    }

    let mut st = RestoreStats {
        start_ms: start,
        ..RestoreStats::default()
    };
    let mut failures = Vec::new();
    for file in plan(&cands) {
        st.selected_files += 1;
        st.selected_bytes += file.size;
        // As the Restore App: `--to` is a folder, and each file lands under its full path.
        let rel = relative(file.path);
        let result = match &file.shape {
            Ok(shape) => restore_file(to, &rel, file.size, shape, |c| {
                fetch_chunk(&rt, &client, &s, &hguid, c)
            }),
            Err(why) => Err((why.clone(), false)),
        };
        match result {
            Ok(warn) => {
                let dest = to.join(&rel);
                if let Some(w) = warn {
                    eprintln!("warning: {}: {w}", dest.display());
                }
                st.restored_files += 1;
                st.restored_bytes += file.size;
                let verified = match &file.shape {
                    Ok(Shape::Parts(p)) => format!("SHA-1 of each of {} parts verified", p.len()),
                    _ => "SHA-1 verified".into(),
                };
                println!(
                    "restored {} -> {} ({} bytes, {verified})",
                    file.path,
                    dest.display(),
                    file.size
                );
            }
            Err((e, corrupt)) => {
                st.failed_files += 1;
                st.failed_bytes += file.size;
                if corrupt {
                    st.corrupted_files += 1;
                    st.corrupted_bytes += file.size;
                }
                eprintln!("failed {}: {e}", file.path);
                failures.push(file.path.to_string());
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
        Err(format!("{} of {} files failed", failures.len(), st.selected_files).into())
    }
}

/// How one file of the candidate list is put together.
#[derive(Debug)]
enum Shape<'a> {
    /// One line with the whole file.
    Whole(&'a Candidate),
    /// A large file's parts, in order.
    Parts(Vec<&'a Candidate>),
}

struct PlannedFile<'a> {
    path: &'a str,
    size: u64,
    /// Why the file cannot be restored, when its lines are not a shape the server is known to send.
    shape: Result<Shape<'a>, String>,
}

/// The chunk column `k<type>_n<hex>`: its type and number.
fn chunk_column(c: &Candidate) -> Option<(&str, u32)> {
    let (kind, n) = c.chunk.split_once("_n")?;
    Some((kind, u32::from_str_radix(n, 16).ok()?))
}

/// The parts of a large file, in order, if `lines` are exactly what production lists for one
/// (production list, 2026-12-12, spec section 6): a header `k1_n<count>` with no fguid and the
/// whole file's size, and lines `k5_n<0..count>` with the same fileId, each with its own part's
/// size. The parts must add up to the header's size. Returns that size and the parts in order.
fn parts_of<'a>(lines: &[&'a Candidate]) -> Option<(u64, Vec<&'a Candidate>)> {
    let mut head = None;
    let mut parts = Vec::new();
    for c in lines {
        match chunk_column(c)? {
            ("k1", count) if head.is_none() => head = Some((*c, count)),
            ("k5", n) => parts.push((n, *c)),
            _ => return None,
        }
    }
    let (head, count) = head?;
    parts.sort_by_key(|p| p.0);
    let complete = count > 0
        && parts.len() == count as usize
        && parts
            .iter()
            .enumerate()
            .all(|(i, (n, c))| *n as usize == i && c.file_id == head.file_id && c.size > 0)
        && parts.iter().map(|p| p.1.size).sum::<u64>() == head.size;
    complete.then(|| (head.size, parts.into_iter().map(|p| p.1).collect()))
}

/// Group the candidate list by path. Anything that is neither one whole file (`k0`) nor a
/// complete set of parts is refused: writing some of it under the final name would look like a
/// complete file.
fn plan(cands: &[Candidate]) -> Vec<PlannedFile<'_>> {
    let mut groups: BTreeMap<&str, Vec<&Candidate>> = BTreeMap::new();
    for c in cands {
        groups.entry(&c.path).or_default().push(c);
    }
    groups
        .into_iter()
        .map(|(path, lines)| {
            let shape = match lines.as_slice() {
                [c] if matches!(chunk_column(c), Some(("k0", _))) => Ok((c.size, Shape::Whole(c))),
                _ => parts_of(&lines).map(|(size, p)| (size, Shape::Parts(p))).ok_or_else(|| {
                    format!(
                        "the restore list holds {} entries that are not one whole file or a complete set of parts; nothing was written for it",
                        lines.len()
                    )
                }),
            };
            PlannedFile {
                path,
                // A whole file's line, or a large file's header, carries the file's size; for a
                // list that fits neither, the largest line is the best figure for the summary.
                size: match &shape {
                    Ok((size, _)) => *size,
                    Err(_) => lines.iter().map(|c| c.size).max().unwrap_or(0),
                },
                shape: shape.map(|(_, s)| s),
            }
        })
        .collect()
}

/// Download, check and write one file under `root`, overwriting nothing (see
/// `bzengine::restore_write`). It appears under its name only when every chunk has passed its
/// SHA-1 and the size is the listed one. A large file is held in memory one part at a time. The
/// error's flag says whether bytes came back but did not match. On success: a warning if the
/// modification time could not be set.
fn restore_file(
    root: &Path,
    rel: &Path,
    size: u64,
    shape: &Shape,
    mut fetch: impl FnMut(&Candidate) -> Result<Vec<u8>, (String, bool)>,
) -> Result<Option<String>, (String, bool)> {
    let werr = |e: WriteError| (e.to_string(), false);
    let wrong_size = || {
        (
            "the downloaded bytes do not match the size in the candidate list".to_string(),
            true,
        )
    };
    let chunks = match shape {
        Shape::Whole(c) => std::slice::from_ref(c),
        Shape::Parts(p) => p.as_slice(),
    };
    // Before the download: a name that is taken, or a linked folder on the way, ends it here.
    restore_write::preflight(root, rel).map_err(werr)?;
    let mut staged = Staged::create(root, rel).map_err(werr)?;
    let mut written = 0u64;
    for (i, c) in chunks.iter().enumerate() {
        let data = fetch(c).map_err(|(e, corrupt)| match shape {
            Shape::Parts(_) => (format!("part {} of {}: {e}", i + 1, chunks.len()), corrupt),
            Shape::Whole(_) => (e, corrupt),
        })?;
        if hex::encode(Sha1::digest(&data)) != c.sha1 {
            return Err((
                "the downloaded bytes do not match the SHA-1 in the candidate list".into(),
                true,
            ));
        }
        // Each line lists its own bytes: the whole file, or one part (production, 2026-12-12).
        if data.len() as u64 != c.size {
            return Err(wrong_size());
        }
        written += data.len() as u64;
        if written > size {
            return Err(wrong_size());
        }
        staged.write_all(&data).map_err(werr)?;
    }
    if written != size {
        return Err(wrong_size());
    }
    // The modification time, as the Restore App restores it (Unix ms, CONFIRMED).
    let when = u64::from_str_radix(&chunks[0].modified, 16)
        .ok()
        .map(|ms| std::time::UNIX_EPOCH + Duration::from_millis(ms));
    Ok(staged.commit(when).map_err(werr)?.mtime_warning)
}

/// Tries per chunk. The vault can fail one request and serve the next (production returned HTTP
/// 500 from a storage pod for one part, 2026-12-12); the official app retries too.
const ATTEMPTS: u32 = 5;

/// Run `fetch` until it succeeds or has failed [`ATTEMPTS`] times, waiting 1, 2, 4 and 8 s.
fn retrying<T>(
    mut fetch: impl FnMut() -> Result<T, String>,
    mut wait: impl FnMut(Duration),
) -> Result<T, String> {
    let mut attempt = 1;
    loop {
        match fetch() {
            Err(e) if attempt < ATTEMPTS => {
                eprintln!("download failed, trying again: {e}");
                wait(Duration::from_secs(1 << (attempt - 1)));
                attempt += 1;
            }
            Err(e) => return Err(format!("{e} (tried {ATTEMPTS} times)")),
            done => return done,
        }
    }
}

/// Download one chunk (a whole file, or a part) from the vault.
fn fetch_chunk(
    rt: &tokio::runtime::Runtime,
    c: &LiveClient,
    s: &RestoreSession,
    hguid: &str,
    cand: &Candidate,
) -> Result<Vec<u8>, (String, bool)> {
    let want = [(cand.fguid.clone(), cand.sha1.clone())];
    let f = retrying(
        || {
            let got = rt
                .block_on(c.download_from_vault(s, hguid, &want))
                .map_err(|e| e.to_string())?;
            let f = got
                .into_iter()
                .find(|f| f.fguid == cand.fguid)
                .ok_or("the vault did not answer for this file")?;
            if !f.ok {
                return Err(format!("the vault refused it: {}", f.reason));
            }
            Ok(f)
        },
        std::thread::sleep,
    )
    .map_err(|e| (e, false))?;
    if f.sealed {
        return Err((
            "the vault returned the file encrypted (private encryption key): not supported".into(),
            false,
        ));
    }
    f.data
        .ok_or_else(|| ("the vault reply holds no file".into(), false))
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

    use super::{plan, restore_file, Candidate, Shape};
    use sha1::{Digest, Sha1};

    fn line(path: &str, chunk: &str, data: &[u8], size: u64) -> Candidate {
        Candidate {
            file_id: "0".repeat(16),
            chunk: chunk.into(),
            fguid: String::from_utf8_lossy(data).into_owned(),
            sha1: hex::encode(Sha1::digest(data)),
            create: "0".repeat(16),
            modified: "0000018bcfe5687b".into(),
            size,
            path: path.into(),
        }
    }

    /// The production shape of a large file (2026-12-12): a header with the whole size, then
    /// the parts, each with its own size (here out of order).
    fn large() -> Vec<Candidate> {
        let mut header = line("/big", "k1_n00003", b"", 11);
        header.sha1 = String::new();
        vec![
            header,
            line("/big", "k5_n00002", b"end", 3),
            line("/big", "k5_n00000", b"one.", 4),
            line("/big", "k5_n00001", b"two.", 4),
        ]
    }

    #[test]
    fn a_large_file_is_put_together_in_part_order() {
        let d = tempfile::tempdir().unwrap();
        let lines = large();
        let files = plan(&lines);
        assert_eq!((files.len(), files[0].size), (1, 11));
        let shape = files[0].shape.as_ref().unwrap();
        restore_file(d.path(), Path::new("big"), 11, shape, |c| {
            Ok(c.fguid.clone().into_bytes())
        })
        .unwrap();
        assert_eq!(std::fs::read(d.path().join("big")).unwrap(), b"one.two.end");
    }

    #[test]
    fn a_failed_part_leaves_nothing() {
        let lines = large();
        let files = plan(&lines);
        let shape = files[0].shape.as_ref().unwrap();
        // A refused part, wrong bytes, and parts that do not add up to the listed size.
        type Fetch = fn(&Candidate) -> Result<Vec<u8>, (String, bool)>;
        let cases: [(Fetch, u64); 3] = [
            (
                |c| match c.chunk.as_str() {
                    "k5_n00001" => Err(("refused".into(), false)),
                    _ => Ok(c.fguid.clone().into_bytes()),
                },
                11,
            ),
            (|_| Ok(b"wrong".to_vec()), 11),
            (|c| Ok(c.fguid.clone().into_bytes()), 12),
        ];
        for (fetch, size) in cases {
            let d = tempfile::tempdir().unwrap();
            assert!(restore_file(d.path(), Path::new("big"), size, shape, fetch).is_err());
            assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn a_download_is_retried_a_few_times() {
        let mut waits = Vec::new();
        let mut calls = 0;
        let ok = super::retrying(
            || {
                calls += 1;
                if calls < 3 {
                    Err("500".to_string())
                } else {
                    Ok(calls)
                }
            },
            |d| waits.push(d.as_secs()),
        );
        assert_eq!((ok, waits.clone()), (Ok(3), vec![1, 2]));
        waits.clear();
        let err = super::retrying(
            || Err::<(), _>("500".to_string()),
            |d| waits.push(d.as_secs()),
        );
        assert_eq!(err, Err("500 (tried 5 times)".to_string()));
        assert_eq!(waits, [1, 2, 4, 8]);
    }

    #[test]
    fn whole_files_and_refused_shapes() {
        let whole = [line("/a", "k0_n00000", b"x", 1)];
        assert!(matches!(plan(&whole)[0].shape, Ok(Shape::Whole(_))));
        let refused = |l: &[Candidate]| plan(l)[0].shape.is_err();
        // A missing part, a repeated part, no header, a lone part, a part of another file.
        let mut l = large();
        l.remove(2);
        assert!(refused(&l));
        let mut l = large();
        l[1].chunk = "k5_n00000".into();
        assert!(refused(&l));
        assert!(refused(&large()[1..]));
        assert!(refused(&large()[1..2]));
        let mut l = large();
        l[3].file_id = "1".repeat(16);
        assert!(refused(&l));
        // Parts that do not add up to the header's size, and the old guess (every line with the
        // whole size), which production does not send.
        let mut l = large();
        l[1].size = 4;
        assert!(refused(&l));
        let mut l = large();
        l.iter_mut().for_each(|c| c.size = 11);
        assert!(refused(&l));
        assert!(refused(&[
            line("/a", "k0_n00000", b"x", 1),
            line("/a", "k0_n00000", b"y", 1)
        ]));
    }
}
