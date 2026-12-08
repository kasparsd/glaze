#!/usr/bin/env node
// cli.ts — bzclient-ts. Verbs mirror the Swift client; engine is the same
// event-driven + dirty-gated design. Default target is the local emulator.

import fs from 'node:fs';
import fsp from 'node:fs/promises';
import path from 'node:path';
import os from 'node:os';
import { DatacenterClient, EMULATOR, PRODUCTION, type Endpoints, type Identity } from './client.ts';
import { IndexStore } from './index-store.ts';
import { BackupEngine, statRecord, defaultExcludes } from './engine.ts';
import { decodeBzff } from './bzformat.ts';
import * as C from './crypto.ts';
import { FileSystemWatcher } from './watch.ts';

function opt(args: string[], name: string): string | undefined {
  const i = args.indexOf(`--${name}`);
  return i >= 0 && i + 1 < args.length ? args[i + 1] : undefined;
}
function dataDir(args: string[]): string {
  return opt(args, 'data') ?? path.join(os.homedir(), '.bzclient-ts');
}
function endpoints(args: string[]): Endpoints {
  if (opt(args, 'env') === 'production') return PRODUCTION;
  const ca = opt(args, 'ca'); const b2 = opt(args, 'b2');
  if (ca && b2) return { caBaseURL: ca, b2BaseURL: b2 };
  return EMULATOR;
}
function loadIdentity(dir: string): Identity | null {
  try { return JSON.parse(fs.readFileSync(path.join(dir, 'identity.json'), 'utf8')) as Identity; } catch { return null; }
}

async function main() {
  const [cmd, ...rest] = process.argv.slice(2);
  const dir = dataDir(rest);
  await fsp.mkdir(dir, { recursive: true });
  const client = new DatacenterClient(endpoints(rest), loadIdentity(dir));

  switch (cmd) {
    case 'signin': {
      const email = opt(rest, 'email'); if (!email) throw new Error('--email required');
      const host = opt(rest, 'host') ?? os.hostname();
      const id = await client.createAccount(email, opt(rest, 'region') ?? 'us-west', host);
      // generate + persist PEK, register public half
      const kp = C.generateRSAKeyPair();
      await fsp.writeFile(path.join(dir, 'pek_private.pem'), C.privateKeyPEM(kp.privateKey), { mode: 0o600 });
      await client.setPEK(C.publicKeyPEM(kp.publicKey));
      await fsp.writeFile(path.join(dir, 'identity.json'), JSON.stringify(id, null, 2));
      console.log(`signed in: account=${id.hexAccountId} host=${id.hostGuid} token=${id.authToken.slice(0,12)}…`);
      break;
    }
    case 'backup': case 'reconcile': case 'watch': {
      if (!client.identity) throw new Error('not signed in — run `signin` first');
      const roots = rest.filter(a => !a.startsWith('--') && !isOptVal(rest, a)).map(p => path.resolve(p));
      if (!roots.length) throw new Error('provide at least one path');
      const index = new IndexStore(path.join(dir, 'index.sqlite'));
      const priv = C.loadPrivateKeyPEM(fs.readFileSync(path.join(dir, 'pek_private.pem'), 'utf8'));
      const engine = new BackupEngine(client, index, C.publicFromPrivate(priv), defaultExcludes);
      await engine.reconcile(roots);
      if (cmd === 'reconcile') { const c = index.counts(); console.log(`reconcile done — total=${c.total} pending=${c.pending}`); break; }
      let r = await engine.processPending();
      console.log(`backup — uploaded=${r.uploaded} deduped=${r.deduped} bytes=${r.bytesUploaded}`);
      if (cmd === 'watch') {
        const w = new FileSystemWatcher(roots, async (paths) => {
          for (const p of paths) { const rec = await statRecord(p); if (rec) engine.consider(rec); }
          const rr = await engine.processPending();
          if (rr.uploaded || rr.deduped) console.log(`…synced uploaded=${rr.uploaded} deduped=${rr.deduped}`);
        });
        w.start();
        console.log(`watching ${roots.join(', ')} — Ctrl-C to stop`);
        await new Promise(() => {});
      }
      break;
    }
    case 'status': {
      const index = new IndexStore(path.join(dir, 'index.sqlite'));
      const c = index.counts();
      const v = await client.clientVersionXML().catch(() => '<unreachable>');
      console.log(`account=${client.identity?.hexAccountId ?? '-'} host=${client.identity?.hostGuid ?? '-'}`);
      console.log(`index: total=${c.total} uploaded=${c.uploaded} pending=${c.pending}`);
      console.log(`datacenter: ${v.includes('clientversion') ? 'reachable' : v}`);
      break;
    }
    case 'restore': {
      const fguid = opt(rest, 'fguid'); const out = opt(rest, 'out');
      if (!fguid || !out) throw new Error('--fguid and --out required');
      const bzff = decodeBzff(await client.downloadBzff(fguid));
      const priv = C.loadPrivateKeyPEM(fs.readFileSync(path.join(dir, 'pek_private.pem'), 'utf8'));
      const fek = C.unsealFEK(bzff.sealedFEK, priv);
      const plaintext = C.aesDecrypt(bzff.cipher, fek, bzff.iv);
      await fsp.writeFile(out, plaintext);
      console.log(`restored ${plaintext.length} bytes → ${out}`);
      break;
    }
    default:
      console.log(`bzclient-ts <signin|reconcile|backup|watch|status|restore> [paths…] [--options]
  --email <addr> --host <name>   (signin)
  --fguid <id> --out <file>      (restore)
  --env production | --ca URL --b2 URL   target (default: emulator)
  --data <dir>                   state dir (default ~/.bzclient-ts)`);
      process.exit(cmd ? 1 : 0);
  }
}

function isOptVal(args: string[], a: string): boolean {
  const i = args.indexOf(a);
  return i > 0 && (args[i - 1]?.startsWith('--') ?? false);
}

main().catch(e => { process.stderr.write(`error: ${e?.message ?? e}\n`); process.exit(1); });
