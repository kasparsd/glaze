//! `inherit` without `--dry-run`: taking over the official client's backup.
//!
//! The fixtures are synthetic (nothing from a real install). They follow the layout
//! docs/protocol/spec.md calls CONFIRMED (two Windows installs, 10.0.4.1081): the identity in
//! `bzreports/bzhost_testimony_x.xml` and `bzinstall.xml`, the public key in `userPub.pem`,
//! `bzfileids.dat`, `bzlastassignedfileid.dat` and `bz_done_YYYYMMDD_0.dat`. Paths are POSIX, so
//! the file-level tests are skipped on Windows.
#![cfg(not(windows))]

use bzengine::bzdone;
use bzengine::excludes::Excludes;
use bzengine::inherit::{inherit_apply, official_in, ApplyError, ApplyReport, ApplyRequest};
use bzengine::profile::Store;
use bzengine::scan;
use bzkit::bzdone::{reassembly_fguid, Action, ChunkInfo, Line};
use sha1::{Digest, Sha1};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

/// A synthetic public key (generated for these tests; its private half was thrown away).
const PUBLIC_KEY: &str = "-----BEGIN PUBLIC KEY-----
MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAwdhdcq9LHXlD3OyJ/EFp
O4pT2WUyClt5qxqH4jwBckZk2PpHu0r0Hs8UumYZrZPhm8P6tLjheJcrE4DoteCH
RlSm+JgXFzhCyCFViivGL1tsZoefmbvk7+s1zZFF4NhRjrNw8qi4iHTTQz0CzCjB
vFF7k6B4F1POSnq/s1lEQsch89CqItzwYlu80u4bu7Av5TZaAp5FQzIHjP9FFBoE
I/rEUly2BBZCZbCvsXTLuwLoR9cieZdN29AbcL+spmy0AALrJ93UKJMwCTkvMuQS
3YiPxhNHyMVP2Vb2k4ABbNLnIRHDN/PAvHyuv2GjxBsihzhNsMzrcs6mDTwQQPuA
NQIDAQAB
-----END PUBLIC KEY-----
";

const HGUID: &str = "a1b2c3d4e5f60718293a4b5c";
const CLUSTER: &str = "003";
const HOST: &str = "test-machine_2026_01_01";
const IBS: &str = "ibs_0123456789abcdef01234567";

fn tempdir() -> tempfile::TempDir {
    tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap()
}

fn sha1(b: &[u8]) -> [u8; 20] {
    Sha1::digest(b).into()
}

fn fguid(id: u64) -> String {
    format!("4_h{HGUID}_f{id:016x}_d20260101_m000000_c{CLUSTER}_v0312050_t0050")
}

struct L {
    path: PathBuf,
    id: u64,
    size: u64,
    mod_ms: u64,
}

impl L {
    fn base(&self, action: Action) -> Line {
        Line {
            action,
            flags: "---".into(),
            timestamp: "20260101000000".into(),
            fguid: fguid(self.id),
            thread: "u--".into(),
            file_id: self.id,
            chunk: ChunkInfo::None,
            sha1: None,
            create_ms: Some(self.mod_ms),
            mod_ms: Some(self.mod_ms),
            chunk_file_id: None,
            size: self.size,
            path: self.path.to_str().unwrap().into(),
        }
    }
    fn added(&self, sha1: [u8; 20]) -> Line {
        Line {
            chunk: ChunkInfo::Whole,
            sha1: Some(sha1),
            flags: "m--".into(),
            thread: "u08".into(),
            ..self.base(Action::Added)
        }
    }
    fn reference(&self, sha1: [u8; 20]) -> Line {
        Line {
            chunk: ChunkInfo::Whole,
            sha1: Some(sha1),
            flags: "d--".into(),
            ..self.base(Action::Deduplicated)
        }
    }
    fn part(&self, n: u32, cf: u64) -> Line {
        Line {
            chunk: ChunkInfo::Part(n),
            sha1: Some([0xcd; 20]),
            chunk_file_id: Some(cf),
            fguid: fguid(cf),
            ..self.base(Action::Added)
        }
    }
    fn reassembled(&self, parts: u32) -> Line {
        Line {
            chunk: ChunkInfo::Reassembly(parts),
            fguid: reassembly_fguid(HGUID, CLUSTER),
            ..self.base(Action::Reassembled)
        }
    }
    fn deleted(&self) -> Line {
        Line {
            fguid: bzkit::bzdone::reassembly_fguid(HGUID, CLUSTER),
            ..self.base(Action::Deleted)
        }
    }
}

fn set_mtime(path: &Path, ms: u64) {
    let f = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    f.set_modified(UNIX_EPOCH + Duration::from_millis(ms))
        .unwrap();
}

/// A synthetic official install and a tree it backed up.
struct Official {
    _dir: tempfile::TempDir,
    root: PathBuf,
    bzdata: PathBuf,
    install: PathBuf,
    tree: PathBuf,
    data: PathBuf,
}

impl Official {
    fn log_dir(&self) -> PathBuf {
        self.bzdata.join("bzbackup").join("bzdatacenter")
    }
    fn path(&self, name: &str) -> PathBuf {
        self.tree.join(name)
    }
    fn request<'a>(
        &'a self,
        profile: &'a str,
        processes: &'a dyn Fn() -> Result<Vec<String>, String>,
    ) -> ApplyRequest<'a> {
        ApplyRequest {
            data_root: &self.data,
            profile,
            bzdata: &self.bzdata,
            install_dir: Some(&self.install),
            public_key: None,
            server: "http://127.0.0.1:9",
            lenient: false,
            skip_running_check: false,
            processes,
        }
    }
}

const NONE: &(dyn Fn() -> Result<Vec<String>, String> + Sync) = &|| Ok(Vec::new());

const T_UNCHANGED: u64 = 1_700_000_000_000;
const T_TOUCHED_LOGGED: u64 = 1_700_000_001_000;
const T_EDITED_LOGGED: u64 = 1_700_000_002_000;

/// Files of the official backup (ids in brackets):
/// unchanged (1), touched (2: mtime moved, same bytes), edited (3: new bytes), dup (4: only a
/// `=` line), big (5: a large file, parts 6 and 7), gone (8: not on disk), deleted (9: `-` last,
/// but a file is back at that path), pending (10: an id given, never uploaded). The counter
/// file says 12, so the next id is 13.
fn official() -> Official {
    let dir = tempdir();
    let root = dir.path().to_path_buf();
    let bzdata = root.join("ProgramData").join("bzdata");
    let install = root.join("install");
    let tree = root.join("tree");
    let data = root.join("glaze");
    for d in [
        bzdata.join("bzbackup").join("bzdatacenter"),
        bzdata.join("bzreports"),
        install.clone(),
        tree.clone(),
    ] {
        std::fs::create_dir_all(d).unwrap();
    }
    let o = Official {
        _dir: dir,
        root,
        bzdata,
        install,
        tree,
        data,
    };
    // Identity.
    std::fs::write(
        o.bzdata.join("bzreports").join("bzhost_testimony_x.xml"),
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<content_testify>\n<host_testimony\n \
             hguid=\"{HGUID}\"\n version=\"10.0.4.1081\"\n cluster_num=\"{CLUSTER}\"\n \
             nqhost_hex=\"{}\"\n plat=\"win32\" />\n</content_testify>\n",
            hex::encode(HOST)
        ),
    )
    .unwrap();
    std::fs::write(
        o.bzdata.join("bzinfo.xml"),
        format!("<bzinfo>\n<myidentity online_hostname=\"{HOST}\" bzlogin=\"x\" />\n</bzinfo>\n"),
    )
    .unwrap();
    std::fs::write(
        o.install.join("bzinstall.xml"),
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<bzinstall>\n<bzdir datadir=\"x\"/>\n\
             <bzuniqueid hguid=\"{HGUID}\"/>\n<bzdatacenter bzurl=\"https://ca{CLUSTER}.backblaze.com\"/>\n\
             <bzcluster bzcaurl=\"https://ca{CLUSTER}.backblaze.com\" cluster_num=\"{CLUSTER}\"/>\n</bzinstall>\n"
        ),
    )
    .unwrap();
    std::fs::write(o.install.join("userPub.pem"), PUBLIC_KEY).unwrap();

    // The tree.
    let unchanged = o.path("unchanged.txt");
    std::fs::write(&unchanged, b"unchanged").unwrap();
    set_mtime(&unchanged, T_UNCHANGED);
    let touched = o.path("touched.txt");
    std::fs::write(&touched, b"touched!!").unwrap();
    set_mtime(&touched, T_TOUCHED_LOGGED + 5_000);
    let edited = o.path("edited.txt");
    std::fs::write(&edited, b"edited, new bytes").unwrap();
    let dup = o.path("dup.txt");
    std::fs::write(&dup, b"duplicate").unwrap();
    set_mtime(&dup, T_UNCHANGED + 1);
    let big = o.path("big.bin");
    std::fs::write(&big, vec![7u8; 4096]).unwrap();
    set_mtime(&big, T_UNCHANGED + 2);
    let deleted = o.path("deleted.txt");
    std::fs::write(&deleted, b"back again").unwrap();
    let new = o.path("new.txt");
    std::fs::write(&new, b"brand new").unwrap();

    let l = |name: &str, id: u64, size: u64, mod_ms: u64| L {
        path: o.path(name),
        id,
        size,
        mod_ms,
    };
    let lines = vec![
        l("unchanged.txt", 1, 9, T_UNCHANGED).added(sha1(b"unchanged")),
        l("touched.txt", 2, 9, T_TOUCHED_LOGGED).added(sha1(b"touched!!")),
        l("edited.txt", 3, 11, T_EDITED_LOGGED).added(sha1(b"edited, old")),
        l("dup.txt", 4, 9, T_UNCHANGED + 1).reference(sha1(b"duplicate")),
        l("big.bin", 5, 4096, T_UNCHANGED + 2).part(0, 6),
        l("big.bin", 5, 4096, T_UNCHANGED + 2).part(1, 7),
        l("big.bin", 5, 4096, T_UNCHANGED + 2).reassembled(2),
        l("gone.txt", 8, 4, T_UNCHANGED).added(sha1(b"gone")),
        l("deleted.txt", 9, 4, T_UNCHANGED).added(sha1(b"old!")),
        l("deleted.txt", 9, 4, T_UNCHANGED).deleted(),
    ];
    let mut body = String::new();
    // The client's own filler line: a `#` version, a sentinel id. Not state.
    body.push_str(&format!(
        "#\t+\tb--\t20260101000000\t{}\tu--\t0123456789abcdef\tk-_n-----\tg{}\t{:016x}\t{:016x}\t-\t1\t/zzz_bloat_yyy/x\n",
        reassembly_fguid(HGUID, CLUSTER),
        "6625b20ac17ee1ab805f5acc5c210fed2c9de5a",
        1,
        1
    ));
    for line in &lines {
        body.push_str(&line.encode().unwrap());
        body.push('\n');
    }
    std::fs::write(o.log_dir().join("bz_done_20260101_0.dat"), body).unwrap();

    // The id files.
    let mut ids = String::new();
    for (id, name) in [
        (1, "unchanged.txt"),
        (2, "touched.txt"),
        (3, "edited.txt"),
        (4, "dup.txt"),
        (5, "big.bin"),
        (8, "gone.txt"),
        (9, "deleted.txt"),
        (10, "pending.txt"),
    ] {
        ids.push_str(&format!("{id:016x}\t{}\n", o.path(name).display()));
    }
    ids.push_str(&format!(
        "x{:016x}_5_00000\t{}\n",
        6,
        o.path("big.bin").display()
    ));
    ids.push_str(&format!(
        "x{:016x}_5_00001\t{}\n",
        7,
        o.path("big.bin").display()
    ));
    std::fs::write(o.bzdata.join("bzbackup").join("bzfileids.dat"), ids).unwrap();
    std::fs::write(
        o.bzdata.join("bzbackup").join("bzlastassignedfileid.dat"),
        "c",
    )
    .unwrap();
    o
}

fn apply(o: &Official, profile: &str) -> Result<ApplyReport, ApplyError> {
    inherit_apply(&o.request(profile, NONE))
}

fn refused(r: Result<ApplyReport, ApplyError>) -> Vec<String> {
    match r {
        Err(ApplyError::Refused(v)) => v,
        Err(e) => panic!("expected a refusal, got: {e}"),
        Ok(_) => panic!("expected a refusal, but it went ahead"),
    }
}

fn nothing_written(o: &Official) {
    assert!(
        !o.data.join("profiles").exists(),
        "a refusal must not create anything"
    );
}

// ---------------------------------------------------------------------------------------------
// What it takes over
// ---------------------------------------------------------------------------------------------

#[test]
fn it_takes_over_the_identity_the_log_and_the_counter() {
    let o = official();
    let before: Vec<u8> = std::fs::read(o.log_dir().join("bz_done_20260101_0.dat")).unwrap();
    let r = apply(&o, "inh").unwrap();
    assert_eq!((r.hguid.as_str(), r.cluster.as_str()), (HGUID, CLUSTER));
    assert_eq!(r.marker_lines, 1);
    assert_eq!(r.unreadable_lines, 0);
    assert_eq!(r.log_lines, 11);
    assert_eq!(r.ids.next_file_id, 13);
    assert_eq!(r.ids.last_assigned_file, Some(12));

    let store = Store::at(&o.data);
    let p = store.existing_profile("inh").unwrap();
    let id = p.identity().unwrap();
    assert_eq!(
        (id.hguid.as_str(), id.cluster_num.as_str()),
        (HGUID, CLUSTER)
    );
    assert_eq!(id.nqhost, HOST);
    assert!(
        id.endpoints.cluster_hosts,
        "inherit is the Backblaze protocol"
    );
    assert!(id.auth_token.is_empty() && id.client_token.is_none());
    // The key is the official file, byte for byte, and uploading needs only that.
    assert_eq!(id.host_public_key_pem.as_deref(), Some(PUBLIC_KEY));
    assert!(!p.key_path().exists(), "no private key exists to copy");
    assert!(p.public_key().is_ok());
    assert!(p.targets_backblaze());

    // The log is the official file, byte for byte, and may never shrink below it.
    let copy = bzdone::log_dir(&p.root).join("bz_done_20260101_0.dat");
    assert_eq!(std::fs::read(&copy).unwrap(), before);
    let ix = p.index().unwrap();
    bzdone::sync_files(&ix, &bzdone::log_dir(&p.root), true).unwrap();
    assert_eq!(
        std::fs::read(&copy).unwrap(),
        before,
        "a sync appends nothing"
    );
    std::fs::write(&copy, &before[..before.len() / 2]).unwrap();
    assert!(bzdone::check_not_shrunk(&ix, &bzdone::log_dir(&p.root)).is_err());
    std::fs::write(&copy, &before).unwrap();

    // Counter and ids.
    assert_eq!(ix.next_file_id().unwrap(), Some(13));
    assert_eq!(
        ix.file_id_of(o.path("edited.txt").to_str().unwrap())
            .unwrap(),
        Some(3)
    );
    assert_eq!(
        ix.file_id_of(o.path("pending.txt").to_str().unwrap())
            .unwrap(),
        Some(10)
    );
    assert_eq!(
        ix.path_of_file_id(7).unwrap().as_deref(),
        o.path("big.bin").to_str()
    );
    assert_eq!(r.ids.claimed, 10);
    assert!(!o
        .bzdata
        .join("bzbackup")
        .join("bzdatacenter")
        .join("bz_published.json")
        .exists());
}

#[test]
fn the_next_scan_queues_only_what_is_new_or_changed() {
    let o = official();
    let r = apply(&o, "inh").unwrap();
    let f = &r.files;
    assert_eq!(
        f.uploaded_in_log, 6,
        "unchanged touched edited dup big gone"
    );
    assert_eq!(f.unchanged_on_disk, 3, "unchanged dup big");
    assert_eq!(f.changed_on_disk, 2, "touched edited");
    assert_eq!(f.missing_on_disk, 1);
    assert_eq!(f.deleted_in_log, 1);

    let p = Store::at(&o.data).existing_profile("inh").unwrap();
    let ix = p.index().unwrap();
    let ex = Excludes::with_defaults(&[], &[]).unwrap();
    let s = scan::scan(&ix, std::slice::from_ref(&o.tree), &ex).unwrap();
    assert_eq!(s.clean, 3, "unchanged, dup and big match what the log says");
    assert_eq!(
        s.touched, 1,
        "touched.txt has the same bytes: hashed, not uploaded"
    );
    assert_eq!(s.queued, 3, "edited, new, and the re-created deleted file");
    let mut pending: Vec<String> = ix.pending().unwrap().into_iter().map(|(p, _)| p).collect();
    pending.sort();
    let mut want: Vec<String> = ["edited.txt", "new.txt", "deleted.txt"]
        .iter()
        .map(|n| o.path(n).to_str().unwrap().to_string())
        .collect();
    want.sort();
    assert_eq!(pending, want);

    // Ids: a changed or re-created file keeps its id; a new one continues the official counter.
    let edited = o.path("edited.txt");
    let deleted = o.path("deleted.txt");
    let new = o.path("new.txt");
    let got = ix
        .path_file_ids(&[
            (new.to_str().unwrap(), 1),
            (edited.to_str().unwrap(), 1),
            (deleted.to_str().unwrap(), 1),
        ])
        .unwrap();
    assert_eq!(got, vec![vec![13], vec![3], vec![9]]);
    // A large file's parts have their own ids (slot n+1).
    let big = o.path("big.bin");
    let ids = ix.path_file_ids(&[(big.to_str().unwrap(), 3)]).unwrap();
    assert_eq!(ids, vec![vec![5, 6, 7]]);
}

#[test]
fn a_run_twice_into_the_same_name_refuses_and_leaves_the_first_alone() {
    let o = official();
    apply(&o, "inh").unwrap();
    let id_before = std::fs::read(o.data.join("profiles/inh/live-identity.json")).unwrap();
    let why = refused(apply(&o, "inh"));
    assert!(
        why.iter().any(|w| w.contains("already registered")),
        "{why:?}"
    );
    assert_eq!(
        std::fs::read(o.data.join("profiles/inh/live-identity.json")).unwrap(),
        id_before
    );
}

#[test]
fn an_interrupted_run_is_cleared_and_redone() {
    let o = official();
    let dir = o.data.join("profiles").join("inh");
    std::fs::create_dir_all(dir.join("bzdata")).unwrap();
    std::fs::write(dir.join("inherit.partial"), "x").unwrap();
    std::fs::write(dir.join("index.sqlite"), "junk").unwrap();
    apply(&o, "inh").unwrap();
    assert!(!dir.join("inherit.partial").exists());
    assert!(dir.join("live-identity.json").exists());
}

#[test]
fn the_official_folder_is_untouched() {
    let o = official();
    let snapshot = |root: &Path| {
        let mut v: Vec<(PathBuf, Vec<u8>)> = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    v.push((p.clone(), std::fs::read(&p).unwrap()));
                }
            }
        }
        v.sort();
        v
    };
    let before = (snapshot(&o.bzdata), snapshot(&o.install));
    apply(&o, "inh").unwrap();
    assert_eq!(before, (snapshot(&o.bzdata), snapshot(&o.install)));
}

// ---------------------------------------------------------------------------------------------
// What it refuses
// ---------------------------------------------------------------------------------------------

#[test]
fn it_refuses_while_the_official_client_runs_and_writes_nothing() {
    let o = official();
    let running = || Ok(vec!["bzserv".to_string(), "bztransmit".to_string()]);
    let why = refused(inherit_apply(&o.request("inh", &running)));
    assert!(
        why[0].contains("running") && why[0].contains("bzserv"),
        "{why:?}"
    );
    nothing_written(&o);
    // And when the process list can't be read, it can't say "stopped".
    let broken = || Err("no ps".to_string());
    let why = refused(inherit_apply(&o.request("inh", &broken)));
    assert!(why[0].contains("cannot tell"), "{why:?}");
    nothing_written(&o);
    // Unless told to skip the check.
    let mut req = o.request("inh", &broken);
    req.skip_running_check = true;
    inherit_apply(&req).unwrap();
}

#[test]
fn only_the_official_programs_count_as_the_official_client() {
    let names: Vec<String> = [
        "/Library/Backblaze.bzpkg/bztransmit",
        "C:\\Program Files\\Backblaze\\BZSERV.EXE",
        "bzclient",
        "bzclient.exe",
        "/usr/bin/bash",
    ]
    .map(String::from)
    .to_vec();
    assert_eq!(official_in(&names), ["bzserv", "bztransmit"]);
}

#[test]
fn it_refuses_when_two_sources_disagree_about_the_hguid_or_cluster() {
    let o = official();
    std::fs::write(
        o.install.join("bzinstall.xml"),
        "<bzinstall><bzuniqueid hguid=\"ffffffffffffffffffffffff\"/>\
         <bzcluster bzcaurl=\"https://ca004.backblaze.com\" cluster_num=\"004\"/></bzinstall>",
    )
    .unwrap();
    let why = refused(apply(&o, "inh")).join("\n");
    assert!(why.contains("disagrees about the hguid"), "{why}");
    assert!(why.contains("disagrees about the cluster"), "{why}");
    nothing_written(&o);
}

#[test]
fn it_refuses_a_log_with_lines_of_another_hguid() {
    let o = official();
    let f = o.log_dir().join("bz_done_20260101_0.dat");
    let body = std::fs::read_to_string(&f).unwrap();
    let other = body.replacen(&format!("4_h{HGUID}"), "4_hffffffffffffffffffffffff", 1);
    std::fs::write(&f, other).unwrap();
    let why = refused(apply(&o, "inh")).join("\n");
    assert!(why.contains("different hguids"), "{why}");
    nothing_written(&o);
}

#[test]
fn it_refuses_a_split_log_and_an_unterminated_last_line() {
    let o = official();
    std::fs::write(o.log_dir().join("bz_done_20260102_1.dat"), "").unwrap();
    let why = refused(apply(&o, "inh")).join("\n");
    assert!(why.contains("split log"), "{why}");

    let o = official();
    let f = o.log_dir().join("bz_done_20260101_0.dat");
    let mut b = std::fs::read(&f).unwrap();
    b.pop();
    std::fs::write(&f, b).unwrap();
    let why = refused(apply(&o, "inh")).join("\n");
    assert!(why.contains("no newline"), "{why}");
    nothing_written(&o);
}

#[test]
fn it_refuses_a_log_that_is_not_utf8_or_not_there() {
    let o = official();
    let f = o.log_dir().join("bz_done_20260101_0.dat");
    let mut b = std::fs::read(&f).unwrap();
    b.splice(0..0, b"5\t\xff\xfe\n".iter().copied());
    std::fs::write(&f, b).unwrap();
    assert!(refused(apply(&o, "inh"))
        .join("\n")
        .contains("not valid UTF-8"));

    let o = official();
    std::fs::remove_file(o.log_dir().join("bz_done_20260101_0.dat")).unwrap();
    assert!(refused(apply(&o, "inh"))
        .join("\n")
        .contains("nothing to inherit"));
}

#[test]
fn it_refuses_without_the_host_public_key_or_with_a_bad_one() {
    let o = official();
    std::fs::remove_file(o.install.join("userPub.pem")).unwrap();
    let mut req = o.request("inh", NONE);
    req.install_dir = None;
    let why = refused(inherit_apply(&req)).join("\n");
    assert!(why.contains("userPub.pem"), "{why}");
    nothing_written(&o);
    // Given explicitly, it must be an RSA public key.
    let junk = o.root.join("junk.pem");
    std::fs::write(&junk, "not a key").unwrap();
    let mut req = o.request("inh", NONE);
    req.public_key = Some(&junk);
    let why = refused(inherit_apply(&req)).join("\n");
    assert!(why.contains("not an RSA public key"), "{why}");
    // A good one passed with --public-key works even with no install folder.
    let good = o.root.join("good.pem");
    std::fs::write(&good, PUBLIC_KEY).unwrap();
    let mut req = o.request("inh", NONE);
    req.public_key = Some(&good);
    inherit_apply(&req).unwrap();
}

#[test]
fn a_fileid_conflict_refuses_unless_lenient_and_then_drops_the_later_claim() {
    let o = official();
    // The id files give the edited file's id to another path too.
    let ids = o.bzdata.join("bzbackup").join("bzfileids.dat");
    let mut t = std::fs::read_to_string(&ids).unwrap();
    t.push_str(&format!(
        "{:016x}\t{}\n",
        3,
        o.path("elsewhere.txt").display()
    ));
    std::fs::write(&ids, t).unwrap();
    let why = refused(apply(&o, "inh")).join("\n");
    assert!(
        why.contains("fileId conflicts") && why.contains("--lenient"),
        "{why}"
    );
    nothing_written(&o);
    let mut req = o.request("inh", NONE);
    req.lenient = true;
    let r = inherit_apply(&req).unwrap();
    assert!(r.warnings.iter().any(|w| w.contains("--lenient")));
    let ix = Store::at(&o.data)
        .existing_profile("inh")
        .unwrap()
        .index()
        .unwrap();
    assert_eq!(
        ix.file_id_of(o.path("edited.txt").to_str().unwrap())
            .unwrap(),
        Some(3)
    );
    assert_eq!(
        ix.file_id_of(o.path("elsewhere.txt").to_str().unwrap())
            .unwrap(),
        None
    );
}

#[test]
fn without_any_counter_file_a_large_file_makes_the_counter_unknowable() {
    let o = official();
    std::fs::remove_file(o.bzdata.join("bzbackup").join("bzfileids.dat")).unwrap();
    std::fs::remove_file(o.bzdata.join("bzbackup").join("bzlastassignedfileid.dat")).unwrap();
    let why = refused(apply(&o, "inh")).join("\n");
    assert!(why.contains("counter can't be established"), "{why}");
}

#[test]
fn a_counter_file_below_the_ids_in_use_is_raised_with_a_note() {
    let o = official();
    std::fs::write(
        o.bzdata.join("bzbackup").join("bzlastassignedfileid.dat"),
        "3",
    )
    .unwrap();
    let r = apply(&o, "inh").unwrap();
    assert_eq!(r.ids.next_file_id, 11, "after the highest id in use (10)");
    assert!(r
        .warnings
        .iter()
        .any(|w| w.contains("below the highest id")));
}

#[test]
fn state_of_another_os_is_refused_unless_lenient() {
    let o = official();
    let f = o.log_dir().join("bz_done_20260101_0.dat");
    let body = std::fs::read_to_string(&f).unwrap();
    // Every path becomes a Windows path.
    let prefix = o.tree.to_str().unwrap();
    std::fs::write(&f, body.replace(prefix, "C:\\users\\x")).unwrap();
    let ids = o.bzdata.join("bzbackup").join("bzfileids.dat");
    let t = std::fs::read_to_string(&ids).unwrap();
    std::fs::write(&ids, t.replace(prefix, "C:\\users\\x")).unwrap();
    let why = refused(apply(&o, "inh")).join("\n");
    assert!(why.contains("other OS"), "{why}");
    let mut req = o.request("inh", NONE);
    req.lenient = true;
    let r = inherit_apply(&req).unwrap();
    assert_eq!(r.files.other_os, 6);
    assert_eq!(r.files.unchanged_on_disk, 0);
    // The ids are still claimed, so nothing of the official backup can be given out again.
    assert_eq!(r.ids.next_file_id, 13);
}

#[test]
fn lines_glaze_cannot_read_stay_in_the_log_and_are_reported() {
    let o = official();
    let f = o.log_dir().join("bz_done_20260101_0.dat");
    let mut body = std::fs::read_to_string(&f).unwrap();
    body.push_str("4\told version four line\ngarbage\n");
    std::fs::write(&f, &body).unwrap();
    let r = apply(&o, "inh").unwrap();
    assert_eq!(r.unreadable_lines, 2);
    let p = Store::at(&o.data).existing_profile("inh").unwrap();
    assert_eq!(
        std::fs::read_to_string(bzdone::log_dir(&p.root).join("bz_done_20260101_0.dat")).unwrap(),
        body
    );
}

#[test]
fn it_never_signs_in_or_opens_a_connection() {
    // The destination here is a closed port: the run succeeds because it makes no request.
    let o = official();
    let r = apply(&o, "inh").unwrap();
    assert_eq!(r.server, "http://127.0.0.1:9");
}

/// The official client sends `ibs_code` in every sync_host_info. A host that inherited has one in
/// its testimony file; sending `none` instead made production answer `incorrect_ibs_code`
/// (CONFIRMED, 2026-12-11), so the identity keeps it.
#[test]
fn the_ibs_code_of_an_inherited_host_is_kept_in_the_identity() {
    let o = official();
    let f = o.bzdata.join("bzreports").join("bzhost_testimony_x.xml");
    let t = std::fs::read_to_string(&f).unwrap();
    std::fs::write(
        &f,
        t.replace("plat=", &format!("ibs_code=\"{IBS}\"\n plat=")),
    )
    .unwrap();
    apply(&o, "inh").unwrap();
    let id = Store::at(&o.data)
        .existing_profile("inh")
        .unwrap()
        .identity()
        .unwrap();
    assert_eq!(id.ibs_code.as_deref(), Some(IBS));

    // A host that never inherited says `none`, or nothing usable: no code.
    let o = official();
    let f = o.bzdata.join("bzreports").join("bzhost_testimony_x.xml");
    let t = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, t.replace("plat=", "ibs_code=\"none\"\n plat=")).unwrap();
    apply(&o, "inh").unwrap();
    let id = Store::at(&o.data)
        .existing_profile("inh")
        .unwrap()
        .identity()
        .unwrap();
    assert_eq!(id.ibs_code, None);
}

/// A file taken over whose modification time moved but whose bytes did not is not uploaded; the
/// official client logs `=` with flags `dp-`, the path's own fileId and the old line's fguid.
#[test]
fn an_mtime_only_change_logs_an_equals_line_with_the_old_fguid_and_uploads_nothing() {
    let o = official();
    apply(&o, "inh").unwrap();
    let p = Store::at(&o.data).existing_profile("inh").unwrap();
    let ix = p.index().unwrap();
    let ex = Excludes::with_defaults(&[], &[]).unwrap();
    let s = scan::scan(&ix, std::slice::from_ref(&o.tree), &ex).unwrap();
    assert_eq!(s.touched, 1);
    assert!(
        !ix.pending()
            .unwrap()
            .iter()
            .any(|(p, _)| p.ends_with("touched.txt")),
        "nothing to upload for touched.txt"
    );
    let dir = bzdone::log_dir(&p.root);
    bzdone::sync_files(&ix, &dir, true).unwrap();
    let mut eq = Vec::new();
    for e in std::fs::read_dir(&dir).unwrap().flatten() {
        if e.file_name().to_string_lossy().ends_with(".dat") {
            for l in std::fs::read_to_string(e.path()).unwrap().lines() {
                let c: Vec<&str> = l.split('\t').collect();
                if c.len() == 14 && c[1] == "=" && c[13].ends_with("touched.txt") {
                    eq.push(c.iter().map(|s| (*s).to_string()).collect::<Vec<_>>());
                }
            }
        }
    }
    assert_eq!(eq.len(), 1, "{eq:?}");
    let c = &eq[0];
    assert_eq!(c[2], "dp-");
    assert_eq!(c[4], fguid(2), "the fguid of the line that uploaded it");
    assert_eq!(c[6], format!("{:016x}", 2), "the same fileId");
    assert_eq!(c[8], hex::encode(sha1(b"touched!!")));
}

#[test]
fn a_verbatim_windows_path_is_written_the_way_the_official_client_writes_it() {
    use bzengine::profile::simplify_verbatim as s;
    assert_eq!(
        s(r"\\?\C:\users\x\f.txt").as_deref(),
        Some(r"C:\users\x\f.txt")
    );
    assert_eq!(s(r"\\?\UNC\srv\share\f").as_deref(), Some(r"\\srv\share\f"));
    assert_eq!(s(r"C:\users\x"), None);
    assert_eq!(s(r"\\?\Volume{1234}\x"), None);
    assert_eq!(s("/Users/x"), None);
}
