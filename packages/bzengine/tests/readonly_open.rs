//! The read-only open used by `status` must not block on, or be blocked by, a writer.

use bzengine::index::Index;

#[test]
fn read_only_open_reads_while_writer_holds_transaction() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.sqlite");
    let writer = Index::open(&path).unwrap();
    let tx = writer.begin().unwrap();
    tx.execute("INSERT INTO meta(k, v) VALUES ('probe', 1)", [])
        .unwrap();

    let reader = Index::open_read_only(&path).unwrap();
    assert!(reader.counts().is_ok());
    drop(reader);
    tx.commit().unwrap();
}

#[test]
fn read_only_open_leaves_file_mode_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.sqlite");
    drop(Index::open(&path).unwrap());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        drop(Index::open_read_only(&path).unwrap());
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640);
    }
}

#[test]
fn read_only_open_of_missing_file_errors() {
    let dir = tempfile::tempdir().unwrap();
    assert!(Index::open_read_only(&dir.path().join("none.sqlite")).is_err());
}
