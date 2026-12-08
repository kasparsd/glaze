// prod-upload.ts — upload a bz_many_files_2 batch to a real Backblaze pod and check the result.
//
// This is the end-to-end proof that the reverse-engineered framing is accepted by production.
// It never hardcodes secrets: upload credentials are read from a JSON file named by
// BZ_UPLOAD_CREDS, of the shape produced from a captured session:
//   { "pod_url": "https://pod-000-1418-03.backblaze.com/api/upload_batch_of_files",
//     "authorization": "<bz_auth_token>", "hguid": "<24hex>", "cvt": "c000_v0001418_t0012" }
//
// Modes:
//   BZ_MODE=replay  BZ_SAMPLE=batch.bin  BZ_FILEID=e
//       Rebuild a 1-entry batch from an existing chunk, byte-identical, and re-upload it.
//       Dedup makes this idempotent — a safe liveness probe for the token.
//   BZ_MODE=file    BZ_FILE=/path  (or BZ_TEXT="...")  BZ_FILEID=<hex>
//       Encrypt the content with a FRESH random AES-128-CBC key/IV we control, frame it as
//       0x7d + IV + ciphertext, build the chunk (JAMCRC trailer + whole-chunk contentSha1),
//       and upload. Proves the pod stores a payload we encrypted ourselves (opaque-blob contract).
//
// Dry run unless BZ_UPLOAD=1 is set (so an accidental run never touches the account).

import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { ProxyAgent, setGlobalDispatcher } from 'undici';
import {
  encodeBzmany2, decodeBzmany2, decodeBzffChunk, buildBzffChunk, BZFF_FLAG,
  BZFF_PAYLOAD_TERMINATOR, type Bzmany2Entry,
} from './bzmany2.ts';
import { makeProdFguid } from './bzformat.ts';
import { aesEncrypt, randomBytes } from './crypto.ts';

const AGENT_UA = 'backblaze_agent/10.0.4.1081';

interface Creds { pod_url: string; authorization: string; hguid: string; cvt: string }

function loadCreds(): Creds {
  const p = process.env.BZ_UPLOAD_CREDS;
  if (!p) throw new Error('set BZ_UPLOAD_CREDS=/path/to/creds.json');
  const j = JSON.parse(readFileSync(p, 'utf8'));
  // cvt may be absent in the file; derive from the first upload target if needed.
  const cvt = j.cvt ?? (j.get_b1_resp ? JSON.parse(j.get_b1_resp).uploadTargets[0].cvt : undefined);
  if (!j.pod_url || !j.authorization || !j.hguid || !cvt) throw new Error('creds missing fields');
  return { pod_url: j.pod_url, authorization: j.authorization, hguid: j.hguid, cvt };
}

function cvtParts(cvt: string): { cluster: string; vault: string; target: string } {
  const m = cvt.match(/^c(\d+)_v(\d+)_t(\d+)$/);
  if (!m) throw new Error('bad cvt ' + cvt);
  return { cluster: m[1]!, vault: m[2]!, target: m[3]! };
}

function ts14(d = new Date()): string {
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getUTCFullYear()}${p(d.getUTCMonth() + 1)}${p(d.getUTCDate())}${p(d.getUTCHours())}${p(d.getUTCMinutes())}${p(d.getUTCSeconds())}`;
}

function buildReplayBatch(creds: Creds): { batch: Buffer; note: string } {
  const sample = process.env.BZ_SAMPLE;
  if (!sample) throw new Error('replay mode needs BZ_SAMPLE=/path/to/batch.bin');
  const want = BigInt('0x' + (process.env.BZ_FILEID ?? 'e'));
  const dec = decodeBzmany2(readFileSync(sample));
  const entry = dec.entries.find((e) => e.fileId === want);
  if (!entry) throw new Error(`fileId ${want.toString(16)} not in sample`);
  // By default reuse the sample's own fguid (byte-identical). BZ_FRESH=1 regenerates the
  // batch-level fguid with a current timestamp (same chunk bytes) to rule out duplicate-fguid.
  let fguid = dec.fguid;
  if (process.env.BZ_FRESH === '1') {
    const { cluster, vault, target } = cvtParts(creds.cvt);
    fguid = makeProdFguid({ hguid: creds.hguid, fileId: 0, when: new Date(), cluster, vault, target });
  }
  const batch = encodeBzmany2(fguid, [entry]);
  return { batch, note: `replay fileId=${want.toString(16)} chunkLen=${entry.chunk.length} fguid=${process.env.BZ_FRESH === '1' ? 'fresh' : 'original'}` };
}

function buildFileBatch(creds: Creds): { batch: Buffer; note: string; key: Buffer } {
  const content = process.env.BZ_FILE ? readFileSync(process.env.BZ_FILE)
    : Buffer.from(process.env.BZ_TEXT ?? `independent-client test ${new Date().toISOString()}\n`);
  const fileId = BigInt('0x' + (process.env.BZ_FILEID ?? '0'));
  const { cluster, vault, target } = cvtParts(creds.cvt);
  const when = new Date();
  // Fresh per-file AES-128-CBC key + IV that WE keep (this is our restore key).
  const key = randomBytes(16);
  const iv = randomBytes(16);
  const ct = aesEncrypt(content, key, iv);                       // PKCS7, whole blocks
  // The pod only requires the payload to END in 0x71 (BZFF_PAYLOAD_TERMINATOR); the body is
  // opaque. We use our OWN key/IV (kept for restore) and frame: flag + IV + ciphertext + 0x71.
  const payload = Buffer.concat([Buffer.from([BZFF_FLAG]), iv, ct, Buffer.from([BZFF_PAYLOAD_TERMINATOR])]);
  const entry: Bzmany2Entry = buildBzffChunk({
    typeDigit: 0, hguid: creds.hguid, fileId, timestamp: ts14(when), payload,
  });
  const fguid = makeProdFguid({ hguid: creds.hguid, fileId: 0, when, cluster, vault, target });
  const batch = encodeBzmany2(fguid, [entry]);
  const sha = createHash('sha1').update(content).digest('hex');
  return { batch, key, note: `file bytes=${content.length} fileId=${fileId.toString(16)} plaintextSha1=${sha}` };
}

async function main(): Promise<void> {
  const creds = loadCreds();
  const mode = process.env.BZ_MODE ?? 'replay';
  let batch: Buffer, note: string, key: Buffer | undefined;
  if (mode === 'replay') ({ batch, note } = buildReplayBatch(creds));
  else ({ batch, note, key } = buildFileBatch(creds));

  // round-trip self-check before sending
  const rt = decodeBzmany2(batch);
  const framingOk = rt.indexSha1Valid && rt.entries.every((e) => {
    const c = decodeBzffChunk(e.chunk);
    return c.payload[0] === BZFF_FLAG && createHash('sha1').update(e.chunk).digest().equals(e.contentSha1);
  });

  console.log(`mode=${mode}  ${note}`);
  console.log(`batch=${batch.length} bytes  entries=${rt.entries.length}  framing-valid=${framingOk}`);
  console.log(`pod=${creds.pod_url}`);
  if (key) console.log(`our AES key (keep for restore)=${key.toString('hex')}`);
  if (!framingOk) throw new Error('framing self-check failed; not sending');

  if (process.env.BZ_UPLOAD !== '1') {
    console.log('(dry run — set BZ_UPLOAD=1 to actually POST)');
    return;
  }

  const proxy = process.env.HTTPS_PROXY ?? process.env.https_proxy;
  if (proxy) setGlobalDispatcher(new ProxyAgent(proxy));

  const res = await fetch(creds.pod_url, {
    method: 'POST',
    headers: { 'User-Agent': AGENT_UA, Accept: '*/*', 'Content-Type': 'text/xml', Authorization: creds.authorization },
    body: batch,
  });
  const text = await res.text();
  console.log(`HTTP ${res.status}`);
  console.log(text.trim());
  if (!/result="true"/.test(text)) process.exitCode = 2;
}

main().catch((e) => { console.error(e instanceof Error ? e.message : e); process.exit(1); });
