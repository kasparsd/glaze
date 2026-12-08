//! End-to-end engine tests on a real filesystem with a fake pod that validates every batch.

use bzengine::excludes::Excludes;
use bzengine::index::{FileState, Index};
use bzengine::scan::{scan, scan_paths};
use bzengine::upload::{commit_batch, reject_batch, restore_file, UploadJob, UploadOptions};
use bzkit::crypto::{self, KeyPair};
use bzkit::livewire;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

const HGUID: &str = "0123456789abcdef01234567";
const CVT: &str = "c000_v0001418_t0012";

fn keys() -> &'static KeyPair {
    static K: OnceLock<KeyPair> = OnceLock::new();
    K.get_or_init(|| crypto::generate_rsa_keypair(2048).unwrap())
}

/// Small chunks + a small budget so a few KB of files exercise multi-chunk, multi-batch paths.
fn opts() -> UploadOptions {
    let chunk = 1024;
    UploadOptions {
        chunk_plaintext: chunk,
        max_batch_bytes: bzkit::pack::batch_wire_len([bzkit::pack::chunk_wire_len(chunk); 3]),
    }
}

struct Tree {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

fn tree() -> Tree {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("data");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
    std::fs::write(root.join("small.txt"), b"hello world").unwrap();
    std::fs::write(root.join("empty.bin"), b"").unwrap();
    let large: Vec<u8> = (0..3500u32).map(|i| (i * 7 % 251) as u8).collect(); // 4 chunks of 1024
    std::fs::write(root.join("sub/large.bin"), large).unwrap();
    std::fs::write(root.join("sub/notes.md"), b"# notes").unwrap();
    std::fs::write(root.join("node_modules/pkg/index.js"), b"excluded").unwrap();
    Tree { _dir: dir, root }
}

fn excludes() -> Excludes {
    Excludes::with_defaults(&[], &[]).unwrap()
}

fn key(p: &Path) -> String {
    p.to_str().unwrap().to_string()
}

/// A fake pod: validates each batch like the real one and stores chunks by fileId.
#[derive(Default)]
struct Pod {
    store: HashMap<u64, Vec<u8>>,
    batches: usize,
}

impl Pod {
    fn accept(&mut self, body: &[u8]) {
        let dec = livewire::decode_bzmany2(body).expect("pod: decodable batch");
        assert!(dec.index_sha1_valid);
        for (pos, e) in dec.entries.iter().enumerate() {
            assert!(livewire::verify_bzff_trailer(&e.chunk));
            let c = livewire::decode_bzff_chunk(&e.chunk).unwrap();
            assert!(
                livewire::payload_is_terminated(&c.payload),
                "pod: payload must end in 0x71"
            );
            assert_eq!(e.content_sha1, livewire::sha1(&e.chunk).to_vec());
            assert_eq!(
                livewire::decode_bzff_chunk(&e.chunk).unwrap().type_digit,
                u8::from(pos != 0)
            );
            assert!(
                self.store.insert(e.file_id, e.chunk.clone()).is_none(),
                "fileIds never reused"
            );
        }
        self.batches += 1;
    }
}

/// Run one full upload pass; `refuse` decides per batch whether the pod rejects it.
fn upload_pass(ix: &Index, pod: &mut Pod, refuse: impl Fn(usize) -> bool) -> (usize, usize) {
    let Some(mut job) = UploadJob::plan(ix, HGUID, &keys().public_key, &opts()).unwrap() else {
        return (0, 0);
    };
    let mut failed = HashSet::new();
    let (mut ok, mut bad) = (0, 0);
    for b in 0..job.batch_count() {
        let sealed = job.seal(b, &failed).unwrap();
        if sealed.is_empty() {
            continue;
        }
        let fguid = livewire::fguid(HGUID, 0, CVT, chrono::Utc::now()).unwrap();
        let body = livewire::encode_bzmany2(&fguid, &sealed.entries).unwrap();
        assert_eq!(body.len(), sealed.wire_len());
        assert!(body.len() <= opts().max_batch_bytes);
        if refuse(b) {
            failed.extend(reject_batch(ix, &sealed, "interrupted").unwrap());
            bad += 1;
        } else {
            pod.accept(&body);
            commit_batch(ix, &sealed, &fguid, CVT, &failed).unwrap();
            ok += 1;
        }
    }
    (ok, bad)
}

#[test]
fn native_upload_batches_fit_the_bound_for_incompressible_slices() {
    let t = tree();
    let ix = Index::open_in_memory().unwrap();
    let chunk = bzkit::pack::CHUNK_PLAINTEXT_DEFAULT;
    let mut random = 0x8946_e572u32;
    let data: Vec<u8> = (0..2 * chunk)
        .map(|_| {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            random as u8
        })
        .collect();
    let path = t.root.join("incompressible.bin");
    std::fs::write(&path, data).unwrap();
    scan_paths(&ix, &[path], &excludes()).unwrap();

    let native_bound = bzkit::native::chunk_wire_len_bound(chunk).unwrap();
    let max_batch_bytes = bzkit::pack::batch_wire_len([native_bound]);
    let opts = UploadOptions {
        chunk_plaintext: chunk,
        max_batch_bytes,
    };
    let preview = bzengine::upload::preview_backblaze(&ix, &opts).unwrap();
    assert_eq!((preview.files, preview.chunks, preview.batches), (1, 2, 2));
    assert_eq!(preview.wire_bytes, 2 * max_batch_bytes as u64);

    let mut job = UploadJob::plan_backblaze(&ix, HGUID, &keys().public_key, &opts)
        .unwrap()
        .unwrap();
    let fguid = livewire::fguid(HGUID, 0, CVT, chrono::Utc::now()).unwrap();
    let mut pod = Pod::default();
    let mut version_tag = None;
    let mut previous_key_and_iv: Option<Vec<u8>> = None;
    for batch in 0..job.batch_count() {
        let sealed = job.seal(batch, &HashSet::new()).unwrap();
        let tag = &sealed.records[0].sealed_key;
        if let Some(first) = &version_tag {
            assert_eq!(tag, first);
        } else {
            version_tag = Some(tag.clone());
        }
        assert_eq!(tag.len(), 16);
        let decoded = livewire::decode_bzff_chunk(&sealed.entries[0].chunk).unwrap();
        let key_and_iv = keys()
            .private_key
            .decrypt(rsa::Pkcs1v15Encrypt, &decoded.payload[..256])
            .unwrap();
        assert_eq!(key_and_iv.len(), 32);
        if let Some(previous) = &previous_key_and_iv {
            assert_eq!(key_and_iv[..16], previous[..16]);
            assert_ne!(key_and_iv[16..], previous[16..]);
        }
        previous_key_and_iv = Some(key_and_iv);
        let body = livewire::encode_bzmany2(&fguid, &sealed.entries).unwrap();
        assert_eq!(body.len(), sealed.wire_len());
        assert!(body.len() <= max_batch_bytes);
        assert!(body.len() > bzkit::pack::batch_wire_len([bzkit::pack::chunk_wire_len(chunk)]));
        pod.accept(&body);
        commit_batch(&ix, &sealed, &fguid, CVT, &HashSet::new()).unwrap();
    }
    assert_eq!(ix.counts().unwrap().uploaded, 1);
}

/// Upload every pending file the way releases before the official envelope did: the Glaze
/// payload (`0x7d ‖ IV ‖ AES-CBC(data)`), with the file key sealed with RSA-OAEP into the index.
/// Nothing writes this any more; it stands in for chunks already stored by an older client.
fn legacy_upload_pass(ix: &Index, pod: &mut Pod) {
    const TS: &str = "20261207225836";
    for (path, stat) in ix.pending().unwrap() {
        let data = std::fs::read(&path).unwrap();
        let fek = crypto::random_aes128_key();
        let sealed_key = crypto::seal_fek(&fek, &keys().public_key).unwrap();
        let sizes = [data.len() as u64];
        let n = bzkit::pack::plan_upload(&sizes, 0, 1024, usize::MAX >> 40)
            .unwrap()
            .iter()
            .map(|b| b.chunks.len() as u64)
            .sum();
        let first = ix.allocate_file_ids(n).unwrap();
        let plan = bzkit::pack::plan_upload(&sizes, first, 1024, usize::MAX >> 40).unwrap();
        for (pos, spec) in plan.iter().flat_map(|b| &b.chunks).enumerate() {
            let end = spec.offset as usize + spec.len;
            let plain = &data[spec.offset as usize..end];
            let e = bzkit::pack::seal_chunk(spec, plain, &fek, pos.min(1), HGUID, TS).unwrap();
            pod.store.insert(spec.file_id, e.chunk.clone());
            ix.record_chunk(&bzengine::index::ChunkRecord {
                file_id: spec.file_id,
                path: path.clone(),
                chunk_index: spec.chunk_index,
                offset: spec.offset,
                len: spec.len,
                sealed_key: sealed_key.clone(),
                content_sha1: e.content_sha1,
                batch_fguid: "legacy".into(),
                cvt: CVT.into(),
                uploaded_at: 1,
            })
            .unwrap();
        }
        let sha1 = livewire::sha1(&data);
        ix.mark_uploaded(&path, &stat, &sha1, &sealed_key).unwrap();
    }
}

#[test]
fn self_hosted_upload_writes_the_official_envelope() {
    let t = tree();
    let ix = Index::open_in_memory().unwrap();
    scan(&ix, std::slice::from_ref(&t.root), &excludes()).unwrap();
    let mut pod = Pod::default();
    upload_pass(&ix, &mut pod, |_| false);

    // Chunking and fileIds are unchanged: one fresh id per chunk, never shared.
    assert_eq!(pod.store.len(), 1 + 1 + 4 + 1);

    for f in ["small.txt", "empty.bin", "sub/large.bin", "sub/notes.md"] {
        let p = t.root.join(f);
        let chunks = ix.latest_version(&key(&p)).unwrap();
        // The version is an opaque 16-byte tag: the key is in the chunks, not in the index.
        assert_eq!(chunks[0].sealed_key.len(), 16, "{f}");
        let mut plain = Vec::new();
        for c in &chunks {
            let bytes = &pod.store[&c.file_id];
            let decoded = livewire::decode_bzff_chunk(bytes).unwrap();
            // sealed_FEK(256) ‖ AES-128-CBC(zlib(data)) ‖ q
            assert!(livewire::payload_is_terminated(&decoded.payload));
            assert_eq!((decoded.payload.len() - 257) % 16, 0);
            let key_and_iv = keys()
                .private_key
                .decrypt(rsa::Pkcs1v15Encrypt, &decoded.payload[..256])
                .unwrap();
            assert_eq!(key_and_iv.len(), 32);
            let compressed = crypto::aes_decrypt(
                &decoded.payload[256..decoded.payload.len() - 1],
                &key_and_iv[..16],
                &key_and_iv[16..],
            )
            .unwrap();
            let mut inner = Vec::new();
            flate2::read::ZlibDecoder::new(compressed.as_slice())
                .read_to_end(&mut inner)
                .unwrap();
            assert_eq!(inner.len(), c.len);
            plain.extend(inner);
        }
        assert_eq!(plain, std::fs::read(&p).unwrap(), "{f}");
        assert_eq!(restore(&ix, &pod, &p), plain, "{f}");
    }
    let c = ix.counts().unwrap();
    assert_eq!((c.uploaded, c.pending), (4, 0));
}

#[test]
fn old_glaze_payload_versions_still_restore_next_to_new_ones() {
    let t = tree();
    let ix = Index::open_in_memory().unwrap();
    scan(&ix, std::slice::from_ref(&t.root), &excludes()).unwrap();
    let mut pod = Pod::default();
    legacy_upload_pass(&ix, &mut pod);
    assert_eq!(ix.counts().unwrap().uploaded, 4);
    let large = t.root.join("sub/large.bin");
    let old = ix.latest_version(&key(&large)).unwrap();
    assert_eq!(old[0].sealed_key.len(), 256);
    for f in ["small.txt", "empty.bin", "sub/large.bin", "sub/notes.md"] {
        let p = t.root.join(f);
        assert_eq!(restore(&ix, &pod, &p), std::fs::read(&p).unwrap(), "{f}");
    }

    // A changed file uploads in the new envelope, and the old version is still listed and
    // restorable beside it, by its own version key.
    std::fs::write(t.root.join("small.txt"), b"hello again, world").unwrap();
    scan(&ix, std::slice::from_ref(&t.root), &excludes()).unwrap();
    upload_pass(&ix, &mut pod, |_| false);
    let small = key(&t.root.join("small.txt"));
    assert_eq!(
        restore(&ix, &pod, &t.root.join("small.txt")),
        b"hello again, world"
    );
    let versions = ix.versions(&small).unwrap();
    assert_eq!(versions.len(), 2);
    let (new, older) = (&versions[0], &versions[1]);
    assert_eq!(new.key.len(), 16);
    assert_eq!(older.key.len(), 256);
    let mut out = Vec::new();
    bzengine::upload::restore_file_version(
        &ix,
        &small,
        older,
        &[keys().private_key.clone()],
        |c| Ok(pod.store[&c.file_id].clone()),
        &mut out,
    )
    .unwrap();
    assert_eq!(out, b"hello world");
    // The untouched files keep their legacy versions and still restore.
    assert_eq!(
        ix.latest_version(&key(&large)).unwrap(),
        old,
        "unchanged files aren't re-uploaded"
    );
}

#[test]
fn a_fresh_machine_restores_a_new_envelope_file_from_the_catalog() {
    use bzengine::catalog;
    use bzengine::drives::DriveCache;
    let t = tree();
    let ix = Index::open_in_memory().unwrap();
    scan(&ix, std::slice::from_ref(&t.root), &excludes()).unwrap();
    let mut pod = Pod::default();
    upload_pass(&ix, &mut pod, |_| false);
    assert!(
        ix.catalog_pending().unwrap(),
        "new-envelope files are catalogued"
    );

    // Publish: one sealed segment per drive; the key to the files is not in it.
    let catalog_key = crypto::random_bytes(32);
    let segments = catalog::build(&ix, &mut DriveCache::default()).unwrap();
    assert_eq!(segments.len(), 1);
    assert_eq!(segments[0].files.len(), 4);
    let blob = catalog::seal(&catalog_key, HGUID, &segments[0]).unwrap();

    // A machine with the account private key and the server's chunks, and nothing else.
    let fresh = Index::open_in_memory().unwrap();
    let seg = catalog::open(&catalog_key, HGUID, &segments[0].drive.id, &blob).unwrap();
    assert_eq!(catalog::import(&fresh, &seg).unwrap(), 4);
    for f in ["small.txt", "empty.bin", "sub/large.bin", "sub/notes.md"] {
        let p = t.root.join(f);
        assert_eq!(restore(&fresh, &pod, &p), std::fs::read(&p).unwrap(), "{f}");
    }
    // Recovered rows are plain self-hosted rows: a later upload takes fresh fileIds.
    assert!(fresh.allocate_file_ids(1).unwrap() > ix.max_chunk_file_id().unwrap().unwrap());
}

#[test]
fn native_upload_requeues_an_unchanged_legacy_version_once() {
    let t = tree();
    let ix = Index::open_in_memory().unwrap();
    let path = t.root.join("small.txt");
    scan_paths(&ix, std::slice::from_ref(&path), &excludes()).unwrap();

    let mut pod = Pod::default();
    legacy_upload_pass(&ix, &mut pod);
    let stored_path = key(&path);
    let old = ix.latest_version(&stored_path).unwrap();
    assert_eq!(old[0].sealed_key.len(), 256);
    assert_eq!(restore(&ix, &pod, &path), b"hello world");
    let next_file_id = ix.next_file_id().unwrap();
    let opts = UploadOptions::default();
    assert_eq!(bzengine::upload::preview(&ix, &opts).unwrap().files, 0);
    assert_eq!(
        bzengine::upload::preview_backblaze(&ix, &opts)
            .unwrap()
            .files,
        1
    );
    assert_eq!(ix.latest_version(&stored_path).unwrap(), old);
    assert_eq!(ix.next_file_id().unwrap(), next_file_id);

    let mut job = UploadJob::plan_backblaze(&ix, HGUID, &keys().public_key, &opts)
        .unwrap()
        .unwrap();
    let fguid = livewire::fguid(HGUID, 0, CVT, chrono::Utc::now()).unwrap();
    let sealed = job.seal(0, &HashSet::new()).unwrap();
    pod.accept(&livewire::encode_bzmany2(&fguid, &sealed.entries).unwrap());
    commit_batch(&ix, &sealed, &fguid, CVT, &HashSet::new()).unwrap();

    assert_eq!(ix.counts_backblaze().unwrap().uploaded, 1);
    assert_eq!(ix.counts_backblaze().unwrap().chunks, 2);
    assert_eq!(
        bzengine::upload::preview_backblaze(&ix, &opts)
            .unwrap()
            .files,
        0
    );
    assert!(
        UploadJob::plan_backblaze(&ix, HGUID, &keys().public_key, &opts)
            .unwrap()
            .is_none()
    );
}

fn native_upload_pass(ix: &Index, opts: &UploadOptions) -> Vec<u64> {
    let mut job = UploadJob::plan_backblaze(ix, HGUID, &keys().public_key, opts)
        .unwrap()
        .unwrap();
    let fguid = livewire::fguid(HGUID, 0, CVT, chrono::Utc::now()).unwrap();
    let mut ids = Vec::new();
    for batch in 0..job.batch_count() {
        let sealed = job.seal(batch, &HashSet::new()).unwrap();
        ids.extend(sealed.records.iter().map(|r| r.file_id));
        commit_batch(ix, &sealed, &fguid, CVT, &HashSet::new()).unwrap();
    }
    ids
}

#[test]
fn native_versions_of_a_path_reuse_its_file_ids() {
    let t = tree();
    let ix = Index::open_in_memory().unwrap();
    let path = t.root.join("grows.bin");
    let opts = UploadOptions {
        chunk_plaintext: 16,
        ..UploadOptions::default()
    };
    std::fs::write(&path, [1u8; 20]).unwrap();
    scan_paths(&ix, std::slice::from_ref(&path), &excludes()).unwrap();
    let first = native_upload_pass(&ix, &opts);
    assert_eq!(first.len(), 2);

    std::fs::write(&path, [2u8; 40]).unwrap();
    let later = SystemTime::now() + Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(later)
        .unwrap();
    scan_paths(&ix, std::slice::from_ref(&path), &excludes()).unwrap();
    let second = native_upload_pass(&ix, &opts);
    assert_eq!(second.len(), 3);
    assert_eq!(second[..2], first[..], "the same path keeps its fileIds");
    assert!(!first.contains(&second[2]));
    assert_eq!(ix.counts_backblaze().unwrap().uploaded, 1);
    assert_eq!(ix.latest_version(&key(&path)).unwrap().len(), 3);
}

fn restore(ix: &Index, pod: &Pod, path: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    restore_file(
        ix,
        &key(path),
        &[keys().private_key.clone()],
        |c| Ok(pod.store[&c.file_id].clone()),
        &mut out,
    )
    .unwrap();
    out
}

#[test]
fn scan_upload_restore_rescan_touch_modify() {
    let t = tree();
    let ix = Index::open_in_memory().unwrap();

    let r = scan(&ix, std::slice::from_ref(&t.root), &excludes()).unwrap();
    assert_eq!((r.seen, r.queued, r.clean), (4, 4, 0), "{r:?}");
    assert_eq!(r.excluded, 1, "node_modules pruned as one directory");

    let mut pod = Pod::default();
    let (ok, bad) = upload_pass(&ix, &mut pod, |_| false);
    assert!(ok >= 2, "multi-batch: {ok}");
    assert_eq!(bad, 0);
    let c = ix.counts().unwrap();
    assert_eq!((c.uploaded, c.pending, c.chunks), (4, 0, 1 + 1 + 4 + 1));

    // Every file restores byte-for-byte from the pod's chunks + the sealed keys.
    for f in ["small.txt", "empty.bin", "sub/large.bin", "sub/notes.md"] {
        let p = t.root.join(f);
        assert_eq!(restore(&ix, &pod, &p), std::fs::read(&p).unwrap(), "{f}");
    }

    // Rescan: zero work.
    let r = scan(&ix, std::slice::from_ref(&t.root), &excludes()).unwrap();
    assert_eq!((r.seen, r.clean, r.queued, r.touched), (4, 4, 0, 0));
    assert_eq!(upload_pass(&ix, &mut pod, |_| false), (0, 0));

    // Touch without changing content: refreshed, not re-uploaded.
    let large = t.root.join("sub/large.bin");
    let f = std::fs::File::options().write(true).open(&large).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
    drop(f);
    let r = scan(&ix, std::slice::from_ref(&t.root), &excludes()).unwrap();
    assert_eq!((r.touched, r.queued), (1, 0));

    // Real modification: new version uploaded, restore returns the new bytes.
    std::fs::write(t.root.join("small.txt"), b"hello again, world").unwrap();
    let r = scan(&ix, std::slice::from_ref(&t.root), &excludes()).unwrap();
    assert_eq!(r.queued, 1);
    let before = pod.store.len();
    upload_pass(&ix, &mut pod, |_| false);
    assert_eq!(pod.store.len(), before + 1);
    assert_eq!(
        restore(&ix, &pod, &t.root.join("small.txt")),
        b"hello again, world"
    );
}

#[test]
fn rejected_batches_never_mark_files_uploaded() {
    let t = tree();
    let ix = Index::open_in_memory().unwrap();
    scan(&ix, std::slice::from_ref(&t.root), &excludes()).unwrap();
    let mut pod = Pod::default();
    // Accept the first batch (small files + first chunks of sub/large.bin) and refuse the
    // second batch (remaining chunks of sub/large.bin). Files completed in batch 0 are marked
    // uploaded, while sub/large.bin is marked rejected with no completed version despite having
    // partial chunks stored from batch 0.
    let (ok, bad) = upload_pass(&ix, &mut pod, |b| b == 1);
    assert_eq!(bad, 1);
    assert!(ok >= 1);
    let c = ix.counts().unwrap();
    assert!(c.rejected >= 1);
    assert_eq!(c.uploaded + c.rejected, 4);
    for (p, _) in ix.rejected(10).unwrap() {
        assert_eq!(ix.get(&p).unwrap().unwrap().state, FileState::Rejected);
        assert!(
            ix.latest_version(&p).unwrap().is_empty(),
            "{p} has no completed version"
        );
    }
    // Rejected files are retried on the next pass and succeed when the pod accepts.
    upload_pass(&ix, &mut pod, |_| false);
    assert_eq!(ix.counts().unwrap().uploaded, 4);
    let large = t.root.join("sub/large.bin");
    assert_eq!(restore(&ix, &pod, &large), std::fs::read(&large).unwrap());
}

#[test]
fn file_changed_mid_job_is_dropped_not_torn() {
    let t = tree();
    let ix = Index::open_in_memory().unwrap();
    scan(&ix, std::slice::from_ref(&t.root), &excludes()).unwrap();
    let mut job = UploadJob::plan(&ix, HGUID, &keys().public_key, &opts())
        .unwrap()
        .unwrap();
    // Change a file after planning.
    let large = t.root.join("sub/large.bin");
    std::fs::write(&large, vec![1u8; 3500]).unwrap();
    let f = std::fs::File::options().write(true).open(&large).unwrap();
    f.set_modified(SystemTime::now() + Duration::from_secs(5))
        .unwrap();
    drop(f);

    let mut changed = Vec::new();
    let mut pod = Pod::default();
    for b in 0..job.batch_count() {
        let sealed = job.seal(b, &HashSet::new()).unwrap();
        changed.extend(sealed.changed.clone());
        assert!(
            sealed.records.iter().all(|r| r.path != key(&large)),
            "no chunk of the changed file is sealed"
        );
        if !sealed.is_empty() {
            let fguid = livewire::fguid(HGUID, 0, CVT, chrono::Utc::now()).unwrap();
            pod.accept(&livewire::encode_bzmany2(&fguid, &sealed.entries).unwrap());
            commit_batch(&ix, &sealed, &fguid, CVT, &HashSet::new()).unwrap();
        }
    }
    assert_eq!(changed, vec![key(&large)]);
    assert_eq!(
        ix.get(&key(&large)).unwrap().unwrap().state,
        FileState::Pending
    );
    assert_eq!(ix.counts().unwrap().uploaded, 3);
}

#[test]
fn upload_orders_smallest_first_with_drive_leads() {
    let t = tree();
    let ix = Index::open_in_memory().unwrap();
    scan(&ix, std::slice::from_ref(&t.root), &excludes()).unwrap();

    // Initial pass orders smallest-first (every drive's smallest file is promoted first, then the
    // rest by (size ASC, path ASC)): empty.bin (0) → sub/notes.md (7) → small.txt (11) → sub/large.bin (3500).
    let job = UploadJob::plan(&ix, HGUID, &keys().public_key, &opts())
        .unwrap()
        .unwrap();
    let ordered: Vec<_> = job
        .files()
        .iter()
        .map(|f| {
            Path::new(&f.path)
                .strip_prefix(&t.root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/")
        })
        .collect();
    assert_eq!(
        ordered,
        vec!["empty.bin", "sub/notes.md", "small.txt", "sub/large.bin"]
    );

    // Refuse the last batch (which holds the final chunk of sub/large.bin), after earlier batches
    // committed the small files and the first chunks of sub/large.bin.
    let mut pod = Pod::default();
    let last_batch = job.batch_count() - 1;
    let (ok, bad) = upload_pass(&ix, &mut pod, |b| b == last_batch);
    assert!(ok >= 1 && bad == 1);

    // Queue a brand-new small file so both the interrupted multi-chunk file (sub/large.bin) and a
    // new small file (tiny.txt) are pending at the same time.
    let tiny = t.root.join("tiny.txt");
    std::fs::write(&tiny, b"hi").unwrap();
    scan_paths(&ix, std::slice::from_ref(&tiny), &excludes()).unwrap();

    // Every pass restarts pending files at byte 0 with fresh fileIds, so the next pass is purely
    // smallest-first again: no mid-file resumption is claimed or scheduled.
    let next_job = UploadJob::plan(&ix, HGUID, &keys().public_key, &opts())
        .unwrap()
        .unwrap();
    let next_ordered: Vec<_> = next_job
        .files()
        .iter()
        .map(|f| {
            Path::new(&f.path)
                .strip_prefix(&t.root)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/")
        })
        .collect();
    assert_eq!(
        next_ordered,
        vec!["tiny.txt", "sub/large.bin"],
        "new smallest file leads; the interrupted file restarts at byte 0"
    );
}

#[test]
fn scan_paths_handles_watch_events() {
    let t = tree();
    let ix = Index::open_in_memory().unwrap();
    scan(&ix, std::slice::from_ref(&t.root), &excludes()).unwrap();
    let mut pod = Pod::default();
    upload_pass(&ix, &mut pod, |_| false);

    std::fs::write(t.root.join("sub/new.txt"), b"new").unwrap();
    let r = scan_paths(
        &ix,
        &[
            t.root.join("sub/new.txt"),
            t.root.join("node_modules/pkg/index.js"),
            t.root.join("gone.txt"),
        ],
        &excludes(),
    )
    .unwrap();
    assert_eq!((r.queued, r.excluded), (1, 1), "{r:?}");
}

#[test]
fn native_watcher_reports_changes() {
    let t = tree();
    let (tx, rx) = std::sync::mpsc::channel();
    let root = t.root.clone();
    let target = t.root.join("sub/watched.txt");
    std::thread::spawn(move || {
        let _ = bzengine::watch::watch(&[root], Duration::from_millis(200), |paths| {
            Ok(tx.send(paths).is_ok()) // keep watching until the test stops listening
        });
    });
    // Give the OS watcher a moment to arm, then write until a batch naming the target arrives.
    // FSEvents (macOS) may first replay the fixture's own creation events, so earlier batches
    // without the target are expected and skipped.
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let mut seen = Vec::new();
    loop {
        std::thread::sleep(Duration::from_millis(300));
        std::fs::write(&target, b"x").unwrap();
        if let Ok(paths) = rx.recv_timeout(Duration::from_secs(2)) {
            if paths.iter().any(|p| canon(p) == canon(&target)) {
                break;
            }
            seen.extend(paths);
        }
        assert!(
            std::time::Instant::now() < deadline,
            "no watch event for the target within 20s; saw {seen:?}"
        );
    }
}

#[test]
fn scan_records_drive_and_offline_verify_detects_content_and_stat_changes() {
    let tree = tree();
    let index = Index::open_in_memory().unwrap();
    let root = std::slice::from_ref(&tree.root);
    scan(&index, root, &excludes()).unwrap();
    let drive = bzengine::drives::drive_of(&tree.root).unwrap();
    assert!(index
        .drives()
        .unwrap()
        .iter()
        .any(|entry| entry.drive == drive));

    let mut pod = Pod::default();
    upload_pass(&index, &mut pod, |_| false);
    let good = bzengine::verify::verify(&index, root, &excludes(), true).unwrap();
    assert!(good.is_clean());
    assert_eq!(good.verified, 4);
    assert_eq!(good.excluded, 1);

    let file = tree.root.join("small.txt");
    std::fs::write(&file, b"changed").unwrap();
    let changed = bzengine::verify::verify(&index, root, &excludes(), false).unwrap();
    assert_eq!(changed.modified, 1);
    assert!(!changed.is_clean());
    // Simulate an unchanged stat with changed bytes (for example a coarse timestamp).
    let stat = bzengine::index::Stat::of(&file.metadata().unwrap());
    index.refresh_stat(&key(&file), &stat).unwrap();
    assert!(bzengine::verify::verify(&index, root, &excludes(), false)
        .unwrap()
        .is_clean());
    assert_eq!(
        bzengine::verify::verify(&index, root, &excludes(), true)
            .unwrap()
            .modified,
        1
    );
}
