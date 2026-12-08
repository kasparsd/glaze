//! bzftp — the Backblaze restore DOWNLOAD side. Byte-for-byte port of
//! `packages/protocol-ts/src/bzftp.ts` (see docs/protocol/capture-log.md §8, spec.md §6).
//!
//! Two restore transports:
//!
//!  1. Zip restore (modern, live-verified §8b): the server prepares a standard ZIP — already
//!     DECRYPTED with the escrowed key on a default account — into a B2 bucket and hands back a
//!     signed B2 download URL. Downloading is a plain HTTPS GET; the body is an ordinary ZIP.
//!     [`parse_restore_zip_url`] parses that URL.
//!  2. bzftp downloader transport (older, `restorezipdownloadex`, §8c): a byte-ranged/resumable
//!     stream wrapped in `bzftp` framing. [`decode_bzftp`] strips the framing and verifies SHA-1.
//!
//! No account key is needed to restore a default account: Backblaze decrypts server-side. A
//! client that holds its own keys (spec §4) restores from its own ciphertext instead.

use crate::livewire::sha1_hex;
use crate::{BzError, Result};

/// 24-byte prelude on a `bzftp` stream.
pub const BZFTP_PRELUDE: &[u8] = b"bzftp001t_aaaaaabzftp002";
const BZFTP_SHA: &[u8] = b"bzftpsha"; // 8
const BZFTP_END: &[u8] = b"bzftpend"; // 8
/// Postlude length: `bzftpsha`(8) + 40 hex SHA-1 chars + `bzftpend`(8).
pub const BZFTP_POSTLUDE_LEN: usize = 8 + 40 + 8;

/// Result of stripping a `bzftp` frame.
#[derive(Debug, Clone)]
pub struct BzftpResult {
    /// The inner payload (a ZIP for a zip-style restore).
    pub body: Vec<u8>,
    /// SHA-1 (40 hex) the postlude asserts over `body`.
    pub claimed_sha1: String,
    /// `claimed_sha1 == sha1(body)`.
    pub sha1_valid: bool,
}

/// Strip the `bzftp` prelude + postlude and verify the trailing SHA-1 over the body.
/// Never panics on hostile input: a too-short or malformed frame is an error.
pub fn decode_bzftp(buf: &[u8]) -> Result<BzftpResult> {
    if buf.len() < BZFTP_PRELUDE.len() + BZFTP_POSTLUDE_LEN {
        return Err(BzError::Format("bzftp: frame too short".into()));
    }
    if &buf[..BZFTP_PRELUDE.len()] != BZFTP_PRELUDE {
        return Err(BzError::Format("bzftp: missing prelude".into()));
    }
    let after_pre = &buf[BZFTP_PRELUDE.len()..];
    let split = after_pre.len() - BZFTP_POSTLUDE_LEN;
    let (body, post) = after_pre.split_at(split);
    if &post[..8] != BZFTP_SHA || &post[48..] != BZFTP_END {
        return Err(BzError::Format("bzftp: missing/malformed postlude".into()));
    }
    let claimed_sha1 = match std::str::from_utf8(&post[8..48]) {
        Ok(s) => s.to_string(),
        Err(_) => return Err(BzError::Format("bzftp: postlude SHA-1 not ASCII".into())),
    };
    let sha1_valid = sha1_hex(body) == claimed_sha1;
    Ok(BzftpResult {
        body: body.to_vec(),
        claimed_sha1,
        sha1_valid,
    })
}

/// Build a `bzftp` frame around a body (inverse of [`decode_bzftp`]) — for tests / an emulator.
pub fn encode_bzftp(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(BZFTP_PRELUDE.len() + body.len() + BZFTP_POSTLUDE_LEN);
    out.extend_from_slice(BZFTP_PRELUDE);
    out.extend_from_slice(body);
    out.extend_from_slice(BZFTP_SHA);
    out.extend_from_slice(sha1_hex(body).as_bytes());
    out.extend_from_slice(BZFTP_END);
    out
}

/// A parsed Zip-restore download URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreZipRef {
    /// e.g. `f000.backblazeb2.com`.
    pub host: String,
    /// e.g. `b2-zipRestoreStorage-000`.
    pub bucket: String,
    pub hguid: String,
    /// 34-digit numeric id.
    pub restore_id: String,
    /// Restore zip name.
    pub name: String,
    /// Auth token prefix, e.g. `3` (B2 download capability).
    pub token_kind: String,
}

/// Parse a prepared Zip-restore download URL of the shape
/// `https://{host}/file/{bucket}/{hguid}/{restoreId}/{name}.zip?Authorization=3_..._dnld`.
///
/// Mirrors the TS `new URL(...)` parse: `host` keeps any port, the path is split on `/` with empty
/// segments dropped, and `name` is percent-decoded like `decodeURIComponent`.
pub fn parse_restore_zip_url(url: &str) -> Result<RestoreZipRef> {
    let rest = url
        .split_once("://")
        .map(|(_, r)| r)
        .ok_or_else(|| BzError::Format("not a URL".into()))?;
    // authority ends at the first '/', '?' or '#'; the path runs from there to '?' or '#'.
    let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = &rest[..auth_end];
    let after_host = &rest[auth_end..];
    let path_end = after_host.find(['?', '#']).unwrap_or(after_host.len());
    let path = &after_host[..path_end];
    let query = after_host[path_end..]
        .strip_prefix('?')
        .map(|q| q.split('#').next().unwrap_or(q))
        .unwrap_or("");

    let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if parts.first() != Some(&"file") || parts.len() < 5 {
        return Err(BzError::Format("not a B2 zip-restore URL".into()));
    }
    let authorization = query
        .split('&')
        .find_map(|p| p.strip_prefix("Authorization="))
        .unwrap_or("");
    let token_kind = authorization.split('_').next().unwrap_or("").to_string();
    let name = percent_decode(&parts[4..].join("/"));

    Ok(RestoreZipRef {
        host: host.to_string(),
        bucket: parts[1].to_string(),
        hguid: parts[2].to_string(),
        restore_id: parts[3].to_string(),
        name,
        token_kind,
    })
}

/// `decodeURIComponent`-style percent decoding: `%XX` → byte, every other char kept verbatim
/// (`+` is NOT turned into a space). Invalid escapes are left as-is. Result is lossy UTF-8.
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hi = (b[i + 1] as char).to_digit(16);
            let lo = (b[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bzftp_round_trips_and_verifies() {
        let body = b"PK\x03\x04 pretend-zip payload \x00\x01\x02".to_vec();
        let framed = encode_bzftp(&body);
        assert!(framed.starts_with(BZFTP_PRELUDE), "prelude present");
        let dec = decode_bzftp(&framed).unwrap();
        assert_eq!(dec.body, body, "body round-trips");
        assert!(dec.sha1_valid, "postlude SHA-1 valid");
    }

    #[test]
    fn bzftp_detects_body_tampering() {
        let body = b"PK\x03\x04 pretend-zip payload \x00\x01\x02".to_vec();
        let mut bad = encode_bzftp(&body);
        bad[BZFTP_PRELUDE.len()] ^= 0xff;
        assert!(!decode_bzftp(&bad).unwrap().sha1_valid, "tamper detected");
    }

    #[test]
    fn bzftp_rejects_malformed_frames() {
        assert!(decode_bzftp(b"too short").is_err());
        let body = b"hello".to_vec();
        let mut no_pre = encode_bzftp(&body);
        no_pre[0] = b'X';
        assert!(decode_bzftp(&no_pre).is_err());
        let mut bad_post = encode_bzftp(&body);
        let n = bad_post.len();
        bad_post[n - 1] = b'X'; // break BZFTP_END
        assert!(decode_bzftp(&bad_post).is_err());
    }

    #[test]
    fn parses_live_zip_restore_url() {
        let r = parse_restore_zip_url(
            "https://f000.backblazeb2.com/file/b2-zipRestoreStorage-000/11d477a0a7315929a5220212/\
             1472221258748202612080730586281573/6fec21d12740_2026_12_07.zip\
             ?Authorization=3_X_Y_Z_000_W_0100_dnld",
        )
        .unwrap();
        assert_eq!(r.host, "f000.backblazeb2.com");
        assert_eq!(r.bucket, "b2-zipRestoreStorage-000");
        assert_eq!(r.hguid, "11d477a0a7315929a5220212");
        assert_eq!(r.restore_id, "1472221258748202612080730586281573");
        assert_eq!(r.name, "6fec21d12740_2026_12_07.zip");
        assert_eq!(r.token_kind, "3");
    }

    #[test]
    fn percent_decodes_name_and_rejects_non_file_urls() {
        let r = parse_restore_zip_url(
            "https://f000.backblazeb2.com/file/b2-zipRestoreStorage-000/h/1/my%20backup.zip?Authorization=3_a_dnld",
        )
        .unwrap();
        assert_eq!(r.name, "my backup.zip");
        assert!(parse_restore_zip_url("https://x/notfile/a/b/c/d").is_err());
    }
}
