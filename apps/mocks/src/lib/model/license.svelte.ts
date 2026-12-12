/**
 * The supporter license, as the mocks show it (docs/approach/licensing.md, “App states”). Mirrors
 * LicenseView.swift; nothing here is read from `bzclient`. A scenario picks the state; the pane and menu follow it.
 * A license is a voluntary yearly subscription and enforces nothing.
 */
export type LicenseState = 'unregistered' | 'supporter' | 'ended' | 'other-app' | 'invalid';

type Start = {
  state: LicenseState; error?: boolean; fromLink?: boolean; linkAdded?: boolean; checked?: boolean; replacing?: boolean;
  /** Windows only: the paid year ends within 30 days, or the last Check license couldn’t reach the server. */
  endingSoon?: boolean; checkFailed?: boolean;
};

/** The scenarios that belong to the license design, and what each one starts from. */
export const licenseScenarios = {
  unregistered: { state: 'unregistered' },
  supporter: { state: 'supporter' },
  'license-ended': { state: 'ended' },
  'license-other-app': { state: 'other-app' },
  'license-invalid': { state: 'invalid' },
  'license-entry-error': { state: 'unregistered', error: true },
  // A link while another valid license is stored: the field is filled and asks before replacing.
  'license-from-link': { state: 'supporter', fromLink: true },
  // A link with nothing stored (or nothing that counts): added at once.
  'license-link-added': { state: 'supporter', linkAdded: true },
  'license-check-up-to-date': { state: 'supporter', checked: true },
  'license-replace': { state: 'supporter', replacing: true },
  // Windows only (Settings › License, UpdateLicenseFixtures.cs: ending-soon, check-failed).
  'license-ending-soon': { state: 'supporter', endingSoon: true },
  'license-check-failed': { state: 'supporter', checkFailed: true },
} as const satisfies Record<string, Start>;

export type LicenseScenarioId = keyof typeof licenseScenarios;

export const isLicenseScenario = (id: string): id is LicenseScenarioId => id in licenseScenarios;

/** What the pane's first row says, per state. */
export const licenseStatus: Record<LicenseState, { title: string; detail: string }> = {
  unregistered: {
    title: 'Unregistered',
    detail: 'Glaze works fully without a license. A supporter license pays for its development and removes this note.',
  },
  supporter: { title: 'Supporter license', detail: 'Family · The Bērziņš family' },
  ended: { title: 'Supporter license ended', detail: 'It ran until 20 December 2027. Renewing removes the Unregistered note again.' },
  'other-app': { title: 'This license is for another app', detail: 'It doesn’t cover Glaze, so Glaze stays unregistered. Nothing else changes.' },
  invalid: { title: 'This license can’t be read', detail: 'The signature doesn’t match. Copy the license again from your email.' },
};

/** LabeledContent("Paid through"), supporter only, as seen on the mocks' clock (8 December 2026). */
export const paidThrough = '20 December 2027 · 12 months left';

/** The buyer's address, shown under the status for a readable license (supporter, ended, other app). */
export const licenseEmail = 'jane@example.com';

/** What the field says after a glaze://license link put its text there while another license is stored. */
export const linkNote = 'From the license link you opened. Add it to replace the current license?';
/** The line under the status after a link was added at once, and after Check License. */
export const linkAdded = 'License added from the link you opened.';
export const upToDate = 'Up to date. Paid through 20 December 2027.';
const sampleToken = 'PSS14ZnWQjH7bUqvRkM9e2xTcPd8LsYfNa3GhVyDz5CtXoBw6EiKrAu1SmJ';

class LicenseView {
  state = $state<LicenseState>('unregistered');
  /** The Enter License field, the reason the last Add License failed, and the link note under it. */
  text = $state('');
  error = $state<string | null>(null);
  note = $state<string | null>(null);
  /** The line under the status: a link was added, or what Check License found. */
  result = $state<string | null>(null);
  /** Use a Different License… was pressed: the field shows while a license is stored. */
  replacing = $state(false);
  /** The Remove License alert is up. */
  removing = $state(false);
  /** Check License is running. */
  checking = $state(false);
  /** Windows: the license ends within 30 days (an InfoBar offers Manage subscription…). */
  endingSoon = $state(false);
  /** Windows: Check license couldn’t reach the license server (an error InfoBar). */
  checkFailed = $state(false);

  /** A license is stored: everything except Unregistered and “can’t be read” (Settings keeps the token either way, as in the app). */
  get stored() {
    return this.state !== 'unregistered';
  }
  /** Marked Unregistered: no license, or one that doesn’t count (ended, other app, unreadable). */
  get marked() {
    return this.state !== 'supporter';
  }
  /** The field shows while marked, for a link waiting for a yes, and after Use a Different License…. */
  get entering() {
    return this.marked || this.note !== null || this.replacing;
  }
  /** The Email row: a license that was read carries the address it was bought with. */
  get email(): string | null {
    return this.state === 'supporter' || this.state === 'ended' || this.state === 'other-app' ? licenseEmail : null;
  }
  /** Check License is offered for a current or ended license only. */
  get canCheck() {
    return this.state === 'supporter' || this.state === 'ended';
  }

  /** Called when a scenario loads. Scenarios outside the license design leave the menu as it was. */
  load(id: string) {
    const s: Start | undefined = isLicenseScenario(id) ? licenseScenarios[id] : undefined;
    this.state = s?.state ?? 'unregistered';
    this.text = s?.error ? 'PSS14ZnWQjH7bUqvRkM9e2xTcPd8LsYfNa3GhVyDz' : s?.fromLink ? sampleToken : '';
    this.error = s?.error ? 'The signature doesn’t match, so the text may have been changed or cut short.' : null;
    this.note = s?.fromLink ? linkNote : null;
    this.result = s?.linkAdded ? linkAdded : s?.checked ? upToDate : null;
    this.replacing = s?.replacing ?? false;
    this.removing = false;
    this.checking = false;
    this.endingSoon = s?.endingSoon ?? false;
    this.checkFailed = s?.checkFailed ?? false;
  }

  /** The menu line shows only in the license scenarios, so the other menu states stay as they are. */
  showsMenuLine(id: string) {
    return isLicenseScenario(id) && this.marked;
  }

  /** The mock accepts any text of a license’s length; anything shorter can’t be read. */
  add() {
    if (!this.text.trim()) return;
    if (this.text.trim().length < 20) {
      this.error = 'The text isn’t a complete license. Copy all of it, from PSS1 to the end.';
      return;
    }
    this.state = 'supporter';
    this.text = '';
    this.error = null;
    this.note = null;
    this.result = null;
    this.replacing = false;
  }
  /** Cancel beside Add License, while the field shows over a stored license. */
  cancel() {
    this.text = '';
    this.error = null;
    this.note = null;
    this.replacing = false;
  }
  check() {
    this.checking = true;
    this.result = null;
    this.checkFailed = false;
    setTimeout(() => {
      this.checking = false;
      this.result = upToDate;
    }, 900);
  }
  remove() {
    this.state = 'unregistered';
    this.removing = false;
    this.result = null;
    this.replacing = false;
  }
}

export const license = new LicenseView();
