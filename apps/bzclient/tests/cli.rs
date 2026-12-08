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
