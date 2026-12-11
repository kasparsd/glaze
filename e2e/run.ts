// Scenario runner: `node e2e/run.ts <name>` runs one scenario against its own emulator and client
// state; `node e2e/run.ts all` runs every scenario (up to E2E_JOBS at a time, default 4) and prints
// a summary; `node e2e/run.ts list` names them. `node e2e/bzclient-emulator.ts` is `all`, as CI runs it.
//
//   BZCLIENT_BIN  the bzclient binary (default target/debug/bzclient)

import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const here = import.meta.dirname;
const names = fs.readdirSync(path.join(here, 'scenarios')).filter((f) => f.endsWith('.ts')).map((f) => f.slice(0, -3)).sort();
const arg = process.argv[2] ?? 'all';

if (arg === 'list') {
  for (const n of names) {
    const s = (await import(`./scenarios/${n}.ts`)).default as { about: string; source: string };
    console.log(`${n}\n    ${s.about}\n    capture: ${s.source}`);
  }
  process.exit(0);
}

if (arg !== 'all') {
  if (!names.includes(arg)) {
    console.error(`no scenario ${JSON.stringify(arg)}; have: ${names.join(', ')}`);
    process.exit(2);
  }
  const H = await import('./lib/harness.ts');
  const s = (await import(`./scenarios/${arg}.ts`)).default as import('./lib/harness.ts').Scenario;
  console.log(`== ${s.name}: ${s.about}\n   capture: ${s.source}`);
  const fs2 = await import('node:fs');
  try {
    if (s.platforms && !s.platforms.includes(process.platform as 'darwin' | 'linux')) {
      H.check(true, `skipped on ${process.platform}: the scenario needs ${s.platforms.join(' or ')} (volumes, watcher, statfs)`);
    } else {
      await H.startServer();
      await s.run();
    }
  } catch (e) {
    H.check(false, `${s.name}: threw ${(e as Error).message}`, (e as Error).stack ?? '');
  } finally {
    await s.cleanup?.();
    await H.stopServer();
    await H.closeProxy();
    if (process.env.E2E_SHAPES_OUT && s.snapshotShapes !== false) {
      const jf = path.join(H.tmp, 'journal.ndjson');
      const { shapesOfJournal } = await import('./lib/shapes.ts');
      const osDir = path.join(process.env.E2E_SHAPES_OUT, process.platform === 'darwin' ? 'macos' : process.platform); // as Rust's std::env::consts::OS
      fs2.mkdirSync(osDir, { recursive: true });
      fs2.writeFileSync(path.join(osDir, `${s.name}.json`), JSON.stringify(shapesOfJournal(fs2.existsSync(jf) ? fs2.readFileSync(jf, 'utf8') : ''), null, 2) + '\n');
    }
    if (H.getFailures() === 0) fs2.rmSync(H.tmp, { recursive: true, force: true });
    else console.log(`\nstate kept for inspection: ${H.tmp}`);
  }
  console.log(H.getFailures() === 0 ? `\nSCENARIO ${s.name} PASSED` : `\nSCENARIO ${s.name} FAILED (${H.getFailures()})`);
  process.exit(H.getFailures() === 0 ? 0 : 1);
}

// all: one child process per scenario, a few at a time (each has its own emulator and port).
const jobs = Math.max(1, Number(process.env.E2E_JOBS ?? 4));
const only = process.argv.slice(3);
const todo = only.length > 0 ? only : [...names];
const results = new Map<string, number>();
const logs = new Map<string, string>();
async function runOne(n: string): Promise<void> {
  const child = spawn(process.execPath, [path.join(here, 'run.ts'), n], { stdio: ['ignore', 'pipe', 'pipe'] });
  let out = '';
  child.stdout.on('data', (d: Buffer) => { out += d.toString(); });
  child.stderr.on('data', (d: Buffer) => { out += d.toString(); });
  const code: number = await new Promise((resolve) => child.once('exit', (c) => resolve(c ?? 1)));
  results.set(n, code);
  logs.set(n, out);
  process.stdout.write(out.replace(/^\n?(?=== )/, '') + '\n');
}
const queue = [...todo];
await Promise.all(Array.from({ length: Math.min(jobs, queue.length) }, async () => {
  for (let n = queue.shift(); n !== undefined; n = queue.shift()) await runOne(n);
}));
let failed = 0;
let oks = 0;
console.log('\nSummary');
for (const n of todo) {
  const out = logs.get(n) ?? '';
  const ok = (out.match(/^ok /gm) ?? []).length;
  const fail = (out.match(/^FAIL /gm) ?? []).length;
  oks += ok;
  if (results.get(n) !== 0) failed++;
  console.log(`  ${results.get(n) === 0 ? 'pass' : 'FAIL'}  ${n}  (${ok} ok, ${fail} failed)`);
}
console.log(failed === 0 ? `\nE2E PASSED (${oks} checks)` : `\nE2E FAILED (${failed} scenario(s))`);
process.exit(failed === 0 ? 0 : 1);
