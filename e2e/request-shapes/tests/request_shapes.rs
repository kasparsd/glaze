//! Snapshot test of the request shapes Glaze sent in the e2e scenarios.
//!
//! The runner (`E2E_SHAPES_OUT=target/e2e-shapes node e2e/run.ts all`) writes one JSON file per
//! scenario: for each endpoint the distinct redacted request shapes (header names, content type,
//! query names, body field names and value formats; no values). This test snapshots each file with
//! insta. A shape change shows up as a snapshot diff to review with `cargo insta review`; the
//! comparison against the OFFICIAL shapes stays in the runner (`official-shapes`), where the
//! scenario that produced the requests lives. Without runner output the test does nothing, so a
//! plain `cargo test --workspace` stays green.

use std::path::PathBuf;

fn shapes_dir() -> PathBuf {
    std::env::var_os("E2E_SHAPES_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/e2e-shapes")
        })
}

#[test]
fn glaze_request_shapes_are_stable() {
    let dir = shapes_dir().join(std::env::consts::OS);
    let Ok(rd) = std::fs::read_dir(&dir) else {
        eprintln!(
            "no runner output in {}: skipped (run `E2E_SHAPES_OUT=... node e2e/run.ts all` first)",
            dir.display()
        );
        return;
    };
    let mut files: Vec<_> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    for f in files {
        let name = f.file_stem().unwrap().to_string_lossy().to_string();
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
        if v.as_object().is_some_and(|o| o.is_empty()) {
            continue; // a scenario that sends no requests of its own (fixtures-clean)
        }
        // One snapshot set per OS: a Linux client reports no volumes, so it sends no testimony, filecheck or extras.
        insta::with_settings!({ snapshot_path => "snapshots", prepend_module_to_snapshot => false, snapshot_suffix => std::env::consts::OS }, {
            insta::assert_yaml_snapshot!(name, v);
        });
    }
}
