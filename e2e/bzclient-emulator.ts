// End-to-end entry point CI runs: every scenario, each against its own emulator (see e2e/run.ts).
// Run one with `node e2e/run.ts <name>`; list them with `node e2e/run.ts list`.
//
// Usage: cargo build -p bzclient && node e2e/bzclient-emulator.ts
//   BZCLIENT_BIN  path to the bzclient binary (default target/debug/bzclient[.exe])
//   E2E_JOBS      scenarios run at the same time (default 4)

import { spawnSync } from 'node:child_process';
import path from 'node:path';

const r = spawnSync(process.execPath, [path.join(import.meta.dirname, 'run.ts'), 'all'], { stdio: 'inherit' });
process.exit(r.status ?? 1);
