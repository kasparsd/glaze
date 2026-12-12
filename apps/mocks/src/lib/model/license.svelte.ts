/**
 * The supporter license, as the mocks show it (docs/approach/licensing.md, “App states”). Mirrors
 * LicenseView.swift; nothing here is read from `bzclient`. A scenario picks the state; the pane and menu follow it.
 * A license is a voluntary yearly subscription and enforces nothing.
 */
export type LicenseState = 'unregistered' | 'supporter' | 'ended' | 'other-app' | 'invalid';

type Start = { state: LicenseState; error?: boolean; fromLink?: boolean };

/** The scenarios that belong to the license design, and what each one starts from. */
export const licenseScenarios = {
  unregistered: { state: 'unregistered' },
  supporter: { state: 'supporter' },
  'license-ended': { state: 'ended' },
  'license-other-app': { state: 'other-app' },
  'license-invalid': { state: 'invalid' },
  'license-entry-error': { state: 'unregistered', error: true },
  'license-from-link': { state: 'unregistered', fromLink: true },
} as const satisfies Record<string, Start>;

export type LicenseScenarioId = keyof typeof licenseScenarios;

export const isLicenseScenario = (id: string): id is LicenseScenarioId => id in licenseScenarios;

/** What the pane's first row says, per state. */
export const licenseStatus: Record<LicenseState, { title: string; detail: string }> = {
  unregistered: {
    title: 'Unregistered',
    detail: 'Glaze works fully without a license. A supporter license pays for its development and removes this note.',
  },
  supporter: { title: 'Supporter license', detail: 'Family, through 20 December 2027 · The Bērziņš family' },
  ended: { title: 'Supporter license ended', detail: 'It ran until 20 December 2027. Renewing removes the Unregistered note again.' },
  'other-app': { title: 'This license is for another app', detail: 'It doesn’t cover Glaze, so Glaze stays unregistered. Nothing else changes.' },
  invalid: { title: 'This license can’t be read', detail: 'The signature doesn’t match. Copy the license again from your email.' },
};

/** What the field says after a glaze://license link put its text there. */
export const linkNote = 'From the license link you opened. Add it to Glaze?';
const sampleToken = 'PSS14ZnWQjH7bUqvRkM9e2xTcPd8LsYfNa3GhVyDz5CtXoBw6EiKrAu1SmJ';

class LicenseView {
  state = $state<LicenseState>('unregistered');
  /** The Enter License field, the reason the last Add License failed, and the link note under it. */
  text = $state('');
  error = $state<string | null>(null);
  note = $state<string | null>(null);
  /** The Remove License alert is up. */
  removing = $state(false);
  /** Check License is running. */
  checking = $state(false);

  /** A license is stored: everything except Unregistered and “can’t be read” (Settings keeps the token either way, as in the app). */
  get stored() {
    return this.state !== 'unregistered';
  }
  /** Marked Unregistered: no license, or one that doesn’t count (ended, other app, unreadable). */
  get marked() {
    return this.state !== 'supporter';
  }
  /** The field shows while marked, and for a license that arrived by link. */
  get entering() {
    return this.marked || this.note !== null;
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
    this.removing = false;
    this.checking = false;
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
  }
  check() {
    this.checking = true;
    setTimeout(() => (this.checking = false), 900);
  }
  remove() {
    this.state = 'unregistered';
    this.removing = false;
  }
}

export const license = new LicenseView();
