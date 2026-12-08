// prod-upload.ts — upload a bz_many_files_2 batch to a real Backblaze pod and check the result.
//
// Experimental upload probe. Upload credentials are read from a JSON file named by
// BZ_UPLOAD_CREDS, of the shape produced from a captured session:
//   { "pod_url": "https://pod-000-1418-03.backblaze.com/api/upload_batch_of_files",
//     "authorization": "<bz_auth_token>", "hguid": "<24hex>", "cvt": "c000_v0001418_t0012" }
//
// Modes:
//   BZ_MODE=replay  BZ_SAMPLE=batch.bin  BZ_FILEID=e
//       Put an existing chunk, byte for byte, in a one-entry batch and re-send it.
//       The effects of duplicate uploads and retries remain unverified.
//   BZ_MODE=file    BZ_PUBLIC_KEY=/path/to/registration-public-key.pem
//                   BZ_FILE=/path/to/inner-bytes  (or BZ_TEXT="...")  BZ_FILEID=<hex>
//       Wrap the supplied inner bytes with the native default-account envelope for this host.
//       The native inner file/catalog format and server commit/restore remain unverified.
//
// Dry run unless BZ_UPLOAD=1 is set (so an accidental run never touches the account).

import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { ProxyAgent, setGlobalDispatcher } from 'undici';
import {
  encodeBzmany2, decodeBzmany2, decodeBzffChunk, buildNativeBzffChunk,
  decodeNativeBzffPayload, hasBzffPayloadTerminator, verifyBzffTrailer,
} from './bzmany2.ts';
import { makeProdFguid } from './bzformat.ts';
import { loadPublicKeyPEM } from './crypto.ts';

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
  // By default reuse the sample's fguid. BZ_FRESH=1 changes the batch identifier by
  // regenerating the fguid with a current timestamp while keeping the same chunk bytes.
  let fguid = dec.fguid;
  if (process.env.BZ_FRESH === '1') {
    const { cluster, vault, target } = cvtParts(creds.cvt);
    fguid = makeProdFguid({ hguid: creds.hguid, fileId: 0, when: new Date(), cluster, vault, target });
  }
  const batch = encodeBzmany2(fguid, [entry]);
  return { batch, note: `replay fileId=${want.toString(16)} chunkLen=${entry.chunk.length} fguid=${process.env.BZ_FRESH === '1' ? 'fresh' : 'original'}` };
}

function buildFileBatch(creds: Creds): { batch: Buffer; note: string } {
  const keyPath = process.env.BZ_PUBLIC_KEY;
  if (!keyPath) throw new Error('file mode needs BZ_PUBLIC_KEY=/path/to/registration-public-key.pem');
  const pem = readFileSync(keyPath, 'utf8').trim();
  if (!/^-----BEGIN (RSA )?PUBLIC KEY-----\r?\n/.test(pem)) {
    throw new Error('BZ_PUBLIC_KEY must contain a PEM public key');
  }
  const publicKey = loadPublicKeyPEM(pem);
  const inner = process.env.BZ_FILE ? readFileSync(process.env.BZ_FILE)
    : Buffer.from(process.env.BZ_TEXT ?? `independent-client test ${new Date().toISOString()}\n`);
  const fileId = BigInt('0x' + (process.env.BZ_FILEID ?? '0'));
  const { cluster, vault, target } = cvtParts(creds.cvt);
  const when = new Date();
  const entry = buildNativeBzffChunk({
    typeDigit: 0, hguid: creds.hguid, fileId, timestamp: ts14(when),
  }, inner, publicKey);
  const fguid = makeProdFguid({ hguid: creds.hguid, fileId: 0, when, cluster, vault, target });
  const batch = encodeBzmany2(fguid, [entry]);
  const sha = createHash('sha1').update(inner).digest('hex');
  return { batch, note: `native envelope innerBytes=${inner.length} fileId=${fileId.toString(16)} innerSha1=${sha}` };
}

async function main(): Promise<void> {
  const creds = loadCreds();
  const mode = process.env.BZ_MODE ?? 'replay';
  if (mode !== 'replay' && mode !== 'file') throw new Error('BZ_MODE must be replay or file');
  const { batch, note } = mode === 'replay' ? buildReplayBatch(creds) : buildFileBatch(creds);

  // round-trip self-check before sending
  const rt = decodeBzmany2(batch);
  const framingOk = rt.totalSize === batch.length && rt.indexSha1Valid && rt.entries.every((e) => {
    const c = decodeBzffChunk(e.chunk);
    if (mode === 'file') decodeNativeBzffPayload(c.payload);
    return c.fileId === e.fileId && hasBzffPayloadTerminator(c.payload) && verifyBzffTrailer(e.chunk)
      && createHash('sha1').update(e.chunk).digest().equals(e.contentSha1);
  });

  console.log(`mode=${mode}  ${note}`);
  console.log(`batch=${batch.length} bytes  entries=${rt.entries.length}  framing-valid=${framingOk}`);
  console.log(`pod=${creds.pod_url}`);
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
