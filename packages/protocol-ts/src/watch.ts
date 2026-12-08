// watch.ts — event-driven change detection via fs.watch (recursive).
// The Node analog of the Swift client's FSEvents watcher: the OS tells us what
// changed, so there is no periodic full-tree rescan and idle CPU stays ~0.
// (recursive watch is native on macOS/Windows and on Linux since Node 20.)

import fs from 'node:fs';
import path from 'node:path';

export interface WatchEvent { path: string; type: string; }

export class FileSystemWatcher {
  private watchers: fs.FSWatcher[] = [];
  private timer: NodeJS.Timeout | null = null;
  private pending = new Set<string>();
  private roots: string[];
  private onBatch: (paths: string[]) => void;
  private coalesceMs: number;

  constructor(roots: string[], onBatch: (paths: string[]) => void, coalesceMs = 500) {
    this.roots = roots;
    this.onBatch = onBatch;
    this.coalesceMs = coalesceMs;
  }

  start(): void {
    for (const root of this.roots) {
      try {
        const w = fs.watch(root, { recursive: true }, (_event, filename) => {
          if (!filename) return;
          this.pending.add(path.isAbsolute(filename.toString()) ? filename.toString() : path.join(root, filename.toString()));
          this.schedule();
        });
        this.watchers.push(w);
      } catch (e) {
        process.stderr.write(`watch failed for ${root}: ${String(e)}\n`);
      }
    }
  }

  /** Coalesce a burst of events into one batch (debounce), to avoid churn. */
  private schedule(): void {
    if (this.timer) return;
    this.timer = setTimeout(() => {
      const batch = [...this.pending];
      this.pending.clear();
      this.timer = null;
      if (batch.length) this.onBatch(batch);
    }, this.coalesceMs);
  }

  stop(): void {
    for (const w of this.watchers) w.close();
    this.watchers = [];
    if (this.timer) clearTimeout(this.timer);
  }
}
