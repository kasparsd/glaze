// bzftp.ts — the Backblaze restore DOWNLOAD side (see docs/protocol/capture-log.md §8).
//
// Two restore transports exist:
//
//  1. Zip restore (the modern path, live-verified end-to-end in §8b): the server prepares a
//     standard ZIP — already DECRYPTED with the escrowed key on a default account — into a B2
//     bucket, and hands back a signed B2 download URL. Downloading is a plain HTTPS GET; the body
//     is an ordinary ZIP. `parseRestoreZipUrl` + `unzipRestore` cover this.
//
//  2. bzftp downloader transport (older, `restorezipdownloadex`, §8c): a byte-ranged/resumable
//     stream wrapped in `bzftp` framing. `decodeBzftp` strips the framing and verifies the SHA-1.
//
// No account key is needed to restore a default account: Backblaze decrypts server-side.

import { createHash } from 'node:crypto';

// --- bzftp framing (docs/protocol/capture-log.md §8c) ---------------------------------------------
export const BZFTP_PRELUDE = Buffer.from('bzftp001t_aaaaaabzftp002', 'ascii');   // 24 bytes
const BZFTP_SHA = Buffer.from('bzftpsha', 'ascii');                              // 8
const BZFTP_END = Buffer.from('bzftpend', 'ascii');                              // 8
export const BZFTP_POSTLUDE_LEN = BZFTP_SHA.length + 40 + BZFTP_END.length;      // 56

export interface BzftpResult {
  body: Buffer;          // the inner payload (a ZIP for a zip-style restore)
  claimedSha1: string;   // SHA-1 the postlude asserts over `body`
  sha1Valid: boolean;    // claimedSha1 === sha1(body)
}

/** Strip `bzftp` prelude + postlude and verify the trailing SHA-1 over the body. */
export function decodeBzftp(buf: Buffer): BzftpResult {
  if (!buf.subarray(0, BZFTP_PRELUDE.length).equals(BZFTP_PRELUDE)) {
    throw new Error('bzftp: missing prelude');
  }
  const afterPre = buf.subarray(BZFTP_PRELUDE.length);
  const post = afterPre.subarray(afterPre.length - BZFTP_POSTLUDE_LEN);
  if (!post.subarray(0, 8).equals(BZFTP_SHA) || !post.subarray(48).equals(BZFTP_END)) {
    throw new Error('bzftp: missing/!malformed postlude');
  }
  const claimedSha1 = post.subarray(8, 48).toString('ascii');
  const body = afterPre.subarray(0, afterPre.length - BZFTP_POSTLUDE_LEN);
  const sha1Valid = createHash('sha1').update(body).digest('hex') === claimedSha1;
  return { body, claimedSha1, sha1Valid };
}

/** Build a bzftp frame around a body (inverse of decodeBzftp) — for tests / an emulator. */
export function encodeBzftp(body: Buffer): Buffer {
  const sha = createHash('sha1').update(body).digest('hex');
  return Buffer.concat([BZFTP_PRELUDE, body, BZFTP_SHA, Buffer.from(sha, 'ascii'), BZFTP_END]);
}

// --- Zip restore URL (docs/protocol/capture-log.md §8b) -------------------------------------------
export interface RestoreZipRef {
  host: string;        // f000.backblazeb2.com
  bucket: string;      // b2-zipRestoreStorage-000
  hguid: string;
  restoreId: string;   // 34-digit numeric id
  name: string;        // restore zip name
  tokenKind: string;   // auth token prefix, e.g. "3" (B2 download capability)
}

/**
 * Parse a prepared Zip-restore download URL of the shape
 *   https://{host}/file/{bucket}/{hguid}/{restoreId}/{name}.zip?Authorization=3_..._dnld
 */
export function parseRestoreZipUrl(url: string): RestoreZipRef {
  const u = new URL(url);
  const parts = u.pathname.split('/').filter(Boolean); // file, bucket, hguid, restoreId, name.zip
  if (parts[0] !== 'file' || parts.length < 5) throw new Error('not a B2 zip-restore URL');
  const auth = u.searchParams.get('Authorization') ?? '';
  return {
    host: u.host, bucket: parts[1]!, hguid: parts[2]!, restoreId: parts[3]!,
    name: decodeURIComponent(parts.slice(4).join('/')),
    tokenKind: auth.split('_')[0] ?? '',
  };
}
