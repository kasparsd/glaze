// Every image in docs/mocks/, one test each. To add one, add a `shot`.
import { test, expect, type Locator, type Page } from '@playwright/test';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const out = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../../docs/mocks');
const images: string[] = [];

/** What to photograph: one element, or a rectangle of the page. */
type Target = Locator | { x: number; y: number; width: number; height: number };

function shot(file: string, run: (page: Page) => Promise<Target>) {
  images.push(file);
  test(file, async ({ page }) => {
    const target = await run(page);
    // SVG animations (the turning tray icon) aren't covered by Playwright's `animations` option.
    await page.evaluate(() => document.querySelectorAll('svg').forEach((s) => { s.pauseAnimations(); s.setCurrentTime(0.5); }));
    const name = file.split('/');
    if ('x' in target) await expect(page).toHaveScreenshot(name, { clip: target });
    else await expect(target).toHaveScreenshot(name, { omitBackground: true });
  });
}

/** Opens a mock with a fixed clock and fixed “random” numbers, so the same mock gives the same pixels. */
async function open(page: Page, hash: string) {
  await page.clock.install({ time: new Date('2026-01-15T09:00:00Z') });
  await page.clock.pauseAt(new Date('2026-01-15T09:30:00Z'));
  await page.addInitScript(() => {
    let seed = 1;
    Math.random = () => (seed = (seed * 48271) % 2147483647) / 2147483647;
  });
  await page.goto(`/#/${hash}`);
  await page.clock.runFor(500);
  const platform = hash.split(/[/?]/)[0];
  if (platform === 'ios') {
    await pin(page, '.focus-stage', 417, 876);
    // Outside the phone's rounded bezel is gallery background: make it transparent, not a light corner.
    await page.addStyleTag({ content: 'html, body, .gallery, .focus, .focus-stage { background: transparent !important; } .bar, .blurb, .side { visibility: hidden !important; }' });
  } else if (['macos', 'windows', 'linux'].includes(platform)) await pin(page, '.focus-stage', 1180, 760);
}

/**
 * The gallery centres each mock with translate(-50%, -50%) and rounds its frame, which can leave the mock on a half
 * pixel and let a sliver of gallery background into the edge of a screenshot. Pin the frame to the viewport's
 * top-left at natural size, unscaled and square, so every capture starts on a whole pixel.
 */
async function pin(page: Page, sel: string, w: number, h: number) {
  await page.addStyleTag({ content: `
    ${sel} { position: fixed !important; left: 0 !important; top: 0 !important; width: ${w}px !important; height: ${h}px !important;
      min-height: 0 !important; aspect-ratio: auto !important; border-radius: 0 !important; z-index: 1000; }
    ${sel} .inner { left: 0 !important; top: 0 !important; transform: none !important; }` });
  await page.clock.runFor(100);
}

const q = (scenario: string, dark = false, step?: string) => `?scenario=${scenario}${dark ? '&theme=dark' : ''}${step ? `&step=${step}` : ''}`;
const stage = (page: Page) => page.locator('.focus-stage .inner').first();
const box = async (l: Locator) => (await l.boundingBox())!;
const pad = 24;

/** Menu bar / tray crop: the open menu plus the bar it hangs from. */
function trayShot(platform: string, scenario: string, dark: boolean, file: string) {
  shot(file, async (page) => {
    await open(page, `${platform}/menubar${q(scenario, dark)}`);
    const frame = await box(stage(page));
    const pop = await box(page.locator(`.focus-stage ${platform === 'windows' ? '.flyout' : '.popover'}`).first());
    const x = Math.max(frame.x, pop.x - pad * 3);
    const width = frame.x + frame.width - x;
    return platform === 'windows'
      ? { x, y: pop.y - pad, width, height: frame.y + frame.height - (pop.y - pad) }
      : { x, y: frame.y, width, height: pop.y + pop.height + pad - frame.y };
  });
}

/** Windows tray context menu crop: the open menu plus the taskbar under it. */
function ctxShot(scenario: string, dark: boolean, file: string) {
  shot(file, async (page) => {
    await open(page, `windows/menu${q(scenario, dark)}`);
    const frame = await box(stage(page));
    const menu = await box(page.locator('.focus-stage .ctx').first());
    const x = Math.max(frame.x, menu.x - pad * 3);
    return { x, y: menu.y - pad, width: frame.x + frame.width - x, height: frame.y + frame.height - (menu.y - pad) };
  });
}

/** A window, cropped to the window with a margin of desktop around it. */
function windowShot(hash: string, file: string, before?: (page: Page) => Promise<void>) {
  shot(file, async (page) => {
    await open(page, hash);
    await before?.(page);
    await page.clock.runFor(200);
    const frame = await box(stage(page));
    // The setup window is a `.sheet`; every other window is a `.win`.
    const w = await box(page.locator('.focus-stage :is(.win, .sheet)').first());
    const x = Math.max(frame.x, w.x - pad), y = Math.max(frame.y, w.y - pad);
    return { x, y, width: Math.min(frame.x + frame.width, w.x + w.width + pad) - x, height: Math.min(frame.y + frame.height, w.y + w.height + pad) - y };
  });
}

// Settings on every desktop has a sidebar: the app-wide pages, then a page per backup.
const sidebar = (page: Page) => page.locator('.focus-stage .win nav[aria-label=Settings]');
const openPane = (label: string) => async (page: Page) => { await sidebar(page).locator('button', { hasText: label }).first().click(); };
const openBackup = (section?: string) => async (page: Page) => {
  await sidebar(page).locator('button.backup').first().click();
  if (section) await page.locator('.focus-stage .win').getByRole('heading', { name: section, exact: true }).evaluate((e) => e.scrollIntoView());
};

// Showcase: one desktop per platform.
for (const dark of [false, true]) {
  for (const p of ['macos', 'windows', 'linux']) {
    shot(`showcase/${p}-${dark ? 'dark' : 'light'}.png`, async (page) => {
      await open(page, `showcase${q('backed-up', dark)}`);
      await pin(page, `.show[data-platform=${p}] .show-stage`, 1600, 1000);
      return page.locator(`.show[data-platform=${p}] .inner`).first();
    });
  }
}

// Overview: the gallery's all-platforms matrix.
for (const dark of [false, true]) {
  shot(`overview/all-platforms-${dark ? 'dark' : 'light'}.png`, async (page) => {
    await page.setViewportSize({ width: 1800, height: 1200 });
    await open(page, `matrix${q('backed-up', dark)}`);
    await page.addStyleTag({ content: '.bar { position: static !important; }' });
    await page.clock.runFor(400);
    return page.locator('.matrix');
  });
}

// macOS
for (const s of ['backed-up', 'backing-up', 'first-backup', 'paused', 'needs-attention', 'full-disk-access', 'daemon-stopped',
  'not-set-up', 'finish-setup', 'moved', 'drive-absent', 'backblaze', 'mixed', 'seeding', 'offline']) {
  trayShot('macos', s, false, `macos/menubar/${s}.png`);
}
trayShot('macos', 'backed-up', true, 'macos/menubar/backed-up-dark.png');

for (const step of ['signin', 'password-error', 'code', 'code-sms', 'code-error', 'recovery-key', 'folders', 'finishing',
  'finish-folders', 'new-key-intro', 'new-key', 'new-key-warning']) {
  windowShot(`macos/setup${q('not-set-up', false, step)}`, `macos/setup/${step}.png`);
}
windowShot(`macos/setup${q('not-set-up', true, 'signin')}`, 'macos/setup/signin-dark.png');

windowShot(`macos/restore${q('backed-up')}`, 'macos/restore/browser.png');
windowShot(`macos/restore${q('backed-up', true)}`, 'macos/restore/browser-dark.png');
windowShot(`macos/restore${q('drive-absent')}`, 'macos/restore/folder-list.png');

// macOS Settings, shown with several backups.
const macSettings = `macos/settings${q('multiple')}`;
for (const label of ['Updates', 'License']) windowShot(macSettings, `macos/settings/${label.toLowerCase()}.png`, openPane(label));
windowShot(macSettings, 'macos/settings/backups.png', openBackup());
windowShot(macSettings, 'macos/settings/backups-folders.png', openBackup('Folders'));
windowShot(`macos/settings${q('multiple', true)}`, 'macos/settings/backups-dark.png', openBackup());

// Windows and Linux
for (const p of ['windows', 'linux']) {
  for (const s of ['backed-up', 'backing-up', 'needs-attention', 'not-set-up', 'backblaze']) trayShot(p, s, false, `${p}/tray/${s}.png`);
  trayShot(p, 'backed-up', true, `${p}/tray/backed-up-dark.png`);
  if (p === 'windows') {
    ctxShot('backed-up', false, 'windows/tray/context-menu.png');
    ctxShot('backed-up', true, 'windows/tray/context-menu-dark.png');
  }
  const settings = `${p}/settings${q('multiple')}`;
  for (const label of ['General', 'Performance', 'Activity', 'Restore']) windowShot(settings, `${p}/settings/${label.toLowerCase()}.png`, openPane(label));
  windowShot(settings, `${p}/settings/backups.png`, openBackup());
  windowShot(settings, `${p}/settings/backups-folders.png`, openBackup('Folders'));
  windowShot(settings, `${p}/settings/backups-exclusions.png`, openBackup('Exclusions'));
  windowShot(`${p}/settings${q('multiple', true)}`, `${p}/settings/general-dark.png`, openPane('General'));
  windowShot(`${p}/settings${q('not-set-up')}`, `${p}/settings/not-set-up.png`);
}

// Windows setup window (WinSetup.svelte) and the Updates and License pages (footer items of the Settings navigation).
const win = (page: Page) => page.locator('.focus-stage .win, .focus-stage .sheet').first();
const click = (name: string) => async (page: Page) => { await win(page).getByRole('button', { name }).first().click(); await page.clock.runFor(1500); };
const fill = (label: string, value: string) => async (page: Page) => { await win(page).getByLabel(label, { exact: true }).fill(value); };
const all = (...steps: ((page: Page) => Promise<void>)[]) => async (page: Page) => { for (const f of steps) await f(page); };
for (const step of ['welcome', 'takeover', 'takeover-declined', 'takeover-running', 'recovery-key', 'folders', 'finishing', 'keep-in-view',
  'finish-folders', 'new-key-intro', 'new-key', 'add-signin', 'add-folders']) {
  windowShot(`windows/setup${q('not-set-up', false, step)}`, `windows/setup/${step}.png`);
}
windowShot(`windows/setup${q('not-set-up', false, 'takeover')}`, 'windows/setup/takeover-found.png', click('Check backup'));
windowShot(`windows/setup${q('not-set-up', false, 'signin')}`, 'windows/setup/signin.png', all(fill('Email', 'alex@example.com'), fill('Password', 'hunter22')));
windowShot(`windows/setup${q('not-set-up', false, 'signin')}`, 'windows/setup/signin-server.png',
  all(async (page) => { await win(page).getByRole('radio', { name: /My Glaze server/ }).click(); }, fill('Server', 'https://backup.example.com'), fill('Email', 'alex@example.com'), fill('Password', 'hunter22')));
windowShot(`windows/setup${q('not-set-up', false, 'password-error')}`, 'windows/setup/password-error.png');
windowShot(`windows/setup${q('not-set-up', false, 'code')}`, 'windows/setup/code.png');
windowShot(`windows/setup${q('not-set-up', false, 'recovery-key')}`, 'windows/setup/recovery-key-unsaved.png', click('Cancel'));
for (const step of ['welcome', 'takeover', 'recovery-key', 'keep-in-view']) windowShot(`windows/setup${q('not-set-up', true, step)}`, `windows/setup/${step}-dark.png`);

// Windows Settings: Updates and License are footer items; a dot on Updates says an update is waiting.
const winUpd = (state: string, dark = false) => `windows/settings${q('multiple', dark)}&updates=${state}`;
for (const state of ['available', 'downloading', 'ready', 'after-update', 'important', 'failed', 'engine-newer', 'checking', 'up-to-date']) {
  windowShot(winUpd(state), `windows/updates/${state}.png`, openPane('Updates'));
}
windowShot(winUpd('available', true), 'windows/updates/available-dark.png', openPane('Updates'));
const winLic = (scenario: string, dark = false) => `windows/settings${q(scenario, dark)}`;
for (const scenario of ['supporter', 'unregistered', 'license-ended', 'license-ending-soon', 'license-other-app', 'license-invalid', 'license-check-failed', 'license-entry-error', 'license-replace']) {
  windowShot(winLic(scenario), `windows/license/${scenario.replace('license-', '')}.png`);
}
windowShot(winLic('supporter', true), 'windows/license/supporter-dark.png');
windowShot(winLic('unregistered'), 'windows/license/enter-dialog.png', click('Enter license…'));
windowShot(winLic('supporter'), 'windows/license/remove-dialog.png', click('Remove license…'));

// iOS
function iosShot(file: string, hash: string, tab?: string) {
  shot(file, async (page) => {
    await open(page, hash);
    if (tab) {
      await page.locator('.focus-stage .tabbar button', { hasText: tab }).first().click();
      await page.clock.runFor(200);
    }
    return stage(page);
  });
}
for (const dark of [false, true]) iosShot(`ios/widget${dark ? '-dark' : ''}.png`, `ios/menubar${q('backed-up', dark)}`);
for (const tab of ['Computers', 'Files', 'Settings']) iosShot(`ios/app-${tab.toLowerCase()}.png`, `ios/settings${q('backed-up')}`, tab);
iosShot('ios/app-computers-dark.png', `ios/settings${q('backed-up', true)}`);
iosShot('ios/sign-in.png', `ios/settings${q('not-set-up')}`);

// An image no test produces is stale. Regenerating deletes it; checking reports it.
test('no unused images', async ({}, testInfo) => {
  const unused = fs.readdirSync(out, { recursive: true, encoding: 'utf8' })
    .filter((f) => f.endsWith('.png') && !images.includes(f.split(path.sep).join('/')));
  if (['all', 'changed'].includes(testInfo.config.updateSnapshots)) unused.forEach((f) => fs.rmSync(path.join(out, f)));
  else expect(unused).toEqual([]);
});
