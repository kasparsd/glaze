//! Runs the real bzclient binary. Nothing here touches the network.

use assert_cmd::Command;

fn bz(data: &std::path::Path) -> Command {
    let mut c = Command::cargo_bin("bzclient").unwrap();
    c.arg("--data")
        .arg(data)
        .env_remove("BZ_PASSWORD")
        .env_remove("BZ_CODE")
        .env_remove("BZCLIENT_PROFILE");
    c
}

fn out(c: &mut Command) -> String {
    let o = c.output().unwrap();
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}

#[test]
fn help_lists_commands() {
    let s = out(Command::cargo_bin("bzclient").unwrap().arg("--help"));
    for cmd in ["signin", "scan", "backup", "watch", "push", "status"] {
        assert!(s.contains(cmd), "{cmd} missing from --help:\n{s}");
    }
}

#[test]
fn scan_then_dry_run_backup_without_signing_in() {
    let state = tempdir().unwrap();
    let tree = tempdir().unwrap();
    std::fs::write(tree.path().join("a.txt"), b"alpha").unwrap();
    std::fs::write(tree.path().join("b.bin"), vec![0u8; 200_000]).unwrap(); // a small file: one chunk
    std::fs::write(tree.path().join("installer.dmg"), b"x").unwrap(); // a type skipped by default

    let s = out(bz(state.path()).arg("scan").arg(tree.path()));
    assert!(
        s.contains("scan: 2 files — 0 unchanged, 2 new/changed, 0 awaiting upload"),
        "{s}"
    );
    assert!(s.contains("1 excluded"), "{s}");

    let s = out(bz(state.path())
        .arg("backup")
        .arg("--dry-run")
        .arg(tree.path()));
    assert!(
        s.contains("scan: 2 files — 0 unchanged, 0 new/changed, 2 awaiting upload"),
        "rescan must not re-queue:\n{s}"
    );
    assert!(
        s.contains("would upload 2 file(s), 200005 bytes → 2 chunk(s) in 1 batch(es)"),
        "{s}"
    );

    let s = out(bz(state.path()).arg("status"));
    assert!(s.contains("not registered"), "{s}");
    assert!(s.contains("2 files — 0 uploaded, 2 pending"), "{s}");
}

#[test]
fn upload_requires_registration() {
    let state = tempdir().unwrap();
    let f = state.path().join("f.txt");
    std::fs::write(&f, b"x").unwrap();
    let mut c = bz(state.path());
    c.arg("push").arg(&f);
    let s = out(&mut c);
    assert!(s.contains("not registered"), "{s}");
    c.assert().failure();
}

#[test]
fn missing_path_is_a_clear_error() {
    let state = tempdir().unwrap();
    let s = out(bz(state.path()).arg("scan").arg(state.path().join("nope")));
    assert!(s.contains("no such file or directory"), "{s}");
}

#[test]
fn named_profile_autocreates_on_use() {
    let state = tempdir().unwrap();
    let tree = tempdir().unwrap();
    std::fs::write(tree.path().join("a.txt"), b"alpha").unwrap();

    // `--profile <name>` is all you need: the profile is created on first use.
    let s = out(bz(state.path())
        .args(["--profile", "photos", "scan"])
        .arg(tree.path()));
    assert!(s.contains("scan: 1 files"), "{s}");
    assert!(state.path().join("profiles/photos/keys").is_dir());
    assert!(state.path().join("profiles/photos/index.sqlite").exists());

    // An invalid profile name is still rejected.
    let s = out(bz(state.path()).args(["--profile", "bad/name", "status"]));
    assert!(s.contains("invalid profile name"), "{s}");
}

#[test]
fn status_all_lists_profiles() {
    let state = tempdir().unwrap();
    let tree = tempdir().unwrap();
    std::fs::write(tree.path().join("a.txt"), b"alpha").unwrap();
    out(bz(state.path()).arg("scan").arg(tree.path())); // creates `default`
    out(bz(state.path())
        .args(["--profile", "photos", "scan"])
        .arg(tree.path()));

    // `status --all` replaces a separate list command; '*' marks the active profile.
    let s = out(bz(state.path()).args(["--profile", "photos", "status", "--all"]));
    assert!(s.contains("default") && s.contains("photos"), "{s}");
    assert!(s.contains("* photos"), "active profile marked:\n{s}");
}

#[test]
fn profiles_are_isolated() {
    let state = tempdir().unwrap();
    let tree_a = tempdir().unwrap();
    let tree_b = tempdir().unwrap();
    std::fs::write(tree_a.path().join("a.txt"), b"alpha").unwrap();
    for n in ["b1.txt", "b2.txt", "b3.txt"] {
        std::fs::write(tree_b.path().join(n), b"beta").unwrap();
    }

    out(bz(state.path())
        .args(["--profile", "alpha", "scan"])
        .arg(tree_a.path()));
    out(bz(state.path())
        .args(["--profile", "beta", "scan"])
        .arg(tree_b.path()));

    // Each profile has its own index with its own counts.
    let a = out(bz(state.path()).args(["--profile", "alpha", "status"]));
    assert!(a.contains("1 files — 0 uploaded, 1 pending"), "alpha:\n{a}");
    let b = out(bz(state.path()).args(["--profile", "beta", "status"]));
    assert!(b.contains("3 files — 0 uploaded, 3 pending"), "beta:\n{b}");

    assert!(state.path().join("profiles/alpha/index.sqlite").exists());
    assert!(state.path().join("profiles/beta/index.sqlite").exists());
}

#[test]
fn backup_records_paths_and_bare_backup_replays_them() {
    let state = tempdir().unwrap();
    let tree = tempdir().unwrap();
    std::fs::write(tree.path().join("a.txt"), b"alpha").unwrap();
    std::fs::write(tree.path().join("skip.iso"), b"iso").unwrap();

    // A bare backup on a fresh profile has nothing to replay.
    let mut c = bz(state.path());
    c.args(["backup", "--dry-run"]);
    let s = out(&mut c);
    assert!(s.contains("none recorded"), "{s}");
    c.assert().failure();

    // Explicit paths + excludes are recorded in profile.json …
    let s = out(bz(state.path())
        .args(["backup", "--dry-run", "--exclude", "**/*.iso"])
        .arg(tree.path()));
    assert!(s.contains("scan: 1 files"), "{s}");
    let meta: serde_json::Value = serde_json::from_slice(
        &std::fs::read(state.path().join("profiles/default/profile.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(meta["name"], "default");
    assert_eq!(meta["sources"].as_array().unwrap().len(), 1);
    assert_eq!(meta["excludes"][0], "**/*.iso");

    // … and a bare backup (or scan) replays them, excludes included.
    std::fs::write(tree.path().join("b.txt"), b"beta").unwrap();
    let s = out(bz(state.path()).args(["backup", "--dry-run"]));
    assert!(s.contains("scan: 2 files"), "{s}");
    assert!(s.contains("1 excluded"), "recorded excludes replayed:\n{s}");
    let s = out(bz(state.path()).arg("status"));
    assert!(
        s.contains("sources: ") && s.contains("excludes: **/*.iso"),
        "{s}"
    );
}

#[test]
fn scan_does_not_record_paths() {
    let state = tempdir().unwrap();
    let tree = tempdir().unwrap();
    std::fs::write(tree.path().join("a.txt"), b"alpha").unwrap();
    out(bz(state.path()).arg("scan").arg(tree.path()));
    let s = out(bz(state.path()).args(["status", "--all"]));
    assert!(s.contains("no recorded paths"), "{s}");
}

#[test]
fn backup_all_and_scan_all_cover_every_recorded_profile() {
    let state = tempdir().unwrap();
    let tree_a = tempdir().unwrap();
    let tree_b = tempdir().unwrap();
    std::fs::write(tree_a.path().join("a.txt"), b"alpha").unwrap();
    for n in ["b1.txt", "b2.txt"] {
        std::fs::write(tree_b.path().join(n), b"beta").unwrap();
    }
    out(bz(state.path())
        .args(["--profile", "alpha", "backup", "--dry-run"])
        .arg(tree_a.path()));
    out(bz(state.path())
        .args(["--profile", "beta", "backup", "--dry-run"])
        .arg(tree_b.path()));
    // A profile that was only scanned has no recorded paths and is skipped.
    out(bz(state.path())
        .args(["--profile", "gamma", "scan"])
        .arg(tree_a.path()));

    let s = out(bz(state.path()).args(["status", "--all"]));
    assert!(s.contains("alpha") && s.contains("1 path"), "{s}");

    std::fs::write(tree_b.path().join("b3.txt"), b"beta").unwrap();
    let mut c = bz(state.path());
    c.args(["backup", "--all", "--dry-run"]);
    let s = out(&mut c);
    c.assert().success();
    assert!(s.contains("[alpha] scan: 1 files"), "{s}");
    assert!(s.contains("[alpha] dry run: would upload 1 file(s)"), "{s}");
    assert!(s.contains("[beta] scan: 3 files"), "{s}");
    assert!(s.contains("[beta] dry run: would upload 3 file(s)"), "{s}");
    assert!(s.contains("[gamma] skipped: no recorded paths"), "{s}");

    let s = out(bz(state.path()).args(["scan", "--all"]));
    assert!(
        s.contains("[alpha] scan: 1 files") && s.contains("[beta] scan: 3 files"),
        "{s}"
    );

    // --all takes no paths or excludes: those come from each profile.
    let mut c = bz(state.path());
    c.args(["backup", "--all"]).arg(tree_a.path());
    c.assert().failure();
}

#[test]
fn backup_all_continues_past_a_failing_profile() {
    let state = tempdir().unwrap();
    let tree_a = tempdir().unwrap();
    let tree_b = tempdir().unwrap();
    std::fs::write(tree_a.path().join("a.txt"), b"alpha").unwrap();
    out(bz(state.path())
        .args(["--profile", "alpha", "backup", "--dry-run"])
        .arg(tree_a.path()));
    // beta records an exclude rule that is not a valid glob, so its run fails.
    out(bz(state.path())
        .args(["--profile", "beta", "backup", "--dry-run", "--exclude", "["])
        .arg(tree_b.path()));

    let mut c = bz(state.path());
    c.args(["backup", "--all", "--dry-run"]);
    let s = out(&mut c);
    c.assert().failure();
    assert!(s.contains("[alpha] dry run: would upload 1 file(s)"), "{s}");
    assert!(s.contains("[beta] error:"), "{s}");
    assert!(s.contains("failed for profile(es): beta"), "{s}");
}

#[test]
fn backup_all_skips_a_missing_source_instead_of_failing() {
    let state = tempdir().unwrap();
    let here = tempdir().unwrap();
    let gone = tempdir().unwrap();
    std::fs::write(here.path().join("a.txt"), b"alpha").unwrap();
    std::fs::write(gone.path().join("b.txt"), b"beta").unwrap();
    out(bz(state.path())
        .args(["backup", "--dry-run"])
        .arg(here.path())
        .arg(gone.path()));
    let gone_path = gone.path().to_path_buf();
    drop(gone); // one recorded source (an unplugged drive) is no longer there

    let mut c = bz(state.path());
    c.args(["backup", "--all", "--dry-run"]);
    let s = out(&mut c);
    c.assert().success();
    assert!(s.contains("is not connected; skipping it"), "{s}");
    assert!(
        s.contains("scan: 1 files"),
        "the present source still scans:\n{s}"
    );
    assert!(s.contains("would upload 2 file(s)"), "{s}");

    // Status lists the absent source and, inside the grace period, only as a note: not a
    // problem, and `status --check` stays quiet about it.
    let j = status_json(state.path());
    let b = &j["backups"][0];
    assert_eq!(b["absent_sources"].as_array().unwrap().len(), 1, "{b}");
    assert!(b["absent_sources"][0]["path"]
        .as_str()
        .unwrap()
        .ends_with(gone_path.file_name().unwrap().to_str().unwrap()));
    let info = b["health"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["condition"] == "drive_absent")
        .unwrap_or_else(|| panic!("no drive_absent in {b}"));
    assert_eq!(info["kind"], "info");
    assert!(info["detail"].as_str().unwrap().contains("not connected"));
    assert!(b["health"]
        .as_array()
        .unwrap()
        .iter()
        .all(|h| h["condition"] != "drives"));
    let o = bz(state.path())
        .args(["status", "--check"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(
        !stderr.contains("DRIVES") && !stderr.contains("DRIVE_ABSENT"),
        "an absent drive inside its grace period must not alarm: {stderr}"
    );
}

#[test]
fn an_explicit_path_that_does_not_exist_is_still_an_error() {
    let state = tempdir().unwrap();
    let mut c = bz(state.path());
    c.arg("backup").arg(state.path().join("typo"));
    let s = out(&mut c);
    c.assert().failure();
    assert!(s.contains("no such file or directory"), "{s}");
}

#[test]
fn watch_all_with_nothing_recorded_is_a_clear_error() {
    let state = tempdir().unwrap();
    let mut c = bz(state.path());
    c.args(["watch", "--all", "--dry-run"]);
    let s = out(&mut c);
    c.assert().failure();
    assert!(s.contains("no profile has recorded paths"), "{s}");
}

#[test]
fn watch_all_runs_one_loop_per_profile() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command as Std, Stdio};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let state = tempdir().unwrap();
    let tree_a = tempdir().unwrap();
    let tree_b = tempdir().unwrap();
    std::fs::write(tree_a.path().join("a.txt"), b"alpha").unwrap();
    std::fs::write(tree_b.path().join("b.txt"), b"beta").unwrap();
    for (p, t) in [("alpha", &tree_a), ("beta", &tree_b)] {
        out(bz(state.path())
            .args(["--profile", p, "backup", "--dry-run"])
            .arg(t.path()));
    }

    let mut child = Std::new(assert_cmd::cargo::cargo_bin("bzclient"))
        .arg("--data")
        .arg(state.path())
        .args(["watch", "--all", "--dry-run", "--debounce-ms", "200"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let (tx, rx) = mpsc::channel();
    let stdout = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });

    let mut seen = Vec::new();
    let wait_for = |needle: &str, seen: &mut Vec<String>| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !seen.iter().any(|l| l.contains(needle)) {
            let left = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                Ok(l) => seen.push(l),
                Err(_) => return false,
            }
        }
        true
    };
    let ok = wait_for("[alpha] watching", &mut seen) && wait_for("[beta] watching", &mut seen);
    let changed = ok && {
        std::thread::sleep(Duration::from_millis(500)); // let the watchers arm
        std::fs::write(tree_b.path().join("new.txt"), b"new").unwrap();
        wait_for("[beta] 1 change(s) queued", &mut seen)
    };
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(ok, "both watch loops should start:\n{}", seen.join("\n"));
    assert!(
        changed,
        "beta's loop should see the change:\n{}",
        seen.join("\n")
    );
    assert!(
        !seen
            .iter()
            .any(|l| l.starts_with("[alpha]") && l.contains("change(s) queued")),
        "alpha's loop must not see beta's change:\n{}",
        seen.join("\n")
    );
}

#[test]
fn signin_requires_a_destination() {
    let state = tempdir().unwrap();
    let mut c = bz(state.path());
    c.env_remove("BZCLIENT_SERVER")
        .args(["signin", "--email", "x@example.test"]);
    let s = out(&mut c);
    c.assert().failure();
    assert!(s.contains("no destination"), "{s}");

    let mut c = bz(state.path());
    c.args([
        "signin",
        "--server",
        "ftp://nope",
        "--email",
        "x@example.test",
    ]);
    let s = out(&mut c);
    c.assert().failure();
    assert!(s.contains("bad server"), "{s}");
}

#[test]
fn restore_needs_registration_and_a_fresh_target() {
    let state = tempdir().unwrap();
    let f = state.path().join("f.txt");
    std::fs::write(&f, b"x").unwrap();
    out(bz(state.path()).arg("scan").arg(&f)); // an (unregistered) backup to restore from
    let mut c = bz(state.path());
    c.arg("restore").arg(&f).arg("--to").arg(&f);
    let s = out(&mut c);
    c.assert().failure();
    assert!(s.contains("already exists"), "{s}");

    let mut c = bz(state.path());
    c.arg("restore")
        .arg(&f)
        .arg("--to")
        .arg(state.path().join("out.txt"));
    let s = out(&mut c);
    c.assert().failure();
    assert!(!state.path().join("out.txt").exists(), "no partial output");
    assert!(!s.is_empty());
}

#[test]
fn backblaze_restore_fails_early() {
    let state = tempdir().unwrap();
    let tree = tempdir().unwrap();
    // Indexed paths are canonical (/private/var on macOS, no `\\?\` prefix on Windows).
    let path = bzengine::profile::canonical_path(tree.path())
        .unwrap()
        .join("alpha.txt");
    std::fs::write(&path, b"alpha").unwrap();
    let default = state.path().join("profiles/default");
    // Older production identities may predate profile metadata and the cluster_hosts field.
    std::fs::create_dir_all(&default).unwrap();
    let identity = serde_json::json!({
        "account_id": "test",
        "cluster_num": "000",
        "hguid": "0123456789abcdef01234567",
        "nqhost": "",
        "auth_token": "",
        "endpoints": {
            "b2_session_url": "http://127.0.0.1:1",
            "ca_base_url": "http://127.0.0.1:1",
            "b2_api_url": "http://127.0.0.1:1"
        }
    });
    std::fs::write(default.join("live-identity.json"), identity.to_string()).unwrap();
    let dest = tree.path().join("restored.txt");
    let mut command = bz(state.path());
    command.arg("restore").arg(&path).arg("--to").arg(&dest);
    let output = out(&mut command);
    command.assert().failure();
    assert!(
        output.contains("restore is unsupported for Backblaze destinations"),
        "{output}"
    );
    assert!(!dest.exists() && !dest.with_extension("bzclient-partial").exists());
    assert!(!default.join("index.sqlite").exists());
}

#[test]
fn status_check_reports_conditions_to_stderr_and_uses_exit_codes_0_1_2() {
    let state = tempdir().unwrap();
    let tree = tempdir().unwrap();
    let file = tree.path().join("alpha.txt");
    std::fs::write(&file, b"alpha").unwrap();

    // 1. Unregistered profile with no completed backup: `status --check -q` exits 1, stdout empty,
    //    holding conditions printed to stderr. (The profile must exist: `status` never creates one.)
    let empty = tempdir().unwrap();
    out(bz(state.path()).arg("scan").arg(empty.path()));
    let o = bz(state.path())
        .args(["status", "--check", "-q"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stdout.is_empty(), "quiet stdout must be empty");
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(
        stderr.contains("UNREGISTERED:")
            && stderr.contains("STALE:")
            && stderr.contains("[exit 1]"),
        "{stderr}"
    );

    // 2. Invalid profile name with `--check`: exits 2 (error / could not tell).
    let o = bz(state.path())
        .args(["--profile", "bad/name", "status", "--check"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));

    // 3. Registered profile with recovery key, recent upload, and no rejected/unreadable files:
    //    `status --check` exits 0.
    let default = state.path().join("profiles/default");
    std::fs::create_dir_all(default.join("keys")).unwrap();
    let identity = serde_json::json!({
        "account_id": "acct",
        "cluster_num": "000",
        "hguid": "0123456789abcdef01234567",
        "nqhost": "box",
        "auth_token": "tok",
        "endpoints": {
            "b2_session_url": "http://127.0.0.1:1",
            "ca_base_url": "http://127.0.0.1:1",
            "b2_api_url": "http://127.0.0.1:1",
            "cluster_hosts": false
        }
    });
    std::fs::write(default.join("live-identity.json"), identity.to_string()).unwrap();
    std::fs::write(default.join("keys/catalog.key"), [7u8; 32]).unwrap();
    let index = bzengine::index::Index::open(&default.join("index.sqlite")).unwrap();
    let stat = bzengine::index::Stat::of(&std::fs::metadata(&file).unwrap());
    let path_str = file.to_str().unwrap();
    index
        .mark_uploaded(path_str, &stat, &bzkit::crypto::sha1(b"alpha"), &[1; 16])
        .unwrap();
    index
        .record_chunk(&bzengine::index::ChunkRecord {
            file_id: 1,
            path: path_str.into(),
            chunk_index: 0,
            offset: 0,
            len: 5,
            sealed_key: vec![1; 16],
            content_sha1: vec![0; 20],
            batch_fguid: "fg".into(),
            cvt: "c000_v0000001_t0001".into(),
            stamp: String::new(),
            uploaded_at: chrono::Utc::now().timestamp(),
        })
        .unwrap();

    let o = bz(state.path())
        .args(["status", "--check"])
        .output()
        .unwrap();
    assert_eq!(
        o.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    let stdout = String::from_utf8_lossy(&o.stdout);
    assert!(stdout.contains("last backup:"), "{stdout}");

    // 4. Record an unreadable file in the index: `status --check` flags `unreadable` and exits 1.
    index
        .mark_unreadable("/secret/locked.db", "permission denied")
        .unwrap();
    let o = bz(state.path())
        .args(["status", "--check"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&o.stdout);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(
        stdout.contains("unreadable: 1 file(s) skipped")
            && stdout.contains("/secret/locked.db — permission denied"),
        "{stdout}"
    );
    assert!(
        stderr.contains("UNREADABLE:")
            && stderr.contains("1 condition(s) hold: unreadable [exit 1]"),
        "{stderr}"
    );
}

#[test]
fn status_all_check_holds_unregistered_profiles_and_exits_1() {
    let state = tempdir().unwrap();

    // No profiles at all: `status --all --check` holds `unregistered` and exits 1.
    let o = bz(state.path())
        .args(["status", "--all", "--check"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(stderr.contains("UNREGISTERED:"), "{stderr}");

    // A profile that exists but is not registered still holds, with a per-profile tag.
    out(bz(state.path()).args(["scan"]).arg(state.path())); // creates profiles/default
    let o = bz(state.path())
        .args(["status", "--all", "--check"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(
        stderr.contains("[default]") && stderr.contains("UNREGISTERED:"),
        "{stderr}"
    );

    // Without --check, `status --all` stays informational and exits 0.
    let o = bz(state.path()).args(["status", "--all"]).output().unwrap();
    assert_eq!(o.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&o.stdout);
    assert!(stdout.contains("default"), "{stdout}");
}

#[test]
fn status_check_ignores_single_acknowledged_chunk_of_incomplete_file() {
    let state = tempdir().unwrap();
    let tree = tempdir().unwrap();
    let file = tree.path().join("big.bin");
    std::fs::write(&file, vec![9u8; 4096]).unwrap();

    // A pending (never-completed) file with one acknowledged chunk: the chunk must NOT
    // count as a completed backup.
    let default = state.path().join("profiles/default");
    std::fs::create_dir_all(default.join("keys")).unwrap();
    let index = bzengine::index::Index::open(&default.join("index.sqlite")).unwrap();
    let path_str = file.to_str().unwrap();
    let stat = bzengine::index::Stat::of(&std::fs::metadata(&file).unwrap());
    index.mark_pending(path_str, &stat).unwrap();
    index
        .record_chunk(&bzengine::index::ChunkRecord {
            file_id: 1,
            path: path_str.into(),
            chunk_index: 0,
            offset: 0,
            len: 4096,
            sealed_key: vec![2; 16],
            content_sha1: vec![0; 20],
            batch_fguid: "fg".into(),
            cvt: "c000_v0000001_t0001".into(),
            stamp: String::new(),
            uploaded_at: chrono::Utc::now().timestamp(),
        })
        .unwrap();
    assert_eq!(index.last_backup_at().unwrap(), None);
    assert_eq!(index.counts().unwrap().uploaded, 0);

    let o = bz(state.path())
        .args(["status", "--check", "-q"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&o.stdout);
    assert!(stdout.is_empty(), "quiet stdout must be empty: {stdout}");
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(stderr.contains("STALE:"), "{stderr}");
    assert!(
        !stderr.contains("last backup ") || !stderr.contains("ago >"),
        "no false last-backup timestamp: {stderr}"
    );
}

#[test]
fn verify_uses_recorded_sources_without_changing_the_index() {
    let state = tempdir().unwrap();
    let tree = tempdir().unwrap();
    std::fs::write(tree.path().join("queued.txt"), b"queued").unwrap();
    bz(state.path())
        .args(["--profile", "audit", "backup", "--dry-run"])
        .arg(tree.path())
        .assert()
        .success();

    let index = state.path().join("profiles/audit/index.sqlite");
    let before = std::fs::read(&index).unwrap();
    std::fs::write(tree.path().join("new.txt"), b"new").unwrap();
    let mut verify = bz(state.path());
    verify
        .args(["verify", "--profile", "audit", "--check-sha1"])
        .env("BZCLIENT_PROFILE", "unused");
    verify.assert().code(1);
    let output = out(&mut verify);
    assert!(
        output.contains("pending: 1; rejected: 0; untracked: 1"),
        "{output}"
    );
    assert_eq!(std::fs::read(index).unwrap(), before);
    let status = out(bz(state.path()).args(["--profile", "audit", "status"]));
    assert!(status.contains("drive: "), "{status}");
}

/// A data directory holding the backups `names`, each with one scanned file.
fn with_backups(names: &[&str]) -> (tempfile::TempDir, tempfile::TempDir) {
    let state = tempdir().unwrap();
    let tree = tempdir().unwrap();
    std::fs::write(tree.path().join("a.txt"), b"alpha").unwrap();
    for n in names {
        out(bz(state.path())
            .args(["--profile", n, "scan"])
            .arg(tree.path()));
    }
    (state, tree)
}

#[test]
fn remove_needs_the_backup_typed_not_just_in_the_environment() {
    let (state, _tree) = with_backups(&["photos"]);
    let photos = state.path().join("profiles/photos");
    let s = out(bz(state.path())
        .arg("remove")
        .env("BZCLIENT_PROFILE", "photos"));
    assert!(s.contains("name the backup to remove"), "{s}");
    assert!(photos.exists());
    bz(state.path())
        .args(["remove", "--profile", "photos"])
        .assert()
        .success();
    assert!(!photos.exists());
}

#[test]
fn an_unnamed_command_uses_the_only_backup() {
    let (state, tree) = with_backups(&["photos"]);
    let s = out(bz(state.path()).arg("status"));
    assert!(s.contains("profile: photos"), "{s}");
    bz(state.path())
        .arg("scan")
        .arg(tree.path())
        .assert()
        .success();
    assert!(!state.path().join("profiles/default").exists());
}

#[test]
fn unnamed_status_covers_every_backup() {
    // None of them is called `default`.
    let (state, _tree) = with_backups(&["photos", "work"]);
    let s = out(bz(state.path()).arg("status"));
    assert!(s.contains("photos") && s.contains("work"), "{s}");
    let mut check = bz(state.path());
    check.args(["status", "--check"]);
    check.assert().code(1);
    let s = out(&mut check);
    assert!(s.contains("photos") && s.contains("work"), "{s}");
}

#[test]
fn unnamed_commands_name_the_choices_when_there_are_several() {
    let (state, tree) = with_backups(&["photos", "work"]);
    let path = tree.path().to_str().unwrap();
    for args in [
        vec!["scan", path],
        vec!["backup", "--dry-run"],
        vec!["watch"],
        vec!["push", path],
        vec!["verify"],
        vec!["takeover"],
        vec!["recovery", "setup"],
        vec!["sources", "set", path],
        vec!["ls"],
    ] {
        let s = out(bz(state.path()).args(&args));
        assert!(
            s.contains("several backups here (photos, work)"),
            "{args:?}: {s}"
        );
    }
    assert!(!state.path().join("profiles/default").exists());
}

#[test]
fn recover_waits_for_the_backups_lock() {
    let state = tempdir().unwrap();
    let store = bzengine::profile::Store::open(state.path()).unwrap();
    let held = store.profile("default").unwrap().lock().unwrap();
    // Refused before any network use once it gets the lock.
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_bzclient"))
        .arg("--data")
        .arg(state.path())
        .args([
            "recover",
            "--server",
            "production",
            "--email",
            "a@example.com",
        ])
        .env_remove("BZCLIENT_PROFILE")
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(700));
    assert!(child.try_wait().unwrap().is_none(), "it didn't wait");
    drop(held);
    assert!(!child.wait().unwrap().success());
}

#[test]
fn recover_keeps_its_remote_backup_argument() {
    let state = tempdir().unwrap();
    let help = out(bz(state.path()).args(["recover", "--help"]));
    assert!(
        help.contains("--profile") && help.contains("--backup"),
        "{help}"
    );
}

#[cfg(unix)]
#[test]
fn status_hook_fires_once_for_each_transition() {
    use std::os::unix::fs::PermissionsExt;

    let state = tempdir().unwrap();
    let tree = tempdir().unwrap();
    let source = tree.path().join("source");
    std::fs::create_dir(&source).unwrap();
    bz(state.path())
        .args(["backup", "--dry-run"])
        .arg(&source)
        .assert()
        .success();

    let hook = tree.path().join("record-alert");
    let log = tree.path().join("alerts");
    std::fs::write(
        &hook,
        "#!/bin/sh\nprintf '%s\\n' \"$1\" >> \"$GLAZE_TEST_ALERTS\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o700)).unwrap();
    let alert = || {
        bz(state.path())
            .args(["status", "--all", "--check", "--notify-cmd"])
            .arg(&hook)
            .env("GLAZE_TEST_ALERTS", &log)
            .assert()
            .code(1);
    };
    std::fs::remove_dir(&source).unwrap();
    // Gone for longer than the grace period (the daemon would have recorded when it vanished).
    let meta: serde_json::Value = serde_json::from_slice(
        &std::fs::read(state.path().join("profiles/default/profile.json")).unwrap(),
    )
    .unwrap();
    let recorded = meta["sources"][0].as_str().unwrap().to_string();
    bzengine::index::Index::open(&state.path().join("profiles/default/index.sqlite"))
        .unwrap()
        .note_absent_roots(
            &[recorded],
            &[],
            chrono::Utc::now().timestamp() - 8 * 86_400,
        )
        .unwrap();
    alert();
    alert();
    std::fs::create_dir(&source).unwrap();
    alert();
    alert();
    let log = std::fs::read_to_string(log).unwrap();
    assert_eq!(log.matches("default: DRIVES --").count(), 1, "{log}");
    assert_eq!(log.matches("default: RESOLVED: DRIVES").count(), 1, "{log}");
}

// ---------------------------------------------------------------------------
// daemon contract: status --all --json, pause/resume, service files
// ---------------------------------------------------------------------------

fn status_json(data: &std::path::Path) -> serde_json::Value {
    let o = bz(data)
        .args(["status", "--all", "--json"])
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "status --json must exit 0: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    serde_json::from_slice(&o.stdout).expect("stdout is exactly one JSON object")
}

#[test]
fn status_json_on_an_empty_data_dir() {
    let state = tempdir().unwrap();
    let j = status_json(state.path());
    assert_eq!(j["v"], 1);
    assert_eq!(j["backups"], serde_json::json!([]));
    assert_eq!(j["daemon"]["running"], false);
    assert_eq!(j["daemon"]["state"], "stopped");
    assert_eq!(j["daemon"]["paused"], false);
    assert!(j["daemon"]["pid"].is_null());
    assert!(j["daemon"]["last_error"].is_null());
}

#[test]
fn status_json_on_a_populated_data_dir() {
    let state = tempdir().unwrap();
    let tree = tempdir().unwrap();
    std::fs::write(tree.path().join("a.txt"), b"alpha").unwrap();
    std::fs::write(tree.path().join("b.txt"), b"beta").unwrap();
    out(bz(state.path())
        .args(["--profile", "photos", "backup", "--dry-run"])
        .arg(tree.path()));

    let j = status_json(state.path());
    let b = &j["backups"][0];
    assert_eq!(b["name"], "photos");
    assert_eq!(b["registered"], false);
    assert!(b["server"].is_null());
    assert_eq!(b["destination"], "glaze");
    assert_eq!(b["recovery"], "unregistered");
    assert_eq!(b["files"], 2);
    assert_eq!(b["uploaded"], 0);
    assert_eq!(b["pending"], 2);
    assert_eq!(b["rejected"], 0);
    assert!(b["last_backup_at"].is_null());
    assert_eq!(
        b["sources"][0].as_str().unwrap(),
        bzengine::profile::canonical_path(tree.path())
            .unwrap()
            .to_str()
            .unwrap()
    );
    let conditions: Vec<&str> = b["health"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| {
            assert!(h["detail"].is_string());
            h["condition"].as_str().unwrap()
        })
        .collect();
    assert!(
        conditions.contains(&"unregistered") && conditions.contains(&"pending"),
        "{conditions:?}"
    );

    // Exit 0 despite health problems; --check still exits 1.
    bz(state.path())
        .args(["status", "--all", "--check"])
        .assert()
        .code(1);
}

#[test]
fn pause_and_resume_toggle_the_file_and_show_in_json() {
    let state = tempdir().unwrap();
    let flag = state.path().join("paused");

    let s = out(bz(state.path()).arg("pause"));
    assert!(s.contains("paused"), "{s}");
    assert!(flag.exists());
    assert_eq!(status_json(state.path())["daemon"]["paused"], true);

    out(bz(state.path()).arg("pause")); // idempotent
    assert!(flag.exists());

    let s = out(bz(state.path()).arg("resume"));
    assert!(s.contains("resumed"), "{s}");
    assert!(!flag.exists());
    assert_eq!(status_json(state.path())["daemon"]["paused"], false);
    bz(state.path()).arg("resume").assert().success(); // idempotent
}

#[test]
fn daemon_json_with_a_dead_pid_is_not_running() {
    let state = tempdir().unwrap();
    std::fs::write(
        state.path().join("daemon.json"),
        r#"{"pid":4000000000,"state":"idle","paused":false,"started_at":1,"last_error":null,"updated_at":1,"backups":[]}"#,
    )
    .unwrap();
    let j = status_json(state.path());
    assert_eq!(j["daemon"]["running"], false);
    assert_eq!(j["daemon"]["state"], "stopped");
}

#[test]
fn second_daemon_on_the_same_data_dir_is_refused() {
    use std::io::{BufRead, BufReader};
    let state = tempdir().unwrap();
    let mut first = std::process::Command::new(assert_cmd::cargo::cargo_bin("bzclient"))
        .arg("--data")
        .arg(state.path())
        .arg("daemon")
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // Wait for it to log that it started: the lock is held by then.
    let mut line = String::new();
    BufReader::new(first.stderr.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.contains("daemon: started"), "{line}");
    assert_eq!(status_json(state.path())["daemon"]["running"], true);

    let s = out(bz(state.path()).arg("daemon"));
    assert!(s.contains("already running"), "{s}");

    first.kill().unwrap();
    first.wait().unwrap();
}

#[test]
fn daemon_log_in_data_logs_under_the_data_dir() {
    let state = tempdir().unwrap();
    let mut d = std::process::Command::new(assert_cmd::cargo::cargo_bin("bzclient"))
        .arg("--data")
        .arg(state.path())
        .args(["daemon", "--log-in-data"])
        .spawn()
        .unwrap();
    let log = state.path().join("logs/daemon.log");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let text = loop {
        let t = std::fs::read_to_string(&log).unwrap_or_default();
        if t.contains("daemon: started") || std::time::Instant::now() > end {
            break t;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    d.kill().unwrap();
    d.wait().unwrap();
    assert!(text.contains("daemon: started"), "{text:?}");

    // One place for the log: the two flags exclude each other.
    let s = out(bz(state.path()).args(["daemon", "--log-in-data", "--log-file", "x.log"]));
    assert!(s.contains("cannot be used with"), "{s}");
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn service_install_writes_the_service_file_and_uninstall_removes_it() {
    let home = tempdir().unwrap();
    let state = tempdir().unwrap();
    let svc = |args: &[&str]| {
        let mut c = bz(state.path());
        c.env("HOME", home.path()).arg("service").args(args);
        c
    };

    // On macOS this also asks launchd, which may hold a real job of the same label on a
    // developer's Mac ("registered by the Glaze app"): only a file means "installed".
    let s = out(&mut svc(&["status"]));
    assert!(!s.contains("service: installed"), "{s}");

    let s = out(&mut svc(&["install", "--no-load"]));
    assert!(s.contains("installed"), "{s}");

    #[cfg(target_os = "macos")]
    {
        let data = std::path::absolute(state.path()).unwrap();
        let exe = std::fs::canonicalize(assert_cmd::cargo::cargo_bin("bzclient")).unwrap();
        let plist = home
            .path()
            .join("Library/LaunchAgents/net.glaze.bzclient.plist");
        let text = std::fs::read_to_string(&plist).unwrap();
        for needle in [
            "<string>--data</string>",
            "<string>daemon</string>",
            "<key>RunAtLoad</key>",
            "<key>KeepAlive</key>",
            "<key>LowPriorityIO</key>",
            "<integer>10</integer>",
            "<key>ExitTimeOut</key>",
            "<integer>90</integer>",
            "<key>AssociatedBundleIdentifiers</key>",
            "<string>net.glaze.app</string>",
            "net.glaze.bzclient",
        ] {
            assert!(text.contains(needle), "{needle}:\n{text}");
        }
        assert!(
            text.contains(&format!("<string>{}</string>", data.display())),
            "{text}"
        );
        assert!(text.contains(&format!("{}/logs/daemon.log", data.display())));
        assert!(
            text.contains(exe.file_name().unwrap().to_str().unwrap()),
            "{text}"
        );
        let lint = std::process::Command::new("plutil")
            .arg("-lint")
            .arg(&plist)
            .output()
            .unwrap();
        assert!(lint.status.success(), "{lint:?}");
        let s = out(&mut svc(&["status"]));
        assert!(s.contains("service: installed"), "{s}");
        assert!(svc(&["uninstall", "--no-load"])
            .output()
            .unwrap()
            .status
            .success());
        assert!(!plist.exists());
    }
    #[cfg(target_os = "linux")]
    {
        let unit = home
            .path()
            .join(".config/systemd/user/glaze-bzclient.service");
        let text = std::fs::read_to_string(&unit).unwrap();
        assert!(text.contains("daemon") && text.contains("--data"), "{text}");
        assert!(svc(&["uninstall", "--no-load"])
            .output()
            .unwrap()
            .status
            .success());
        assert!(!unit.exists());
    }
    let s = out(&mut svc(&["uninstall", "--no-load"]));
    assert!(s.contains("not installed"), "{s}");
}

// ---- signin --json -------------------------------------------------------------------------

use serde_json::{json, Value};
use wiremock::matchers::{body_string_contains, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Not the system temp directory: on macOS and Windows that is a folder backups always skip.
fn tempdir() -> std::io::Result<tempfile::TempDir> {
    tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR"))
}

/// A server that wants password `right`, then TOTP `123456`, and registers the host. Wrong
/// answers get a `credentialProblem`. Recovery isn't mocked, so it reports `failed`.
async fn signin_server() -> MockServer {
    let server = MockServer::start().await;
    let uri = server.uri();
    let present = |body: &'static str, resp: Value| {
        Mock::given(method("POST"))
            .and(path("/b2api/v1/b2_present_credentials"))
            .and(body_string_contains(body))
            .respond_with(ResponseTemplate::new(200).set_body_json(resp))
    };
    Mock::given(method("POST"))
        .and(path("/b2api/v1/b2_create_session"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "authToken": "tok", "apiUrl": uri, "challenge": {"challengeType": "password"},
            "isAuthenticated": false
        })))
        .mount(&server)
        .await;
    present(
        "\"password\":\"right\"",
        json!({"authToken": "tok", "challenge": {"challengeType": "totp"}, "isAuthenticated": false}),
    )
    .mount(&server)
    .await;
    present(
        "\"code\":\"123456\"",
        json!({"authToken": "tok", "isAuthenticated": true, "clientToken": "ct_1_x",
               "info": {"accountProfile": {"accountId": "acct9", "clusterNum": "000"}}}),
    )
    .mount(&server)
    .await;
    // Anything else presented is a wrong answer (mounted last, so the specific mocks win).
    Mock::given(method("POST"))
        .and(path("/b2api/v1/b2_present_credentials"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"credentialProblem": {"type": "bad_password"}})),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api2/at_install_time_add_host"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"accountId": "acct9", "license": {"license": "lic", "error": null}}),
        ))
        .mount(&server)
        .await;
    server
}

/// Run `signin --json` with `stdin` piped in; return (events, exit success).
fn signin_json(data: &std::path::Path, uri: &str, stdin: &str) -> (Vec<Value>, bool) {
    let o = bz(data)
        .args(["--profile", "app", "signin", "--json", "--server", uri])
        .args(["--email", "a@example.test", "--host", "box"])
        .write_stdin(stdin.to_string())
        .output()
        .unwrap();
    let events = String::from_utf8(o.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("not JSON ({e}): {l}")))
        .collect();
    (events, o.status.success())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn signin_json_retries_a_wrong_password_then_registers() {
    let server = signin_server().await;
    let state = tempdir().unwrap();
    let uri = server.uri();
    let dir = state.path().to_path_buf();
    let (events, ok) =
        tokio::task::spawn_blocking(move || signin_json(&dir, &uri, "wrong\nright\n123456\n"))
            .await
            .unwrap();
    assert!(ok, "{events:?}");
    assert!(
        events.iter().all(|e| e["v"] == 1),
        "every line carries the contract version: {events:?}"
    );
    assert_eq!(
        events[0],
        json!({"v": 1, "event": "challenge", "type": "password"})
    );
    assert_eq!(events[1]["event"], "error");
    assert_eq!(events[1]["retryable"], true);
    assert!(events[1]["message"]
        .as_str()
        .unwrap()
        .contains("credential problem"));
    assert_eq!(
        events[2],
        json!({"v": 1, "event": "challenge", "type": "password"})
    );
    assert_eq!(
        events[3],
        json!({"v": 1, "event": "challenge", "type": "totp"})
    );
    let reg = &events[4];
    assert_eq!(events.len(), 5, "{events:?}");
    assert_eq!(reg["event"], "registered");
    assert_eq!(reg["backup"], "app");
    assert_eq!(reg["server"], server.uri());
    assert_eq!(reg["account_id"], "acct9");
    assert_eq!(reg["destination"], "glaze");
    assert_eq!(reg["hguid"].as_str().unwrap().len(), 24);
    // The mock has no recovery endpoints: the event says so and carries no key.
    assert_eq!(reg["recovery"], "failed");
    assert!(reg["recovery_error"].is_string());
    assert!(reg.get("recovery_key").is_none());

    let s = out(bz(state.path()).args(["--profile", "app", "status"]));
    assert!(s.contains("acct9"), "{s}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn signin_json_gives_up_after_three_wrong_passwords() {
    let server = signin_server().await;
    let state = tempdir().unwrap();
    let uri = server.uri();
    let dir = state.path().to_path_buf();
    let (events, ok) =
        tokio::task::spawn_blocking(move || signin_json(&dir, &uri, "a\nb\nc\nright\n"))
            .await
            .unwrap();
    assert!(!ok, "{events:?}");
    let kinds: Vec<(&str, Option<bool>)> = events
        .iter()
        .map(|e| (e["event"].as_str().unwrap(), e["retryable"].as_bool()))
        .collect();
    assert_eq!(
        kinds,
        vec![
            ("challenge", None),
            ("error", Some(true)),
            ("challenge", None),
            ("error", Some(true)),
            ("challenge", None),
            ("error", Some(false)),
        ],
        "{events:?}"
    );
    assert!(!state
        .path()
        .join("profiles/app/live-identity.json")
        .exists());
}

#[test]
fn signin_json_without_a_destination_is_a_fatal_event() {
    let state = tempdir().unwrap();
    let mut c = bz(state.path());
    c.env_remove("BZCLIENT_SERVER")
        .args(["signin", "--json", "--email", "x@example.test"]);
    let o = c.output().unwrap();
    assert!(!o.status.success());
    let line = String::from_utf8(o.stdout).unwrap();
    let e: Value = serde_json::from_str(line.trim()).unwrap();
    assert_eq!(e["event"], "error");
    assert_eq!(e["retryable"], false);
    assert!(e["message"].as_str().unwrap().contains("no destination"));
}

#[test]
fn signin_json_stdin_closed_is_fatal() {
    let state = tempdir().unwrap();
    // The destination is unreachable, so this fails before any challenge: still one fatal event.
    let (events, ok) = signin_json(state.path(), "http://127.0.0.1:1", "");
    assert!(!ok);
    assert_eq!(events.last().unwrap()["event"], "error");
    assert_eq!(events.last().unwrap()["retryable"], false);
}

// ---- canonical paths -----------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn sources_given_through_a_symlink_are_recorded_and_indexed_canonically() {
    let state = tempdir().unwrap();
    let real = tempdir().unwrap();
    let real_dir = std::fs::canonicalize(real.path()).unwrap();
    std::fs::write(real_dir.join("a.txt"), b"alpha").unwrap();
    let links = tempdir().unwrap();
    let link = links.path().join("link");
    std::os::unix::fs::symlink(&real_dir, &link).unwrap();

    let s = out(bz(state.path()).args(["backup", "--dry-run"]).arg(&link));
    assert!(s.contains("scan: 1 files"), "{s}");
    let meta: Value = serde_json::from_slice(
        &std::fs::read(state.path().join("profiles/default/profile.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        meta["sources"],
        json!([real_dir.display().to_string()]),
        "source must be the resolved path, not the symlink"
    );
    // The index holds the canonical path, so a scan of the real dir finds nothing new.
    let s = out(bz(state.path()).arg("scan").arg(&real_dir));
    assert!(s.contains("0 new/changed, 1 awaiting upload"), "{s}");
}

fn files_under(dir: &std::path::Path) -> Vec<String> {
    let mut v = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                // `/`-separated on every OS, so assertions can name nested paths.
                let rel = p.strip_prefix(dir).unwrap().display().to_string();
                v.push(rel.replace('\\', "/"));
            }
        }
    }
    v.sort();
    v
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn signin_over_a_registered_profile_is_refused_unless_forced() {
    let server = signin_server().await;
    let state = tempdir().unwrap();
    let (uri, dir) = (server.uri(), state.path().to_path_buf());
    let d2 = dir.clone();
    let u2 = uri.clone();
    let (events, ok) =
        tokio::task::spawn_blocking(move || signin_json(&d2, &u2, "right\n123456\n"))
            .await
            .unwrap();
    assert!(ok, "{events:?}");
    let before = files_under(&dir);

    // Plain re-signin: refused with a clear JSON error, nothing touched.
    let d2 = dir.clone();
    let u2 = uri.clone();
    let (events, ok) =
        tokio::task::spawn_blocking(move || signin_json(&d2, &u2, "right\n123456\n"))
            .await
            .unwrap();
    assert!(!ok, "{events:?}");
    assert!(events.iter().all(|e| e["v"] == 1), "{events:?}");
    let last = events.last().unwrap();
    assert_eq!(last["event"], "error");
    assert_eq!(last["retryable"], false);
    assert!(
        last["message"].as_str().unwrap().contains("--force"),
        "{last}"
    );
    assert_eq!(
        files_under(&dir),
        before,
        "a refused signin changes nothing"
    );

    // The plain-text path says the same.
    let d2 = dir.clone();
    let u2 = uri.clone();
    let text = tokio::task::spawn_blocking(move || {
        let mut c = bz(&d2);
        c.args(["--profile", "app", "signin", "--server", &u2])
            .args(["--email", "a@example.test", "--host", "box"])
            .write_stdin("right\n123456\n");
        let s = out(&mut c);
        (s, c.assert().failure().get_output().status.code())
    })
    .await
    .unwrap();
    assert!(text.0.contains("--force"), "{}", text.0);

    // Forced: registers again and keeps the old keys.
    let d2 = dir.clone();
    let u2 = uri.clone();
    let o = tokio::task::spawn_blocking(move || {
        bz(&d2)
            .args([
                "--profile",
                "app",
                "signin",
                "--json",
                "--force",
                "--server",
                &u2,
            ])
            .args(["--email", "a@example.test", "--host", "box"])
            .write_stdin("right\n123456\n")
            .output()
            .unwrap()
    })
    .await
    .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let after = files_under(&dir);
    assert!(
        after.iter().any(|f| f.contains("keys/old/")),
        "old keys kept: {after:?}"
    );
}

#[test]
fn read_only_commands_on_a_missing_backup_name_it_and_create_nothing() {
    let state = tempdir().unwrap();
    for args in [
        vec!["--profile", "nope", "ls", "--json"],
        vec![
            "--profile",
            "nope",
            "restore",
            "/x/y",
            "--to",
            "/tmp/never-here-xyz",
        ],
        vec!["--profile", "nope", "status"],
    ] {
        let mut c = bz(state.path());
        c.args(&args);
        let s = out(&mut c);
        assert!(
            s.contains("no such backup") || args.contains(&"status"),
            "{args:?}: {s}"
        );
    }
    assert!(
        !state.path().join("profiles").join("nope").exists(),
        "{:?}",
        files_under(state.path())
    );
    assert!(!state.path().join("profiles").join("default").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn another_machine_is_flagged_moved_refuses_uploads_and_takeover_clears_it() {
    let server = signin_server().await;
    let state = tempdir().unwrap();
    let (uri, dir) = (server.uri(), state.path().to_path_buf());
    let d2 = dir.clone();
    let o = tokio::task::spawn_blocking(move || {
        bz(&d2)
            .env("BZCLIENT_MACHINE_ID", "machine-A")
            .args(["--profile", "app", "signin", "--json", "--server", &uri])
            .args(["--email", "a@example.test", "--host", "box"])
            .write_stdin("right\n123456\n")
            .output()
            .unwrap()
    })
    .await
    .unwrap();
    assert!(o.status.success());
    let src = dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("a.txt"), b"hello").unwrap();

    let status = |id: &str| -> Value {
        let o = bz(&dir)
            .env("BZCLIENT_MACHINE_ID", id)
            .args(["status", "--all", "--json"])
            .output()
            .unwrap();
        serde_json::from_slice(&o.stdout).unwrap()
    };
    let conds = |j: &Value| -> Vec<String> {
        j["backups"][0]["health"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|c| c["condition"].as_str().unwrap().to_string())
                    .collect()
            })
            .unwrap_or_default()
    };
    assert!(!conds(&status("machine-A")).contains(&"moved".to_string()));
    let j = status("machine-B");
    let c = conds(&j);
    assert!(c.contains(&"moved".to_string()), "{j}");

    let mut c = bz(&dir);
    c.env("BZCLIENT_MACHINE_ID", "machine-B")
        .args(["--profile", "app", "push"])
        .arg(src.join("a.txt"));
    let s = out(&mut c);
    assert!(s.contains("another Mac"), "{s}");

    let mut c = bz(&dir);
    c.env("BZCLIENT_MACHINE_ID", "machine-B")
        .args(["--profile", "app", "takeover"]);
    let s = out(&mut c);
    c.assert().success();
    assert!(s.contains("took over"), "{s}");
    assert!(!conds(&status("machine-B")).contains(&"moved".to_string()));
    // And machine A is now the stranger.
    assert!(conds(&status("machine-A")).contains(&"moved".to_string()));
}

#[test]
fn the_daemon_rotates_its_log_and_persists_its_limits() {
    let state = tempdir().unwrap();
    let logs = state.path().join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    let log = logs.join("daemon.log");
    std::fs::write(&log, vec![b'x'; 4096]).unwrap();
    let o = bz(state.path())
        .env("BZCLIENT_LOG_MAX_BYTES", "1024")
        .env("BZCLIENT_MAX_AGE_HOURS", "77")
        .args(["daemon", "--log-file"])
        .arg(&log)
        .timeout(std::time::Duration::from_secs(3))
        .output();
    let _ = o; // the daemon runs until killed; the timeout ends it
    let old = logs.join("daemon.log.1");
    assert!(old.exists(), "{:?}", files_under(state.path()));
    assert_eq!(std::fs::metadata(&old).unwrap().len(), 4096);
    assert!(std::fs::metadata(&log).map(|m| m.len()).unwrap_or(0) < 1024);
    let d: Value =
        serde_json::from_slice(&std::fs::read(state.path().join("daemon.json")).unwrap()).unwrap();
    assert_eq!(d["limits"]["max_age_hours"], 77, "{d}");
}

fn recorded(state: &std::path::Path) -> Value {
    let p = state.join("profiles").join("default").join("profile.json");
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}

#[cfg(target_os = "macos")]
#[test]
fn sources_check_names_folders_the_scan_skips_whole() {
    let state = tempdir().unwrap();
    // The test's own folders are under /private/var/folders; /private/tmp is always skipped.
    let kept = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    out(bz(state.path()).args(["backup", "--dry-run"]).arg(kept.path()));
    let s = out(bz(state.path())
        .args(["sources", "check", "--json", "/private/tmp", "/tmp"])
        .arg(kept.path()));
    let v: serde_json::Value = serde_json::from_str(s.lines().last().unwrap()).unwrap();
    assert_eq!(v["skipped"], json!(["/private/tmp", "/tmp"]), "{s}");
}

#[test]
fn sources_set_replaces_sources_and_keeps_excludes_and_dry_run_keeps_them_too() {
    let state = tempdir().unwrap();
    let (a, b) = (state.path().join("a"), state.path().join("b"));
    for d in [&a, &b] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("f.txt"), b"x").unwrap();
    }
    let gone = state.path().join("unplugged");
    out(bz(state.path())
        .args(["backup", "--dry-run", "--exclude", "**/*.iso"])
        .arg(&a));
    assert_eq!(recorded(state.path())["excludes"], json!(["**/*.iso"]));

    // A dry run that names no excludes keeps the recorded ones.
    out(bz(state.path()).args(["backup", "--dry-run"]).arg(&b));
    let r = recorded(state.path());
    assert_eq!(r["excludes"], json!(["**/*.iso"]), "{r}");

    let s = out(bz(state.path()).args(["sources", "set"]).arg(&a).arg(&gone));
    let r = recorded(state.path());
    assert_eq!(r["excludes"], json!(["**/*.iso"]), "{s}");
    let srcs: Vec<String> = r["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(srcs.len(), 2, "{r}");
    assert!(
        srcs.iter().any(|p| std::path::Path::new(p).ends_with("a"))
            && srcs
                .iter()
                .any(|p| std::path::Path::new(p).ends_with("unplugged"))
    );
    assert!(
        !state.path().join("profiles/default/index.sqlite").exists()
            || status_json(state.path())["backups"][0]["uploaded"] == 0,
        "sources set uploads nothing"
    );
}

// ---------------------------------------------------------------------------------------------
// inherit --dry-run (stage 1: read the official client's state, change nothing)
// ---------------------------------------------------------------------------------------------

/// A `bzdata` folder in the documented layout with a few lines. Flags `---` and thread `u--` are
/// ASSUMED fixture values (docs/protocol/spec.md §4).
fn official_bzdata(tree: &std::path::Path) -> tempfile::TempDir {
    let d = tempdir().unwrap();
    let dc = d.path().join("bzbackup").join("bzdatacenter");
    std::fs::create_dir_all(&dc).unwrap();
    std::fs::write(d.path().join("bzbackup").join("bzfileids.dat"), b"opaque").unwrap();
    let hguid = "a".repeat(24);
    let line = |action: &str, id: u64, chunk: &str, sha: &str, path: &str| {
        let fguid = format!("4_h{hguid}_f{id:016x}_d20260101_m000000_c001_v0001234_t0021");
        [
            "5",
            action,
            "---",
            "20260101000000",
            &fguid,
            "u--",
            &format!("{id:016x}"),
            chunk,
            sha,
            "0000000000000001",
            "0000000000000002",
            "-",
            "5",
            path,
        ]
        .join("\t")
    };
    let sha = "ab".repeat(20);
    let present = tree.join("present.txt");
    // Never written. Built from `tree` so it is a native absolute path on every OS: Windows
    // would count `/like/this` as another system's path rather than a missing file.
    let missing = tree.join("not-here.txt");
    let body = [
        line("+", 1, "k0_n00000", &sha, present.to_str().unwrap()),
        line("+", 2, "k0_n00000", &sha, missing.to_str().unwrap()),
        "4\told version four line".to_string(),
        "garbage".to_string(),
    ]
    .join("\n")
        + "\n";
    std::fs::write(dc.join("bz_done_20260101_0.dat"), body).unwrap();
    d
}

#[test]
fn inherit_refuses_with_exit_2_listing_every_reason_and_writes_nothing() {
    let state = tempdir().unwrap();
    let tree = tempdir().unwrap();
    let official = official_bzdata(tree.path());
    // The fixture has no identity files and no host public key, whatever else is wrong.
    let o = bz(state.path())
        .arg("inherit")
        .arg("--skip-running-check")
        .arg("--from")
        .arg(official.path())
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    let e = String::from_utf8_lossy(&o.stderr);
    assert!(e.contains("inherit refused"), "{e}");
    assert!(e.contains("userPub.pem"), "{e}");
    assert!(e.contains("Nothing was written."), "{e}");
    assert!(o.stdout.is_empty());
    assert_eq!(std::fs::read_dir(state.path()).unwrap().count(), 0);
}

#[test]
fn inherit_dry_run_json_has_the_documented_shape_and_exits_0_with_unparsed_lines() {
    let state = tempdir().unwrap();
    let tree = tempdir().unwrap();
    std::fs::write(tree.path().join("present.txt"), b"hello").unwrap();
    let official = official_bzdata(tree.path());
    let o = bz(state.path())
        .args(["inherit", "--dry-run", "--json", "--samples", "1"])
        .arg("--from")
        .arg(official.path())
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["v"], 2);
    assert_eq!(v["kind"], "inherit-dry-run");
    assert_eq!(v["read_only"], true);
    assert_eq!(v["lines"]["total"], 4);
    assert_eq!(v["lines"]["parsed"], 2);
    assert_eq!(v["lines"]["by_version"]["4"], 1);
    assert_eq!(v["unparsed"]["count"], 2);
    assert_eq!(v["unparsed"]["samples"].as_array().unwrap().len(), 1);
    assert_eq!(v["paths"]["live"], 2);
    assert_eq!(v["bzfileids"]["state"], "present");
    assert_eq!(v["bzfileids"]["opened"], false);
    assert_eq!(v["max_file_id"], "0000000000000002");
    assert_eq!(v["disk"]["missing"]["count"], 1);
    // Size matches (5 bytes) but the logged mtime (2 ms) does not: it would be uploaded.
    assert_eq!(v["disk"]["differing"]["count"], 1);
    assert_eq!(v["glaze"]["state"], "no_profile");
    assert!(v.get("census").is_none());
    // Nothing was created under the Glaze state directory.
    assert_eq!(std::fs::read_dir(state.path()).unwrap().count(), 0);
}

#[test]
fn inherit_dry_run_prints_a_summary_that_says_nothing_changed() {
    let state = tempdir().unwrap();
    let tree = tempdir().unwrap();
    let official = official_bzdata(tree.path());
    let s = out(bz(state.path())
        .args(["inherit", "--dry-run"])
        .arg("--from")
        .arg(official.path()));
    assert!(s.contains("nothing was changed"), "{s}");
    assert!(s.contains("Lines: 4 (2 parsed, 2 not parsed"), "{s}");
}

#[test]
fn inherit_dry_run_fails_only_when_the_folder_cannot_be_read() {
    let state = tempdir().unwrap();
    let nothing = tempdir().unwrap();
    for from in [nothing.path().join("missing"), nothing.path().to_path_buf()] {
        let o = bz(state.path())
            .args(["inherit", "--dry-run", "--from"])
            .arg(&from)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(1), "{}", from.display());
        assert!(!String::from_utf8_lossy(&o.stderr).is_empty());
    }
}

#[test]
fn a_failed_signin_leaves_no_phantom_backup() {
    let (state, _tree) = with_backups(&["photos"]);
    bz(state.path())
        .args(["--profile", "offsite", "signin", "--label", "Offsite"])
        .args(["--server", "http://127.0.0.1:1", "--email", "a@example.com"])
        .args(["--password", "x"])
        .assert()
        .failure();
    // `photos` is still the only backup: no name needed, and nothing else is reported.
    let s = out(bz(state.path()).arg("status"));
    assert!(s.contains("profile: photos"), "{s}");
    let all = out(bz(state.path()).args(["status", "--all"]));
    assert!(!all.contains("offsite"), "{all}");
}

#[test]
fn a_refused_signin_does_not_rename_the_backup() {
    let (state, _tree) = with_backups(&["photos"]);
    bz(state.path())
        .args(["--profile", "photos", "signin", "--label", "Wrong"])
        .args(["--server", "http://127.0.0.1:1", "--email", "a@example.com"])
        .args(["--password", "x"])
        .assert()
        .failure();
    let meta = std::fs::read_to_string(state.path().join("profiles/photos/profile.json")).unwrap();
    assert!(!meta.contains("Wrong"), "{meta}");
}

const MARKER: &str = "SYNTH-SECRET-MARKER";

#[test]
fn a_secret_given_as_a_flag_is_warned_about_and_never_echoed() {
    let state = tempdir().unwrap();
    for (flag, name) in [("--password", "--password"), ("--code", "--code")] {
        let mut c = bz(state.path());
        c.args(["--profile", "w", "signin", "--server", "http://127.0.0.1:1"])
            .args(["--email", "a@example.com", flag, MARKER]);
        let o = c.output().unwrap();
        let text =
            String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
        assert!(!o.status.success());
        assert!(
            text.contains(&format!("warning: {name} on the command line")),
            "{text}"
        );
        assert!(!text.contains(MARKER), "the value was echoed: {text}");
    }
    // `--recovery-key` is the strongest secret of the three
    let o = bz(state.path())
        .args([
            "recover",
            "--server",
            "http://127.0.0.1:1",
            "--email",
            "a@example.com",
        ])
        .args(["--recovery-key", MARKER, "--password", MARKER])
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    assert!(text.contains("--password, --recovery-key"), "{text}");
    assert!(!text.contains(MARKER), "{text}");
}

#[test]
fn the_environment_and_stdin_carry_a_secret_without_a_warning() {
    let state = tempdir().unwrap();
    let o = bz(state.path())
        .args(["--profile", "e", "signin", "--server", "http://127.0.0.1:1"])
        .args(["--email", "a@example.com"])
        .env("BZ_PASSWORD", MARKER)
        .env("BZ_CODE", MARKER)
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success());
    assert!(
        !text.contains("on the command line") && !text.contains(MARKER),
        "{text}"
    );

    let o = bz(state.path())
        .args(["--profile", "s", "signin", "--server", "http://127.0.0.1:1"])
        .args(["--email", "a@example.com", "--password-stdin"])
        .write_stdin(format!("{MARKER}\n"))
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success());
    assert!(
        !text.contains("on the command line") && !text.contains(MARKER),
        "{text}"
    );
    // the flags are marked as discouraged in the help
    let h = out(Command::cargo_bin("bzclient")
        .unwrap()
        .args(["signin", "--help"]));
    assert!(
        h.contains("DISCOURAGED") && h.contains("--password-stdin"),
        "{h}"
    );
}

#[cfg(unix)]
#[test]
fn the_profile_is_owner_only_and_a_looser_one_is_fixed_with_a_warning() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o7777;
    let (state, tree) = with_backups(&["photos"]);
    let _ = tree;
    let profile = state.path().join("profiles/photos");
    let walk = |root: &std::path::Path| {
        let mut loose = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(p) = stack.pop() {
            let m = std::fs::symlink_metadata(&p).unwrap();
            if m.is_symlink() {
                continue;
            }
            if m.permissions().mode() & 0o077 != 0 {
                loose.push(p.clone());
            }
            if m.is_dir() {
                stack.extend(std::fs::read_dir(&p).unwrap().map(|e| e.unwrap().path()));
            }
        }
        loose
    };
    let profiles = state.path().join("profiles");
    assert!(walk(&profiles).is_empty(), "{:?}", walk(&profiles));
    // Looser state, as an earlier version or a copy would leave it.
    std::fs::set_permissions(&profile, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(profile.join("keys"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(
        profile.join("profile.json"),
        std::fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    let s = out(bz(state.path()).arg("status"));
    assert!(s.contains("owner-only"), "the fix is reported: {s}");
    assert_eq!(mode(&profile), 0o700);
    assert_eq!(mode(&profile.join("profile.json")), 0o600);
    assert!(walk(&profiles).is_empty());
    let again = out(bz(state.path()).arg("status"));
    assert!(
        !again.contains("owner-only"),
        "nothing left to fix: {again}"
    );
}

#[test]
fn takeover_warns_against_two_writers_on_one_computer() {
    let (state, _tree) = with_backups(&["photos"]);
    let s = out(bz(state.path()).args(["--profile", "photos", "takeover"]));
    assert!(
        s.contains("Run only one backup client on this computer")
            && s.contains("official Backblaze client and Glaze must not both be active"),
        "{s}"
    );
}
