//! `bzclient restore-account`: restore files from a Backblaze account's backups the way the
//! official Restore App does (docs/protocol/spec.md section 6): sign in with password and a
//! second factor as device `restoreclient`, pick a computer, browse and tick files in the
//! server-side tree, have the server build a candidate list, download each file from the vault,
//! check it against the list's SHA-1, and write it under `--to`. It needs no local backup state.

use crate::{Answers, AnyResult};
use bzkit::live_client::restore::{Computer, RestoreSession, RestoreStats, TreeFolder};
use bzkit::live_client::{LiveClient, LiveEndpoints};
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

/// Walk `path` from the root (`load_tree` then `folders_and_files` per level, the app's order).
/// The segments are matched case-insensitively against folder names; `C:\users\me` and
/// `C:/users/me` are the same. A macOS host's tree has one top folder named `/` (production,
/// 2026-12-11), so an absolute path such as `/Users/me/a.txt` starts in it.
fn resolve(
    rt: &tokio::runtime::Runtime,
    c: &LiveClient,
    s: &RestoreSession,
    hguid: &str,
    path: &str,
) -> AnyResult<Target> {
    let mut level: Vec<TreeFolder> = rt.block_on(c.tree_load(s, hguid, "0", true))?;
    let mut segs: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    if path.starts_with('/') && level.iter().any(|f| f.name == "/") {
        segs.insert(0, "/");
    }
    let _ = rt.block_on(c.tree_folders_and_files(s, hguid, "0"))?;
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
            match resolve(&rt, &client, &s, &hguid, b)? {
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
    for p in &a.paths {
        match resolve(&rt, &client, &s, &hguid, p)? {
            Target::Folder(id) => rt.block_on(client.tree_check(&s, &hguid, &id, false, true))?,
            Target::File(fid) => rt.block_on(client.tree_check(&s, &hguid, &fid, true, true))?,
        };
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

    let mut st = RestoreStats {
        start_ms: start,
        selected_files: cands.len() as u64,
        ..RestoreStats::default()
    };
    st.selected_bytes = cands.iter().map(|c| c.size).sum();
    let mut failures = Vec::new();
    for c in &cands {
        // As the Restore App: `--to` is a folder, and each file lands under its full path.
        let dest = to.join(relative(&c.path));
        match fetch_one(&rt, &client, &s, &hguid, c, &dest) {
            Ok(n) => {
                // The modification time, as the Restore App restores it (Unix ms, CONFIRMED).
                if let Ok(ms) = u64::from_str_radix(&c.modified, 16) {
                    let t = std::time::UNIX_EPOCH + Duration::from_millis(ms);
                    if let Err(e) = std::fs::File::options()
                        .write(true)
                        .open(&dest)
                        .and_then(|f| f.set_modified(t))
                    {
                        eprintln!(
                            "warning: {}: modification time not set ({e})",
                            dest.display()
                        );
                    }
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
        Err(format!("{} of {} files failed", failures.len(), cands.len()).into())
    }
}

/// Download one file, check its SHA-1 and size against the candidate record, and write it
/// without overwriting. The error's flag says whether the bytes came back but did not match.
fn fetch_one(
    rt: &tokio::runtime::Runtime,
    c: &LiveClient,
    s: &RestoreSession,
    hguid: &str,
    cand: &bzkit::restore::Candidate,
    dest: &Path,
) -> Result<u64, (String, bool)> {
    let plain = |e: String| (e, false);
    if dest.exists() {
        return Err(plain(format!(
            "{} already exists (server path {:?})",
            dest.display(),
            cand.path
        )));
    }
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
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| plain(e.to_string()))?;
    }
    let tmp = dest.with_extension("bzrestore-part");
    std::fs::write(&tmp, data).map_err(|e| plain(e.to_string()))?;
    std::fs::rename(&tmp, dest).map_err(|e| plain(e.to_string()))?;
    Ok(data.len() as u64)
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
}
