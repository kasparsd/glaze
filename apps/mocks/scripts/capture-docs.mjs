// Captures every mock into docs/mocks/ for docs/mocks.md and the root README.
// Builds the gallery into a temp folder and serves it to headless Chromium through request routing.
//
//   npm run screenshots
//
// Needs Playwright's Chromium: `npx playwright-core install chromium` once.
import { chromium } from 'playwright-core';
import { build } from 'vite';
import sharp from 'sharp';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const out = path.resolve(root, '../../docs/mocks');
const dist = fs.mkdtempSync(path.join(os.tmpdir(), 'glaze-mocks-'));
await build({ root, base: './', logLevel: 'warn', build: { outDir: dist, emptyOutDir: true } });
fs.rmSync(out, { recursive: true, force: true });
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.png': 'image/png', '.webp': 'image/webp' };
const browser = await chromium.launch();
const ctx = await browser.newContext({ viewport: { width: 2000, height: 1200 }, deviceScaleFactor: 1 });
await ctx.route('http://mocks.local/**', (r) => {
  const u = new URL(r.request().url());
  const f = path.join(dist, u.pathname === '/' ? 'index.html' : u.pathname);
  r.fulfill({ body: fs.readFileSync(f), contentType: types[path.extname(f)] ?? 'application/octet-stream' });
});
const page = await ctx.newPage();
page.on('pageerror', (e) => console.log('pageerror', e.message));
const made = [];
async function open(hash) {
  await page.goto('about:blank');
  await page.goto(`http://mocks.local/#/${hash}`);
  await page.waitForTimeout(500);
  const platform = hash.split(/[/?]/)[0];
  if (platform === 'ios') {
    await pin('.focus-stage', 417, 876);
    // Outside the phone's rounded bezel is gallery background: make it transparent, not a light corner.
    await page.addStyleTag({ content: 'html, body, .gallery, .focus, .focus-stage { background: transparent !important; } .bar, .blurb, .side { visibility: hidden !important; }' });
  }
  else if (['macos', 'windows', 'linux'].includes(platform)) await pin('.focus-stage', 1180, 760);
}
/**
 * The gallery centres each mock with translate(-50%, -50%) and rounds its frame, which can leave the mock on a half
 * pixel and let a sliver of gallery background into the edge of a screenshot. Pin the frame to the viewport's
 * top-left at natural size, unscaled and square, so every capture starts on a whole pixel.
 */
async function pin(sel, w, h) {
  await page.addStyleTag({ content: `
    ${sel} { position: fixed !important; left: 0 !important; top: 0 !important; width: ${w}px !important; height: ${h}px !important;
      min-height: 0 !important; aspect-ratio: auto !important; border-radius: 0 !important; z-index: 1000; }
    ${sel} .inner { left: 0 !important; top: 0 !important; transform: none !important; }` });
  await page.waitForTimeout(100);
}
async function save(file, target, clip) {
  const f = path.join(out, file);
  fs.mkdirSync(path.dirname(f), { recursive: true });
  const raw = clip ? await page.screenshot({ clip }) : await target.screenshot({ omitBackground: true });
  // Palette PNG through libimagequant (what pngquant uses): about a quarter of the size, flat UI colours stay exact.
  await sharp(raw).png({ palette: true, quality: 90, effort: 10, compressionLevel: 9 }).toFile(f);
  made.push(file);
}
const q = (scenario, dark, step) => `?scenario=${scenario}${dark ? '&theme=dark' : ''}${step ? `&step=${step}` : ''}`;
const stage = () => page.locator('.focus-stage .inner').first();
const pad = 24;

/** Menu bar / tray crop: the open menu plus the bar it hangs from. */
async function trayShot(platform, scenario, dark, file) {
  await open(`${platform}/menubar${q(scenario, dark)}`);
  const frame = await stage().boundingBox();
  const pop = await page.locator(`.focus-stage ${platform === 'windows' ? '.flyout' : '.popover'}`).first().boundingBox();
  const x = Math.max(frame.x, pop.x - pad * 3);
  const right = frame.x + frame.width;
  const clip = platform === 'windows'
    ? { x, y: pop.y - pad, width: right - x, height: frame.y + frame.height - (pop.y - pad) }
    : { x, y: frame.y, width: right - x, height: pop.y + pop.height + pad - frame.y };
  await save(file, null, clip);
}
/** A window, cropped to the window with a margin of desktop around it. */
async function windowShot(hash, file, before) {
  await open(hash);
  if (before) await before();
  await page.waitForTimeout(200);
  const frame = await stage().boundingBox();
  const w = await page.locator('.focus-stage .win').first().boundingBox();
  const x = Math.max(frame.x, w.x - pad), y = Math.max(frame.y, w.y - pad);
  await save(file, null, { x, y, width: Math.min(frame.x + frame.width, w.x + w.width + pad) - x, height: Math.min(frame.y + frame.height, w.y + w.height + pad) - y });
}
const clickPane = (label) => () => page.locator('.focus-stage .win button', { hasText: label }).first().click();

const exclusionFolders = async () => {
  await clickPane('Exclusions')();
  await page.locator('.focus-stage .win .g-group', { hasText: 'Folders & files' }).evaluate((e) => e.scrollIntoView());
};

const scenarios = ['backed-up', 'backing-up', 'first-backup', 'paused', 'needs-attention', 'full-disk-access', 'daemon-stopped',
  'not-set-up', 'finish-setup', 'moved', 'drive-absent', 'backblaze', 'mixed', 'seeding', 'offline'];
const panes = [['general', 'General'], ['account', 'Account'], ['folders', 'Folders & Drives'], ['exclusions', 'Exclusions'],
  ['performance', 'Performance'], ['activity', 'Activity'], ['restore', 'Restore']];
const steps = ['destination', 'email', 'password', 'password-error', 'code', 'recovery-key', 'folders', 'finishing', 'done',
  'done-backblaze', 'finish-folders', 'edit-folders', 'new-key-intro', 'new-key', 'new-key-warning'];

// Showcase: one desktop per platform.
for (const dark of [false, true]) {
  await open(`showcase${q('backed-up', dark)}`);
  for (const p of ['macos', 'windows', 'linux']) {
    await pin(`.show[data-platform=${p}] .show-stage`, 1600, 1000);
    const el = page.locator(`.show[data-platform=${p}] .inner`).first();
    await save(`showcase/${p}-${dark ? 'dark' : 'light'}.png`, el);
  }
}
// Overview: the gallery's all-platforms matrix.
for (const dark of [false, true]) {
  await open(`matrix${q('backed-up', dark)}`);
  await page.addStyleTag({ content: '.bar { position: static !important; }' });
  await page.setViewportSize({ width: 1800, height: 1200 });
  await page.waitForTimeout(400);
  await save(`overview/all-platforms-${dark ? 'dark' : 'light'}.png`, page.locator('.matrix'));
  await page.setViewportSize({ width: 2000, height: 1200 });
}
// macOS
for (const s of scenarios) await trayShot('macos', s, false, `macos/menubar/${s}.png`);
await trayShot('macos', 'backed-up', true, 'macos/menubar/backed-up-dark.png');
for (const st of steps) await windowShot(`macos/setup${q('not-set-up', false, st)}`, `macos/setup/${st}.png`);
await windowShot(`macos/setup${q('not-set-up', true, 'destination')}`, 'macos/setup/destination-dark.png');
await windowShot(`macos/restore${q('backed-up', false)}`, 'macos/restore/browser.png');
await windowShot(`macos/restore${q('backed-up', true)}`, 'macos/restore/browser-dark.png');
await windowShot(`macos/restore${q('drive-absent', false)}`, 'macos/restore/folder-list.png');
// macOS Settings has app tabs and a per-backup Backups tab; shown with several backups.
const macSettings = `macos/settings${q('multiple', false)}`;
const click = (...names) => async () => { for (const name of names) await page.getByRole('dialog', { name: 'Settings' }).getByRole(name.role, { name: name.label, exact: true }).click(); };
const tab = (label) => ({ role: 'button', label });
const section = (label) => ({ role: 'radio', label });
await windowShot(macSettings, 'macos/settings/general.png', click(tab('General')));
await windowShot(macSettings, 'macos/settings/backups.png', click(tab('Backups'), section('Destination')));
await windowShot(macSettings, 'macos/settings/backups-folders.png', click(tab('Backups'), section('Folders')));
await windowShot(macSettings, 'macos/settings/backups-exclusions.png', click(tab('Backups'), section('Exclusions')));
await windowShot(macSettings, 'macos/settings/performance.png', click(tab('Performance')));
await windowShot(`macos/settings${q('multiple', true)}`, 'macos/settings/backups-dark.png', click(tab('Backups'), section('Destination')));
// Windows and Linux
for (const p of ['windows', 'linux']) {
  for (const s of ['backed-up', 'backing-up', 'needs-attention', 'not-set-up', 'backblaze']) await trayShot(p, s, false, `${p}/tray/${s}.png`);
  await trayShot(p, 'backed-up', true, `${p}/tray/backed-up-dark.png`);
  for (const [id, label] of panes) await windowShot(`${p}/settings${q('backed-up', false)}`, `${p}/settings/${id}.png`, clickPane(label));
  await windowShot(`${p}/settings${q('backed-up', true)}`, `${p}/settings/general-dark.png`);
  await windowShot(`${p}/settings${q('backed-up', false)}`, `${p}/settings/exclusions-folders.png`, exclusionFolders);
  await windowShot(`${p}/settings${q('not-set-up', false)}`, `${p}/settings/account-not-set-up.png`);
}
// iOS
for (const dark of [false, true]) { await open(`ios/menubar${q('backed-up', dark)}`); await save(`ios/widget${dark ? '-dark' : ''}.png`, stage()); }
for (const [id, label] of [['computers', 'Computers'], ['files', 'Files'], ['settings', 'Settings']]) {
  await open(`ios/settings${q('backed-up', false)}`);
  await page.locator('.focus-stage .tabbar button', { hasText: label }).first().click();
  await page.waitForTimeout(200);
  await save(`ios/app-${id}.png`, stage());
}
await open(`ios/settings${q('backed-up', true)}`); await save('ios/app-computers-dark.png', stage());
await open(`ios/settings${q('not-set-up', false)}`); await save('ios/sign-in.png', stage());

await browser.close();
fs.rmSync(dist, { recursive: true, force: true });
console.log(`${made.length} images in ${path.relative(process.cwd(), out)}`);
