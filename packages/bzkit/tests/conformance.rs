//! Shared conformance vectors (`conformance/vectors/*.json`, generated from the canonical
//! TypeScript codec): the Rust implementation must reproduce every vector byte-for-byte.

use bzkit::bzdone::{self, Action, ChunkInfo, Line};
use bzkit::{bzftp, livewire};
use chrono::{TimeZone, Utc};
use serde_json::Value;
use std::path::PathBuf;

/// The `bzmany2-*` vectors (the batch codec). Other families have their own test below.
fn vectors() -> Vec<(String, Value)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../conformance/vectors");
    let mut out: Vec<(String, Value)> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension().is_some_and(|x| x == "json")
                && p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("bzmany2-"))
        })
        .map(|p| {
            (
                p.display().to_string(),
                serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap(),
            )
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(!out.is_empty(), "no vectors in {}", dir.display());
    out
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str()
        .unwrap_or_else(|| panic!("missing string {k}"))
}

#[test]
fn rust_reproduces_every_conformance_vector() {
    for (file, v) in vectors() {
        let i = &v["inputs"];
        let hguid = s(i, "hguid");
        let when = Utc
            .timestamp_opt(i["fguid_unix_seconds"].as_i64().unwrap(), 0)
            .unwrap();
        let fguid = livewire::fguid(hguid, 0, s(i, "cvt"), when).unwrap();
        assert_eq!(fguid, s(&v["expected"], "fguid"), "{file}: fguid");

        let entries: Vec<_> = i["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                let type_digit = u8::try_from(e["type_digit"].as_u64().unwrap()).unwrap();
                let file_id = u64::from_str_radix(s(e, "file_id_hex"), 16).unwrap();
                let payload = hex::decode(s(e, "payload_hex")).unwrap();
                livewire::build_bzff_chunk_default(
                    type_digit,
                    hguid,
                    file_id,
                    s(i, "timestamp"),
                    &payload,
                )
                .unwrap()
            })
            .collect();
        for (k, (e, want)) in entries
            .iter()
            .zip(v["expected"]["chunks"].as_array().unwrap())
            .enumerate()
        {
            assert_eq!(
                hex::encode(&e.chunk),
                s(want, "chunk_hex"),
                "{file}: chunk {k}"
            );
            assert_eq!(
                hex::encode(&e.content_sha1),
                s(want, "content_sha1_hex"),
                "{file}: chunk {k} sha1"
            );
        }
        let batch = livewire::encode_bzmany2(&fguid, &entries).unwrap();
        assert_eq!(
            hex::encode(&batch),
            s(&v["expected"], "batch_hex"),
            "{file}: batch bytes"
        );

        let ftp = &v["bzftp"];
        let body = hex::decode(s(ftp, "body_hex")).unwrap();
        let frame = hex::decode(s(ftp, "frame_hex")).unwrap();
        assert_eq!(bzftp::encode_bzftp(&body), frame, "{file}: bzftp encoding");
        let decoded = bzftp::decode_bzftp(&frame).unwrap();
        assert!(decoded.sha1_valid);
        assert_eq!(decoded.body, body);

        for (group, cases) in [
            ("bzftp", &ftp["invalid"]),
            ("batch", &v["invalid_batches"]),
            ("chunk", &v["invalid_chunks"]),
        ] {
            for (name, value) in cases.as_object().unwrap() {
                let bytes = hex::decode(value.as_str().unwrap()).unwrap();
                let accepted = match group {
                    "bzftp" => bzftp::decode_bzftp(&bytes).is_ok_and(|v| v.sha1_valid),
                    "batch" => livewire::decode_bzmany2(&bytes).is_ok_and(|v| v.index_sha1_valid),
                    _ => livewire::decode_bzff_chunk(&bytes).is_ok_and(|v| {
                        livewire::payload_is_terminated(&v.payload)
                            && livewire::verify_bzff_trailer(&bytes)
                    }),
                };
                assert!(!accepted, "{file}: accepted invalid {group}/{name}");
            }
        }

        let p = &v["primitives"];
        assert_eq!(
            format!("{:x}", livewire::jamcrc32(b"123456789")),
            s(p, "jamcrc32_123456789")
        );
        assert_eq!(
            format!("{:x}", livewire::jamcrc32(b"")),
            s(p, "jamcrc32_empty")
        );
    }
}

fn opt_u64(v: &Value, radix: u32) -> Option<u64> {
    v.as_str().map(|s| u64::from_str_radix(s, radix).unwrap())
}

#[test]
fn rust_reproduces_the_bz_done_line_vectors() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../conformance/vectors/bzdone-v5.json");
    let v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for case in v["lines"].as_array().unwrap() {
        let label = s(case, "label");
        let x = &case["fields"];
        let chunk = &x["chunk"];
        let n = || u32::try_from(chunk["n"].as_u64().unwrap()).unwrap();
        let line = Line {
            action: match s(x, "action") {
                "+" => Action::Added,
                "=" => Action::Deduplicated,
                "-" => Action::Deleted,
                "x" => Action::Expired,
                _ => Action::Reassembled,
            },
            flags: s(x, "flags").into(),
            timestamp: s(x, "timestamp").into(),
            fguid: s(x, "fguid").into(),
            thread: s(x, "thread").into(),
            file_id: u64::from_str_radix(s(x, "file_id_hex"), 16).unwrap(),
            chunk: match s(chunk, "kind") {
                "whole" => ChunkInfo::Whole,
                "part" => ChunkInfo::Part(n()),
                "reassembly" => ChunkInfo::Reassembly(n()),
                _ => ChunkInfo::None,
            },
            sha1: x["sha1_hex"]
                .as_str()
                .map(|h| hex::decode(h).unwrap().try_into().unwrap()),
            create_ms: opt_u64(&x["create_ms"], 10),
            mod_ms: opt_u64(&x["mod_ms"], 10),
            chunk_file_id: opt_u64(&x["chunk_file_id_hex"], 16),
            size: s(x, "size").parse().unwrap(),
            path: s(x, "path").into(),
        };
        assert_eq!(line.encode().unwrap(), s(case, "line"), "{label}: encode");
        assert_eq!(
            Line::parse(s(case, "line")).unwrap(),
            line,
            "{label}: parse"
        );
        assert_eq!(
            bzdone::file_name(&line.timestamp),
            s(case, "file_name"),
            "{label}: file name"
        );
    }
    for case in v["invalid"].as_array().unwrap() {
        assert!(
            Line::parse(s(case, "line")).is_err(),
            "accepted invalid line: {}",
            s(case, "label")
        );
    }
}
