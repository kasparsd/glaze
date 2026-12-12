//! What a pass publishes, against a mock control plane: the never-smaller comb (R25), a file
//! check that is not clean (R22) and `lastbackup` after a pass that uploaded nothing (R24).
//! docs/protocol/spec.md section 9.

use bzengine::bzdone;
use bzengine::index::Index;
use bzengine::publish::{publish_pass, PublishReport, MAX_BLOAT_ITERATIONS};
use bzkit::bzdone::{Action, ChunkInfo, Line};
use bzkit::catalog;
use bzkit::crypto::{self, KeyPair};
use bzkit::live_client::{LiveEndpoints, LiveIdentity};
use chrono::{DateTime, Utc};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

const HGUID: &str = "0123456789abcdef01234567";
const DAY: &str = "20261209";

fn keys() -> &'static KeyPair {
    static K: OnceLock<KeyPair> = OnceLock::new();
    K.get_or_init(|| crypto::generate_rsa_keypair(2048).unwrap())
}

/// What the mock server was sent, and what it holds and answers.
#[derive(Default)]
struct State {
    requests: Vec<(String, Vec<u8>)>,
    /// `sizeInBytes` the inventory reports for the day's comb (0: none held).
    held: u64,
    /// The `filecheck` reply body.
    filecheck: String,
    /// `bz_comb_inventory` answers HTTP 500.
    inventory_down: bool,
    /// The last comb received: its SHA-1 and size, what the inventory reports once `held` is spent.
    uploaded: Option<(String, u64)>,
}

#[derive(Clone)]
struct Server(Arc<Mutex<State>>);

const CLEAN: &str = r#"<filecheckresponse><metainfo bypass="false" hguid="h" file_check_is_clean="true" safety_frozen="not_frozen" /></filecheckresponse>"#;

impl Respond for Server {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let path = req.url.path().to_string();
        let mut s = self.0.lock().unwrap();
        s.requests.push((path.clone(), req.body.clone()));
        let ok = |attrs: &str| {
            ResponseTemplate::new(200).set_body_string(format!(
                r#"<?xml version="1.0" encoding="UTF-8" ?><content><response result="true" reason="none"{attrs}/></content>"#
            ))
        };
        match path.as_str() {
            "/api/sync_host_info" => {
                ok(r#" bz_auth_token="tok" bz_upload_url="http://x" bz_cvt="c003_v0312051_t0015""#)
            }
            "/api/bz_comb_inventory" if s.inventory_down => ResponseTemplate::new(500),
            "/api/bz_comb_inventory" => {
                let entry = |sha1: String, size: u64| {
                    serde_json::json!([{
                        "filename": format!("bz_comb_{DAY}_{HGUID}.bzcf"),
                        "lastModified": 1, "sha1": sha1, "sizeInBytes": size
                    }])
                };
                let files = match (&s.uploaded, s.held) {
                    (_, held) if held > 0 => entry("0".repeat(40), held),
                    (Some((sha1, size)), _) => entry(sha1.clone(), *size),
                    _ => serde_json::json!([]),
                };
                ResponseTemplate::new(200).set_body_json(
                    serde_json::json!({"asOf": 1, "bzcombFiles": files, "hguid": HGUID}),
                )
            }
            "/api/upload_bzcomb" => {
                if let Some(comb) = comb_in(&req.body) {
                    s.uploaded = Some((bzkit::livewire::sha1_hex(comb), comb.len() as u64));
                }
                s.held = 0; // the server now holds what was sent
                ok("")
            }
            "/api/filecheck" => ResponseTemplate::new(200).set_body_string(s.filecheck.clone()),
            _ => ok(""),
        }
    }
}

/// The comb inside an `upload_bzcomb` multipart body.
fn comb_in(body: &[u8]) -> Option<&[u8]> {
    let start = body.windows(8).position(|w| w == b"bzcf_vr1")?;
    let end = body.windows(8).rposition(|w| w == b"bzcf_end")? + 48;
    Some(&body[start..end])
}

struct Fixture {
    _dir: tempfile::TempDir,
    ix: Index,
    log: PathBuf,
    server: MockServer,
    state: Arc<Mutex<State>>,
}

fn line(n: u64) -> Line {
    Line {
        action: Action::Added,
        flags: "m--".into(),
        timestamp: format!("{DAY}120000"),
        fguid: format!("4_h{HGUID}_f{n:016x}_d{DAY}_m120000_c003_v0312051_t0015"),
        thread: "u01".into(),
        file_id: n,
        chunk: ChunkInfo::Whole,
        sha1: Some([n as u8; 20]),
        create_ms: Some(1),
        mod_ms: Some(2),
        chunk_file_id: None,
        size: 10,
        path: format!("/data/file{n}.TXT"),
    }
}

async fn fixture(lines: u64) -> Fixture {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let log = bzdone::log_dir(dir.path());
    std::fs::create_dir_all(&log).unwrap();
    let ix = Index::open_in_memory().unwrap();
    for n in 1..=lines {
        ix.log_done(DAY, &[line(n)]).unwrap();
    }
    let state = Arc::new(Mutex::new(State {
        filecheck: CLEAN.into(),
        ..State::default()
    }));
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::method("POST"))
        .respond_with(Server(state.clone()))
        .mount(&server)
        .await;
    Fixture {
        _dir: dir,
        ix,
        log,
        server,
        state,
    }
}

impl Fixture {
    fn identity(&self) -> LiveIdentity {
        let uri = self.server.uri();
        LiveIdentity {
            account_id: "0123456789ab".into(),
            cluster_num: "003".into(),
            hguid: HGUID.into(),
            nqhost: "host_2026_12_11".into(),
            auth_token: String::new(),
            client_token: None,
            license: None,
            endpoints: LiveEndpoints {
                b2_session_url: uri.clone(),
                ca_base_url: uri.clone(),
                b2_api_url: uri,
                cluster_hosts: true,
            },
            host_public_key_pem: None,
            ibs_code: None,
        }
    }

    async fn publish(&self, now: i64) -> PublishReport {
        let at: DateTime<Utc> = DateTime::from_timestamp(now, 0).unwrap();
        publish_pass(
            &self.ix,
            self.identity(),
            &keys().public_key,
            &self.log,
            false,
            at,
        )
        .await
        .unwrap()
    }

    fn paths(&self) -> Vec<String> {
        self.state
            .lock()
            .unwrap()
            .requests
            .iter()
            .map(|(p, _)| p.trim_start_matches("/api/").to_string())
            .collect()
    }

    fn clear(&self) {
        self.state.lock().unwrap().requests.clear();
    }

    /// The comb the pass sent (the last `upload_bzcomb`), opened: `(comb length, bz_done)`.
    fn sent_comb(&self) -> Option<(usize, Vec<u8>)> {
        let s = self.state.lock().unwrap();
        let (_, body) = s
            .requests
            .iter()
            .rev()
            .find(|(p, _)| p == "/api/upload_bzcomb")?;
        let comb = comb_in(body)?;
        let (day, done) = catalog::open_comb(comb, &keys().private_key).unwrap();
        assert_eq!(day, DAY);
        Some((comb.len(), done))
    }

    /// The `lastbackup` field of each `sync_host_info` sent, in order.
    fn lastbackups(&self) -> Vec<String> {
        let s = self.state.lock().unwrap();
        s.requests
            .iter()
            .filter(|(p, _)| p == "/api/sync_host_info")
            .map(|(_, body)| {
                let text = String::from_utf8_lossy(body);
                let key = "name=\"lastbackup\"\r\n\r\n";
                let at = text.find(key).unwrap() + key.len();
                text[at..].split("\r\n").next().unwrap().to_string()
            })
            .collect()
    }

    fn local_log(&self) -> Vec<u8> {
        std::fs::read(self.log.join(format!("bz_done_{DAY}_0.dat"))).unwrap()
    }
}

fn has_bloat(log: &[u8]) -> bool {
    log.split(|b| *b == b'\n').any(|l| l.first() == Some(&b'#'))
}

const T0: i64 = 1_796_947_548; // 2026-12-11 00:05:48 UTC

// ---------------------------------------------------------------------------------------------
// R25
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_comb_smaller_than_the_one_the_server_holds_gets_bloat_lines_first() {
    let f = fixture(3).await;
    // The first comb, to learn how big one is.
    f.publish(T0).await;
    let (first_len, _) = f.sent_comb().unwrap();
    let first_log = f.local_log();
    assert!(!has_bloat(&first_log));

    // The server holds a larger comb for that day than the log now makes (a rebuild after an
    // inherit or a restored snapshot): a new line comes, the comb must still not be smaller.
    f.state.lock().unwrap().held = first_len as u64 + 400;
    f.ix.log_done(DAY, &[line(4)]).unwrap();
    f.clear();
    let r = f.publish(T0 + 7200).await;
    assert_eq!(r.error, None);
    let (len, done) = f.sent_comb().expect("a comb was sent");
    assert!(
        len as u64 >= first_len as u64 + 400,
        "{len} must not be below what the server holds"
    );
    let text = String::from_utf8(done.clone()).unwrap();
    let bloat: Vec<&str> = text.lines().filter(|l| l.starts_with('#')).collect();
    assert!(!bloat.is_empty(), "bloat lines were added");
    assert!(bloat.len() <= MAX_BLOAT_ITERATIONS);
    assert!(bloat
        .iter()
        .all(|l| l.split('\t').count() == 14 && l.contains("zzz_bloat_yyy")));
    // As the official client does, the bloat is in the local file too, after the lines that
    // were there and exactly what was sent.
    assert_eq!(f.local_log(), done);
    assert!(text.starts_with(std::str::from_utf8(&first_log).unwrap()));
    // Nothing has changed since: the next pass sends no comb.
    f.clear();
    f.publish(T0 + 14_400).await;
    assert!(!f.paths().contains(&"upload_bzcomb".to_string()));
}

#[tokio::test]
async fn a_comb_that_stays_smaller_after_fifty_bloat_lines_is_an_error_and_is_not_sent() {
    let f = fixture(2).await;
    f.state.lock().unwrap().held = 50_000_000; // no 50 lines of ~100 bytes reach it
    let r = f.publish(T0).await;
    let err = r.error.expect("the pass reports the failure");
    assert!(
        err.contains("still smaller") && err.contains("50 bloat lines"),
        "{err}"
    );
    assert!(
        !f.paths().contains(&"upload_bzcomb".to_string()),
        "nothing smaller was sent"
    );
    assert!(
        !has_bloat(&f.local_log()),
        "no bloat line was written for a comb never sent"
    );
}

#[tokio::test]
async fn a_failed_inventory_stops_the_comb_rather_than_risk_a_smaller_one() {
    // The sizes the server holds are the floor of the new comb: without them nothing is sent.
    let f = fixture(2).await;
    f.state.lock().unwrap().inventory_down = true;
    let r = f.publish(T0).await;
    assert!(r.error.is_some_and(|e| e.contains("bz_comb_inventory")));
    assert!(!f.paths().contains(&"upload_bzcomb".to_string()));
    // Back up: the same pass sends it.
    f.state.lock().unwrap().inventory_down = false;
    let r = f.publish(T0 + 60).await;
    assert_eq!(r.error, None);
    assert!(f.paths().contains(&"upload_bzcomb".to_string()));
}

// ---------------------------------------------------------------------------------------------
// R22
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_non_clean_file_check_is_logged_and_nothing_is_done() {
    let f = fixture(3).await;
    f.state.lock().unwrap().filecheck = format!(
        "<filecheckresponse>\n<metainfo bypass=\"false\" hguid=\"{HGUID}\" file_check_is_clean=\"false\" safety_frozen=\"not_frozen\" />\n\
         <verify_failed filename=\"bz_done_{DAY}_1.bzff\" reason=\"wrong_size_bz_comb_3424\" />\n\
         <remove_from_all_bzdone bzfileid_short=\"{:016x}\" backupdatetime=\"{DAY}120000\"/>\n\
         </filecheckresponse>",
        1
    );
    let r = f.publish(T0).await;
    assert_eq!(r.error, None, "a non-clean reply is not a failed pass");
    assert_eq!(r.filecheck_clean, Some(false));
    let note = r.filecheck_note.expect("logged");
    assert!(
        note.contains("wrong_size_bz_comb_3424") && note.contains("remove_from_all_bzdone"),
        "{note}"
    );
    // The instruction was not applied: the log still holds every line, the one it named too.
    let log = String::from_utf8(f.local_log()).unwrap();
    assert_eq!(log.lines().count(), 3);
    assert!(log.contains(&format!("\t{:016x}\t", 1)));
    // And nothing was done in answer: no retransmission, no download, only the closing sync.
    let paths = f.paths();
    assert_eq!(paths.iter().filter(|p| *p == "upload_bzcomb").count(), 1);
    assert_eq!(paths.last().unwrap(), "sync_host_info");
    assert!(
        paths
            .iter()
            .all(|p| !p.contains("heal") && !p.contains("download")),
        "{paths:?}"
    );
    // The next pass, with nothing new, does nothing either (the same reply never loops).
    f.clear();
    let r2 = f.publish(T0 + 60).await;
    assert_eq!(r2.error, None);
    assert!(!f.paths().contains(&"upload_bzcomb".to_string()));
}

// ---------------------------------------------------------------------------------------------
// R24
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn a_completed_pass_that_uploaded_nothing_moves_lastbackup_in_the_next_sync() {
    let f = fixture(2).await;
    f.ix.record_complete_pass(T0).unwrap();
    f.publish(T0).await; // the first publication: a comb, and the pass's time
    assert_eq!(
        f.lastbackups().first().map(String::as_str),
        Some((T0 * 1000).to_string().as_str())
    );

    // The same completed pass is not reported twice, and with nothing new nothing is sent.
    f.clear();
    f.publish(T0 + 30).await;
    assert!(f.paths().is_empty(), "{:?}", f.paths());

    // A later pass uploaded nothing and no day changed, but it completed: the server hears of it.
    f.ix.record_complete_pass(T0 + 90).unwrap();
    f.clear();
    let r = f.publish(T0 + 90).await;
    assert_eq!(r.error, None);
    assert_eq!(f.lastbackups(), vec![((T0 + 90) * 1000).to_string()]);
    let paths = f.paths();
    assert!(
        paths.contains(&"host_testimony".to_string())
            && !paths.contains(&"upload_bzcomb".to_string()),
        "{paths:?}"
    );
}
