//! Runs the real bzclient binary. Nothing here touches the network.

use assert_cmd::Command;

fn bz(data: &std::path::Path) -> Command {
    let mut c = Command::cargo_bin("bzclient").unwrap();
    c.arg("--data")
        .arg(data)
        .env_remove("BZ_PASSWORD")
        .env_remove("BZ_CODE");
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
    let state = tempfile::tempdir().unwrap();
    let tree = tempfile::tempdir().unwrap();
    std::fs::write(tree.path().join("a.txt"), b"alpha").unwrap();
    std::fs::write(tree.path().join("b.bin"), vec![0u8; 200_000]).unwrap(); // 4 chunks
    std::fs::create_dir(tree.path().join("node_modules")).unwrap();
    std::fs::write(tree.path().join("node_modules/x.js"), b"x").unwrap();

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
        s.contains("would upload 2 file(s), 200005 bytes → 5 chunk(s) in 1 batch(es)"),
        "{s}"
    );

    let s = out(bz(state.path()).arg("status"));
    assert!(s.contains("not registered"), "{s}");
    assert!(s.contains("2 files — 0 uploaded, 2 pending"), "{s}");
}

#[test]
fn upload_requires_registration() {
    let state = tempfile::tempdir().unwrap();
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
    let state = tempfile::tempdir().unwrap();
    let s = out(bz(state.path()).arg("scan").arg(state.path().join("nope")));
    assert!(s.contains("no such file or directory"), "{s}");
}

#[test]
fn prefix_add_list_show_remove() {
    let state = tempfile::tempdir().unwrap();
    let s = out(bz(state.path()).args(["prefix", "add", "photos"]));
    assert!(s.contains("created prefix \"photos\""), "{s}");
    assert!(
        state.path().join("prefixes/photos/keys").is_dir(),
        "prefix dir + keys created"
    );

    // Adding the same name again fails.
    bz(state.path())
        .args(["prefix", "add", "photos"])
        .assert()
        .failure();

    let s = out(bz(state.path()).args(["prefix", "list"]));
    assert!(s.contains("photos") && s.contains("not registered"), "{s}");

    let s = out(bz(state.path()).args(["prefix", "show", "photos"]));
    assert!(
        s.contains("prefix: photos") && s.contains("identity: not registered"),
        "{s}"
    );

    let s = out(bz(state.path()).args(["prefix", "remove", "photos"]));
    assert!(s.contains("removed prefix \"photos\""), "{s}");
    assert!(!state.path().join("prefixes/photos").exists(), "dir gone");

    // Removing a prefix that doesn't exist fails.
    bz(state.path())
        .args(["prefix", "remove", "photos"])
        .assert()
        .failure();
}

#[test]
fn unknown_named_prefix_errors_default_autocreates() {
    let state = tempfile::tempdir().unwrap();
    let tree = tempfile::tempdir().unwrap();
    std::fs::write(tree.path().join("a.txt"), b"alpha").unwrap();

    // A named prefix that was never created must error (guards against typos).
    let s = out(bz(state.path())
        .args(["--prefix", "nope", "scan"])
        .arg(tree.path()));
    assert!(s.contains("unknown prefix \"nope\""), "{s}");

    // The default prefix auto-creates.
    let s = out(bz(state.path()).arg("scan").arg(tree.path()));
    assert!(s.contains("scan: 1 files"), "{s}");
    assert!(state.path().join("prefixes/default/index.sqlite").exists());
}

#[test]
fn prefixes_are_isolated() {
    let state = tempfile::tempdir().unwrap();
    let tree_a = tempfile::tempdir().unwrap();
    let tree_b = tempfile::tempdir().unwrap();
    std::fs::write(tree_a.path().join("a.txt"), b"alpha").unwrap();
    for n in ["b1.txt", "b2.txt", "b3.txt"] {
        std::fs::write(tree_b.path().join(n), b"beta").unwrap();
    }

    bz(state.path())
        .args(["prefix", "add", "alpha"])
        .assert()
        .success();
    bz(state.path())
        .args(["prefix", "add", "beta"])
        .assert()
        .success();

    out(bz(state.path())
        .args(["--prefix", "alpha", "scan"])
        .arg(tree_a.path()));
    out(bz(state.path())
        .args(["--prefix", "beta", "scan"])
        .arg(tree_b.path()));

    // Each prefix has its own index with its own counts.
    let a = out(bz(state.path()).args(["--prefix", "alpha", "status"]));
    assert!(a.contains("1 files — 0 uploaded, 1 pending"), "alpha:\n{a}");
    let b = out(bz(state.path()).args(["--prefix", "beta", "status"]));
    assert!(b.contains("3 files — 0 uploaded, 3 pending"), "beta:\n{b}");

    assert!(state.path().join("prefixes/alpha/index.sqlite").exists());
    assert!(state.path().join("prefixes/beta/index.sqlite").exists());
}

#[test]
fn migrates_flat_layout_into_default() {
    let state = tempfile::tempdir().unwrap();
    // Simulate a pre-prefix install: flat identity, keys and index directly under --data.
    std::fs::write(state.path().join("live-identity.json"), b"{}").unwrap();
    std::fs::write(state.path().join("index.sqlite"), b"not-a-real-db").unwrap();
    std::fs::create_dir(state.path().join("keys")).unwrap();
    std::fs::write(state.path().join("keys/pek_private.der"), b"key").unwrap();

    // Any command triggers the one-time migration; `prefix list` doesn't open the index.
    let s = out(bz(state.path()).args(["prefix", "list"]));
    assert!(s.contains("migrated existing backup state"), "{s}");
    assert!(s.contains("default") && s.contains("registered"), "{s}");

    assert!(
        !state.path().join("live-identity.json").exists(),
        "flat file moved"
    );
    assert!(
        !state.path().join("index.sqlite").exists(),
        "flat index moved"
    );
    assert!(state
        .path()
        .join("prefixes/default/live-identity.json")
        .exists());
    assert!(state.path().join("prefixes/default/index.sqlite").exists());
    assert!(state
        .path()
        .join("prefixes/default/keys/pek_private.der")
        .exists());
}
