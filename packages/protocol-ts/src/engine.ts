// engine.ts — the performant backup pipeline (same design as the Swift engine):
// event-driven ingestion, dirty-gate before hashing, bounded-concurrency
// hash+encrypt, client-side dedup within this backup, batch upload as one bzcomb.
// (The official client dedups locally too; `filecheck` is a state check, not dedup.)

import fs from 'node:fs';
import fsp from 'node:fs/promises';
import path from 'node:path';
import os from 'node:os';
import type { KeyObject } from 'node:crypto';
import { DatacenterClient } from './client.ts';
import { IndexStore } from './index-store.ts';
import { encodeBzff, encodeBzcomb, makeFguid, type BzcombEntry } from './bzformat.ts';
import * as C from './crypto.ts';

export interface FileRecord { path: string; inode: number; size: number; mtimeNs: number; ctimeNs: number; }

export interface Progress { considered: number; uploaded: number; deduped: number; bytesUploaded: number; }

/** Bounded-concurrency map with backpressure (the TS analog of the Swift pool). */
async function pMap<T, R>(items: T[], limit: number, fn: (x: T) => Promise<R>): Promise<R[]> {
  const out: R[] = new Array(items.length);
  let next = 0;
  const workers = Array.from({ length: Math.max(1, Math.min(limit, items.length)) }, async () => {
    while (true) {
      const i = next++;
      if (i >= items.length) break;
      out[i] = await fn(items[i]!);
    }
  });
  await Promise.all(workers);
  return out;
}

export class BackupEngine {
  batchSize = 64;
  // Leave a core for the user; never exceed what the machine has.
  concurrency = Math.max(1, os.availableParallelism() - 1);
  private hostHex40: string;
  private client: DatacenterClient;
  private index: IndexStore;
  private pekPublic: KeyObject;
  private excludes: (p: string) => boolean;

  constructor(client: DatacenterClient, index: IndexStore, pekPublic: KeyObject,
              excludes: (p: string) => boolean = defaultExcludes) {
    this.client = client;
    this.index = index;
    this.pekPublic = pekPublic;
    this.excludes = excludes;
    this.hostHex40 = C.sha1Hex(Buffer.from(client.identity?.hostGuid ?? 'host'));
  }

  /** One-time reconcile: stat the tree (no hashing), dirty-gate, enqueue. */
  async reconcile(roots: string[]): Promise<void> {
    for (const root of roots) await this.walk(root);
  }

  private async walk(dir: string): Promise<void> {
    let entries: fs.Dirent[];
    try { entries = await fsp.readdir(dir, { withFileTypes: true }); } catch { return; }
    for (const e of entries) {
      const full = path.join(dir, e.name);
      if (this.excludes(full)) continue;
      if (e.isDirectory()) { await this.walk(full); }
      else if (e.isFile()) { const r = await statRecord(full); if (r) this.consider(r); }
    }
  }

  /** Dirty-gate one record; enqueue only if changed. */
  consider(r: FileRecord): void {
    if (this.index.isDirty(r.path, r.inode, r.size, r.mtimeNs, r.ctimeNs)) {
      this.index.upsertStat(r.path, r.inode, r.size, r.mtimeNs, r.ctimeNs, 'pending');
    }
  }

  /** Drain the pending queue: hash, local dedup, encrypt in parallel, upload as bzcombs. */
  async processPending(): Promise<Progress> {
    const report: Progress = { considered: 0, uploaded: 0, deduped: 0, bytesUploaded: 0 };
    for (;;) {
      const rows = this.index.pending(this.batchSize);
      if (rows.length === 0) break;
      report.considered += rows.length;

      const prepared = await pMap(rows, this.concurrency, async (row) => {
        let data: Buffer;
        try { data = await fsp.readFile(row.path); }
        catch { this.index.remove(row.path); return null; }
        const sha1 = C.sha1Hex(data);

        // client-side dedup: reuse content this backup already uploaded (never ask the server)
        const twin = this.index.uploadedBySha1(sha1);
        if (twin?.fguid) {
          this.index.setHashed(row.path, sha1, twin.fguid);
          this.index.setUploaded(row.path);
          return { deduped: true } as const;
        }

        const fek = C.randomBytes(16);
        const iv = C.randomBytes(16);
        const cipher = C.aesEncrypt(data, fek, iv);
        const sealed = C.sealFEK(fek, this.pekPublic);
        const bzff = encodeBzff({ origSize: data.length, iv, sealedFEK: sealed, cipher });
        const fguid = makeFguid(this.hostHex40, sha1);
        this.index.setHashed(row.path, sha1, fguid);
        return { deduped: false, path: row.path, entry: { fguid, bzff } as BzcombEntry } as const;
      });

      const toUpload = prepared.filter((p): p is { deduped: false; path: string; entry: BzcombEntry } => !!p && !p.deduped);
      report.deduped += prepared.filter(p => p && p.deduped).length;

      if (toUpload.length > 0) {
        const comb = encodeBzcomb(toUpload.map(p => p.entry));
        const resp = await this.client.uploadToVault(comb);
        if (resp.result !== 'success') throw new Error('vault upload failed');
        for (const p of toUpload) {
          this.index.setUploaded(p.path);
          report.uploaded++; report.bytesUploaded += p.entry.bzff.length;
        }
      }
    }
    return report;
  }
}

export function defaultExcludes(p: string): boolean {
  const l = p.toLowerCase();
  return l.includes('/library/caches/') || l.includes('/.trash/') || l.includes('/node_modules/') ||
         l.includes('/.git/') || l.endsWith('.tmp');
}

export async function statRecord(p: string): Promise<FileRecord | null> {
  try {
    const st = await fsp.stat(p, { bigint: true });
    return { path: p, inode: Number(st.ino), size: Number(st.size),
             mtimeNs: Number(st.mtimeNs), ctimeNs: Number(st.ctimeNs) };
  } catch { return null; }
}
