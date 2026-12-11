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

/// Not the system temp directory: on macOS and Windows that is a folder backups always skip.
fn tempdir() -> std::io::Result<tempfile::TempDir> {
    tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR"))
}

const HGUID: &str = "0123456789abcdef01234567";
const CVT: &str = "c000_v0001418_t0012";

fn keys() -> &'static KeyPair {
    static K: OnceLock<KeyPair> = OnceLock::new();
    K.get_or_init(|| crypto::generate_rsa_keypair(2048).unwrap())
}

/// The official tiers scaled down so a few KB of files exercise every one of them: under 100
/// bytes is small (three to a batch, 150 bytes in all), up to 3,000 is medium, and anything
/// larger is split into 1,024-byte parts.
fn opts() -> UploadOptions {
    UploadOptions {
        small_max: 100,
        batch_max_files: 3,
        batch_max_bytes: 150,
        batch_flush_bytes: 150,
        large_min: 3000,
        part_bytes: 1024,
    }
}

struct Tree {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

fn tree() -> Tree {
    let dir = tempdir().unwrap();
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

/// The default rules plus one of the user's own, for `node_modules`.
fn excludes() -> Excludes {
    let globs = ["**/node_modules".into(), "**/node_modules/**".into()];
    Excludes::with_defaults(&globs, &[]).unwrap()
}

/// `root` plus a `/`-separated relative path, spelled with this OS's separator as the scanner
/// records it.
fn native(root: &Path, rel: &str) -> std::path::PathBuf {
    rel.split('/')
        .fold(root.to_path_buf(), |p, part| p.join(part))
}

fn key(p: &Path) -> String {
    p.to_str().unwrap().to_string()
}

/// A fake pod: validates each batch like the real one and stores chunks by fileId plus the
/// chunk header's timestamp, as a self-hosted server does. Chunks stored before that keying sit
/// under an empty timestamp.
#[derive(Default)]
struct Pod {
    store: HashMap<(u64, String), Vec<u8>>,
    batches: usize,
}

impl Pod {
    fn chunk(&self, c: &bzengine::index::ChunkRecord) -> Vec<u8> {
        self.store[&(c.file_id, c.stamp.clone())].clone()
    }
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
            // Official client: 1 when the record plus data was zlib-compressed, 0 when stored.
            assert!(
                matches!(
                    livewire::decode_bzff_chunk(&e.chunk).unwrap().type_digit,
                    0 | 1
                ),
                "chunk {pos}: type digit"
            );
            assert!(
                self.store
                    .insert((e.file_id, c.timestamp.clone()), e.chunk.clone())
                    .is_none(),
                "a fileId repeats only under a new timestamp"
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
        assert!(body.len() <= job.plan_of(b).encoded_len);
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
    let chunk = 62_096;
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
    scan_paths(&ix, std::slice::from_ref(&path), &excludes()).unwrap();

    // The file is large for this sizing, so it goes up in two parts, one per batch.
    let opts = UploadOptions {
        small_max: 1000,
        batch_max_bytes: 1000,
        large_min: chunk as u64,
        part_bytes: chunk,
        ..UploadOptions::default()
    };
    // Each chunk also holds the file's bz_done line before its bytes.
    let max_batch_bytes = bzkit::pack::batch_wire_len([bzkit::native::chunk_wire_len_bound(
        chunk + bzkit::native::RECORD_FIXED_MAX + path.to_str().unwrap().len(),
    )
    .unwrap()]);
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
            pod.store
                .insert((spec.file_id, String::new()), e.chunk.clone());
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
                stamp: String::new(),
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

    // empty, notes and small are whole files; large.bin (3500 bytes) is four parts.
    assert_eq!(pod.store.len(), 1 + 1 + 4 + 1);

    for f in ["small.txt", "empty.bin", "sub/large.bin", "sub/notes.md"] {
        let p = native(&t.root, f);
        let chunks = ix.latest_version(&key(&p)).unwrap();
        // The version is an opaque 16-byte tag: the key is in the chunks, not in the index.
        assert_eq!(chunks[0].sealed_key.len(), 16, "{f}");
        let mut plain: Vec<u8> = Vec::new();
        for c in &chunks {
            let bytes = &pod.chunk(c);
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
            // Type 1 is zlib, type 0 is stored; either way the inner bytes are the file's own
            // bz_done line, a NUL, then the file bytes.
            let mut inner = Vec::new();
            if decoded.type_digit == 1 {
                flate2::read::ZlibDecoder::new(compressed.as_slice())
                    .read_to_end(&mut inner)
                    .unwrap();
            } else {
                inner = compressed;
            }
            let (line, data) = bzkit::native::split_record(&inner).expect("inner record");
            let line = bzkit::bzdone::Line::parse(line.split_once('_').unwrap().1).unwrap();
            assert_eq!(line.fguid.matches('_').count(), 7, "{f}: {}", line.fguid);
            assert_eq!(data.len(), c.len);
            plain.extend_from_slice(data);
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
    let large = native(&t.root, "sub/large.bin");
    let old = ix.latest_version(&key(&large)).unwrap();
    assert_eq!(old[0].sealed_key.len(), 256);
    for f in ["small.txt", "empty.bin", "sub/large.bin", "sub/notes.md"] {
        let p = native(&t.root, f);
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
        |c| Ok(pod.chunk(c)),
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
        let p = native(&t.root, f);
        assert_eq!(restore(&fresh, &pod, &p), std::fs::read(&p).unwrap(), "{f}");
    }
    // A recovered index keeps each whole file's fileId (it seeds the path map from the chunk it
    // recovered), and the recovered chunks carry the timestamp the server keys them by.
    let small = key(&t.root.join("small.txt"));
    let id = ix.latest_version(&small).unwrap()[0].file_id;
    assert_eq!(
        fresh.path_file_ids(&[(small.as_str(), 1)]).unwrap()[0][0],
        id
    );
    assert!(!fresh.latest_version(&small).unwrap()[0].stamp.is_empty());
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

/// One upload pass to a pod that accepts everything. `backblaze` picks the planner; both
/// destinations plan alike.
fn native_upload_pass(
    ix: &Index,
    opts: &UploadOptions,
    backblaze: bool,
    pod: &mut Pod,
) -> Vec<u64> {
    let plan = if backblaze {
        UploadJob::plan_backblaze
    } else {
        UploadJob::plan
    };
    let mut job = plan(ix, HGUID, &keys().public_key, opts).unwrap().unwrap();
    let fguid = livewire::fguid(HGUID, 0, CVT, chrono::Utc::now()).unwrap();
    let mut ids = Vec::new();
    for batch in 0..job.batch_count() {
        let sealed = job.seal(batch, &HashSet::new()).unwrap();
        ids.extend(sealed.records.iter().map(|r| r.file_id));
        pod.accept(&livewire::encode_bzmany2(&fguid, &sealed.entries).unwrap());
        commit_batch(ix, &sealed, &fguid, CVT, &HashSet::new()).unwrap();
    }
    ids
}

fn touch_later(path: &Path, secs: u64) {
    let later = SystemTime::now() + Duration::from_secs(secs);
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(later)
        .unwrap();
}

#[test]
fn versions_of_a_path_reuse_its_file_ids_on_both_destinations() {
    for backblaze in [true, false] {
        let t = tree();
        let ix = Index::open_in_memory().unwrap();
        let mut pod = Pod::default();
        let path = t.root.join("grows.bin");
        // Large from 17 bytes up, in 16-byte parts: 20 bytes is two parts, 40 bytes is three.
        let opts = UploadOptions {
            small_max: 8,
            batch_max_bytes: 8,
            large_min: 16,
            part_bytes: 16,
            ..UploadOptions::default()
        };
        std::fs::write(&path, [1u8; 20]).unwrap();
        scan_paths(&ix, std::slice::from_ref(&path), &excludes()).unwrap();
        let first = native_upload_pass(&ix, &opts, backblaze, &mut pod);
        assert_eq!(first.len(), 2);
        let first_stamp = ix.latest_version(&key(&path)).unwrap()[0].stamp.clone();
        assert_eq!(first_stamp.len(), 14);
        let file_id = ix.path_file_ids(&[(&key(&path), 1)]).unwrap()[0][0];
        assert!(
            !first.contains(&file_id),
            "a large file's header carries part ids"
        );

        std::fs::write(&path, [2u8; 40]).unwrap();
        touch_later(&path, 5);
        scan_paths(&ix, std::slice::from_ref(&path), &excludes()).unwrap();
        let second = native_upload_pass(&ix, &opts, backblaze, &mut pod);
        assert_eq!(second.len(), 3);
        assert_eq!(second[..2], first[..], "the same path keeps its fileIds");
        assert!(!first.contains(&second[2]));
        assert_eq!(
            ix.path_file_ids(&[(&key(&path), 1)]).unwrap()[0][0],
            file_id,
            "and its own fileId"
        );
        let versions = ix.versions(&key(&path)).unwrap();
        assert_eq!(versions.len(), 2);
        let stamps: HashSet<String> = ix
            .chunks_of_version(&key(&path), &versions[1].key)
            .unwrap()
            .iter()
            .chain(&ix.chunks_of_version(&key(&path), &versions[0].key).unwrap())
            .map(|c| c.stamp.clone())
            .collect();
        // Each batch has its own timestamp, so no two chunks of either version share one (here
        // every chunk is a batch of its own: 2 for the first version, 3 for the second).
        assert_eq!(stamps.len(), 5, "each batch has its own timestamp");
        assert_eq!(ix.latest_version(&key(&path)).unwrap().len(), 3);
        // Both versions restore from a store keyed by fileId and timestamp.
        assert_eq!(restore(&ix, &pod, &path), vec![2u8; 40]);
        let mut old = Vec::new();
        bzengine::upload::restore_file_version(
            &ix,
            &key(&path),
            &versions[1],
            &[keys().private_key.clone()],
            |c| Ok(pod.chunk(c)),
            &mut old,
        )
        .unwrap();
        assert_eq!(old, vec![1u8; 20]);
    }
}

#[test]
fn small_medium_and_large_files_are_planned_and_batched_with_the_tier_cutoffs() {
    for backblaze in [true, false] {
        let t = tree();
        let ix = Index::open_in_memory().unwrap();
        let mut pod = Pod::default();
        // 40, 60 and 90 bytes are small; 500 is medium; 3,500 is large (four parts).
        let files = [
            ("a.small", 40usize),
            ("b.small", 60),
            ("c.medium", 500),
            ("d.large", 3500),
            ("e.small", 90),
        ];
        let paths: Vec<PathBuf> = files
            .iter()
            .map(|(name, len)| {
                let p = t.root.join(name);
                let data: Vec<u8> = (0..*len as u32).map(|i| (i * 13 % 251) as u8).collect();
                std::fs::write(&p, data).unwrap();
                p
            })
            .collect();
        scan_paths(&ix, &paths, &excludes()).unwrap();
        let plan = if backblaze {
            UploadJob::plan_backblaze
        } else {
            UploadJob::plan
        };
        let mut job = plan(&ix, HGUID, &keys().public_key, &opts())
            .unwrap()
            .unwrap();
        // The queue is smallest first: 40, 60 (150 bytes would pass with 90, so 90 starts a new
        // batch), 90, 500, then the four parts of the large file.
        let shapes: Vec<Vec<(String, u32, usize)>> = (0..job.batch_count())
            .map(|b| {
                job.plan_of(b)
                    .chunks
                    .iter()
                    .map(|c| {
                        let name = Path::new(&job.files()[c.source].path)
                            .file_name()
                            .unwrap()
                            .to_str()
                            .unwrap()
                            .to_string();
                        (name, c.chunk_index, c.len)
                    })
                    .collect()
            })
            .collect();
        let named = |n: &str, i: u32, l: usize| (n.to_string(), i, l);
        assert_eq!(
            shapes,
            vec![
                vec![named("a.small", 0, 40), named("b.small", 0, 60)],
                vec![named("e.small", 0, 90)],
                vec![named("c.medium", 0, 500)],
                vec![named("d.large", 0, 1024)],
                vec![named("d.large", 1, 1024)],
                vec![named("d.large", 2, 1024)],
                vec![named("d.large", 3, 428)],
            ]
        );
        let fguid = livewire::fguid(HGUID, 0, CVT, chrono::Utc::now()).unwrap();
        let mut ids = Vec::new();
        for b in 0..job.batch_count() {
            let sealed = job.seal(b, &HashSet::new()).unwrap();
            ids.extend(sealed.records.iter().map(|r| r.file_id));
            pod.accept(&livewire::encode_bzmany2(&fguid, &sealed.entries).unwrap());
            commit_batch(&ix, &sealed, &fguid, CVT, &HashSet::new()).unwrap();
        }
        assert_eq!(ids.len(), 8);
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 8, "{ids:?}");
        // Whole files carry the path's fileId (slot 0); a large file's parts carry their own.
        for (name, _) in &files[..3] {
            let key = key(&t.root.join(name));
            let id = ix.latest_version(&key).unwrap()[0].file_id;
            assert_eq!(ix.path_file_ids(&[(&key, 1)]).unwrap()[0][0], id, "{name}");
        }
        let large = key(&t.root.join("d.large"));
        let slots = ix.path_file_ids(&[(&large, 5)]).unwrap();
        let parts: Vec<u64> = ix
            .latest_version(&large)
            .unwrap()
            .iter()
            .map(|c| c.file_id)
            .collect();
        assert_eq!(parts, slots[0][1..]);
        // Each file restores byte-exact, large parts in order.
        for p in &paths {
            assert_eq!(restore(&ix, &pod, p), std::fs::read(p).unwrap());
        }
        let c = if backblaze {
            ix.counts_backblaze().unwrap()
        } else {
            ix.counts().unwrap()
        };
        assert_eq!((c.uploaded, c.pending, c.chunks), (5, 0, 8));
    }
}

fn restore(ix: &Index, pod: &Pod, path: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    restore_file(
        ix,
        &key(path),
        &[keys().private_key.clone()],
        |c| Ok(pod.chunk(c)),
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
        let p = native(&t.root, f);
        assert_eq!(restore(&ix, &pod, &p), std::fs::read(&p).unwrap(), "{f}");
    }

    // Rescan: zero work.
    let r = scan(&ix, std::slice::from_ref(&t.root), &excludes()).unwrap();
    assert_eq!((r.seen, r.clean, r.queued, r.touched), (4, 4, 0, 0));
    assert_eq!(upload_pass(&ix, &mut pod, |_| false), (0, 0));

    // Touch without changing content: refreshed, not re-uploaded.
    let large = native(&t.root, "sub/large.bin");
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
    let large = native(&t.root, "sub/large.bin");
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
    let large = native(&t.root, "sub/large.bin");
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

    // Every pass restarts pending files at byte 0 (on the same fileIds), so the next pass is
    // purely smallest-first again: no mid-file resumption is claimed or scheduled.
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

/// A change made after the watcher is armed but before its loop runs (while the daemon's
/// initial scan is still going) is delivered, not lost.
#[test]
fn armed_watcher_delivers_changes_made_before_run() {
    let t = tree();
    let target = t.root.join("sub/during-scan.txt");
    let armed =
        bzengine::watch::Armed::new(std::slice::from_ref(&t.root), Duration::from_millis(200))
            .unwrap();
    // The "initial scan": one write, with no loop draining events yet.
    std::fs::write(&target, b"written while scanning").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let mut seen = Vec::new();
    let mut found = false;
    armed
        .run(Duration::from_millis(250), |event| {
            if let bzengine::watch::WatchEvent::Changed(paths) = event {
                found = paths.iter().any(|p| canon(p) == canon(&target));
                seen.extend(paths);
            }
            Ok(!found && std::time::Instant::now() < deadline)
        })
        .unwrap();
    assert!(
        found,
        "the write made before run() was never delivered; saw {seen:?}"
    );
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

/// One upload pass that deduplicates like `bzclient` does: the sealing thread reads the index
/// through its own read-only handle. Returns how many batches went to the pod.
fn dedup_pass(ix: &Index, pod: &mut Pod) -> usize {
    let before = pod.batches;
    let Some(mut job) = UploadJob::plan_backblaze(ix, HGUID, &keys().public_key, &opts()).unwrap()
    else {
        return 0;
    };
    let view = Index::open_read_only(&ix.db_path().expect("an on-disk index")).unwrap();
    job.set_dedup(Box::new(move |sha1, size, path| {
        view.find_dedup(sha1, size, path).unwrap()
    }));
    for batch in 0..job.batch_count() {
        let sealed = job.seal(batch, &HashSet::new()).unwrap();
        if !sealed.has_work() {
            continue;
        }
        let fguid = if sealed.is_empty() {
            String::new()
        } else {
            let fguid = livewire::fguid(HGUID, 0, CVT, chrono::Utc::now()).unwrap();
            pod.accept(&livewire::encode_bzmany2(&fguid, &sealed.entries).unwrap());
            fguid
        };
        commit_batch(ix, &sealed, &fguid, CVT, &HashSet::new()).unwrap();
    }
    pod.batches - before
}

#[test]
fn a_copy_a_touched_file_and_a_second_empty_file_upload_nothing_and_restore() {
    let t = tree();
    let db = t.root.parent().unwrap().join("index.db");
    let ix = Index::open(&db).unwrap();
    let mut pod = Pod::default();
    scan(&ix, std::slice::from_ref(&t.root), &excludes()).unwrap();
    assert!(dedup_pass(&ix, &mut pod) > 0);
    let uploaded = pod.store.len();
    let small = t.root.join("small.txt");
    let small_id = ix.file_id_of(&key(&small)).unwrap().unwrap();
    let small_chunk = ix.latest_version(&key(&small)).unwrap()[0].clone();

    // A copy at a new path, a changed mtime, a second empty file.
    let copy = t.root.join("copy.txt");
    std::fs::copy(&small, &copy).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&small)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(7200))
        .unwrap();
    let empty2 = t.root.join("empty2.bin");
    std::fs::write(&empty2, b"").unwrap();
    // The scan sees small.txt's bytes unchanged under a new mtime: it logs `dp-` and sends
    // nothing; the copy and the second empty file are pending.
    let r = scan(&ix, std::slice::from_ref(&t.root), &excludes()).unwrap();
    assert_eq!(r.touched, 1);
    assert_eq!(ix.counts().unwrap().pending, 2);
    assert_eq!(dedup_pass(&ix, &mut pod), 0, "nothing is sent");
    assert_eq!(pod.store.len(), uploaded);
    let c = ix.counts().unwrap();
    assert_eq!(c.pending, 0);

    // The log: `=` lines (CONFIRMED forms): `dp-` keeps the path's fileId and fguid, `d--` has
    // the new path's own fileId and the source's fguid.
    let eq: Vec<bzkit::bzdone::Line> = ix
        .done_lines()
        .unwrap()
        .iter()
        .map(|(_, l)| bzkit::bzdone::Line::parse(l).unwrap())
        .filter(|l| l.action == bzkit::bzdone::Action::Deduplicated)
        .collect();
    assert_eq!(eq.len(), 3, "{eq:#?}");
    let source_fguid = bzengine::bzdone::file_fguid(
        &small_chunk.batch_fguid,
        small_chunk.file_id,
        &small_chunk.stamp,
    );
    let own = eq.iter().find(|l| l.path == key(&small)).unwrap();
    assert_eq!((own.flags.as_str(), own.thread.as_str()), ("dp-", "u--"));
    assert_eq!((own.file_id, &own.fguid), (small_id, &source_fguid));
    let dup = eq.iter().find(|l| l.path == key(&copy)).unwrap();
    assert_eq!(dup.flags, "d--");
    assert_eq!(dup.fguid, source_fguid);
    assert_eq!(dup.file_id, ix.file_id_of(&key(&copy)).unwrap().unwrap());
    assert_ne!(dup.file_id, small_id);
    let empty_line = eq.iter().find(|l| l.path == key(&empty2)).unwrap();
    assert_eq!(empty_line.flags, "d--");
    assert_eq!(empty_line.size, 0);

    // Restore works for every deduplicated path.
    assert_eq!(restore(&ix, &pod, &copy), b"hello world");
    assert_eq!(restore(&ix, &pod, &small), b"hello world");
    assert_eq!(restore(&ix, &pod, &empty2), b"");
    assert_eq!(
        ix.latest_version(&key(&copy)).unwrap()[0].file_id,
        small_chunk.file_id
    );
    // The original changing later leaves the copy's version intact.
    std::fs::write(&small, b"changed!").unwrap();
    scan(&ix, std::slice::from_ref(&t.root), &excludes()).unwrap();
    assert!(dedup_pass(&ix, &mut pod) > 0);
    assert_eq!(restore(&ix, &pod, &small), b"changed!");
    assert_eq!(restore(&ix, &pod, &copy), b"hello world");
}
