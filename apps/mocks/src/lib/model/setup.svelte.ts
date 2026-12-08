import {
  badPasswordMessage, badServerMessage, exampleRecoveryKey, looksLikeEmail, validateServerURL,
} from './contract';

/**
 * The implemented setup flow (apps/glaze-macos/Sources/GlazeCore/SetupCoordinator.swift):
 *
 *   destination → email → password → code → folders → recovery key → finishing → done
 *
 * Sign-in is `bzclient signin --json`: the password and the code are two `challenge`
 * events, and `registered` arrives after the last one. The recovery key step exists only
 * for a Glaze server (Backblaze reports `recovery: unsupported`). Nothing here is a real
 * network call; timers stand in for the CLI.
 */
export type SetupStepId = 'destination' | 'email' | 'password' | 'code' | 'folders' | 'recovery-key' | 'finishing' | 'done';
export type Choice = 'glaze' | 'backblaze';

/** The steps in order, with their gallery labels. */
export const setupSteps: { id: SetupStepId; label: string }[] = [
  { id: 'destination', label: 'Destination' },
  { id: 'email', label: 'Email' },
  { id: 'password', label: 'Password' },
  { id: 'code', label: 'Verification code' },
  { id: 'folders', label: 'Folders' },
  { id: 'recovery-key', label: 'Recovery key' },
  { id: 'finishing', label: 'Finishing' },
  { id: 'done', label: 'Done' },
];

/** Gallery jump targets: the steps plus two snapshot variants. */
export const setupJumps = [
  ...setupSteps.slice(0, 3),
  { id: 'password-error', label: 'Password (wrong password)' },
  ...setupSteps.slice(3, 7),
  { id: 'done', label: 'Done' },
  { id: 'done-backblaze', label: 'Done (Backblaze)' },
];

export const FOLDER_SUGGESTIONS = ['~/Documents', '/Volumes/Photos SSD', '~/Pictures', '/Volumes/Scratch'];

class SetupStore {
  step = $state<SetupStepId>('destination');
  choice = $state<Choice>('glaze');
  serverURL = $state('');
  email = $state('');
  /** The text field of the current challenge (password or code). */
  answer = $state('');
  folders = $state<string[]>(['~']);
  recoveryKey = $state(exampleRecoveryKey);
  recoveryConfirmed = $state(false);
  error = $state<string | null>(null);
  busy = $state(false);
  finishStatus = $state('');
  private timers: ReturnType<typeof setTimeout>[] = [];
  private later(ms: number, fn: () => void) {
    this.timers.push(setTimeout(fn, ms));
  }
  private clear() {
    this.timers.forEach(clearTimeout);
    this.timers = [];
  }

  get isBackblaze() { return this.choice === 'backblaze'; }
  /** What the second challenge is: Backblaze texts a code, a Glaze server asks for an authenticator code. */
  get codeType() { return this.isBackblaze ? 'sms' : 'totp'; }
  get serverValid() { return this.isBackblaze || validateServerURL(this.serverURL) !== null; }
  get canContinueDestination() { return this.serverValid; }
  get canSubmitEmail() { return looksLikeEmail(this.email) && !this.busy; }
  get canSubmitAnswer() { return this.answer.length > 0 && !this.busy; }
  get canContinueRecovery() { return this.recoveryConfirmed; }

  continueFromDestination() {
    if (!this.canContinueDestination) { this.error = badServerMessage; return; }
    this.error = null;
    this.step = 'email';
  }

  back() {
    if (this.step === 'email') { this.error = null; this.step = 'destination'; }
    else if (this.step === 'password' || this.step === 'code') { this.clear(); this.busy = false; this.answer = ''; this.error = null; this.step = 'email'; }
  }

  submitEmail() {
    if (!this.canSubmitEmail) return;
    this.error = null;
    this.busy = true;
    this.later(700, () => { this.busy = false; this.answer = ''; this.step = 'password'; });
  }

  /**
   * The password "wrong" is rejected in the mock, to show the retry state; anything else is accepted.
   * `viewer` is the iOS companion (design only): it signs in to watch other computers, with no folders or recovery key.
   */
  submitAnswer(viewer = false) {
    if (!this.canSubmitAnswer) return;
    const wasPassword = this.step === 'password';
    const bad = wasPassword && this.answer.toLowerCase() === 'wrong';
    this.error = null;
    this.busy = true;
    this.later(700, () => {
      this.busy = false;
      this.answer = '';
      if (bad) { this.error = badPasswordMessage; return; }
      if (wasPassword) { this.step = 'code'; return; }
      this.registered(viewer);
    });
  }

  /** The `registered` event: folders next (or straight to the end for the viewer). */
  private registered(viewer: boolean) {
    this.recoveryConfirmed = false;
    if (viewer) { this.step = 'done'; return; }
    this.step = 'folders';
  }

  addFolder() {
    const next = FOLDER_SUGGESTIONS.find((f) => !this.folders.includes(f));
    if (next) this.folders = [...this.folders, next];
  }

  removeFolder(path: string) {
    this.folders = this.folders.filter((f) => f !== path);
  }

  continueFromFolders() {
    if (!this.folders.length) { this.error = 'Choose at least one folder to back up.'; return; }
    this.error = null;
    if (this.isBackblaze) this.beginFinishing();
    else this.step = 'recovery-key';
  }

  continueFromRecoveryKey() {
    if (!this.canContinueRecovery) return;
    this.beginFinishing();
  }

  /** `backup --dry-run <folders>` records the folders; then `service install` starts the daemon. */
  private beginFinishing() {
    this.step = 'finishing';
    this.error = null;
    this.finishStatus = 'Looking through your folders…';
    this.later(1100, () => { this.finishStatus = 'Starting background backups…'; });
    this.later(2200, () => { this.finishStatus = ''; this.step = 'done'; });
  }

  reset() {
    this.clear();
    this.step = 'destination';
    this.choice = 'glaze';
    this.serverURL = ''; this.email = ''; this.answer = '';
    this.folders = ['~'];
    this.recoveryConfirmed = false;
    this.error = null; this.busy = false; this.finishStatus = '';
  }

  /** Gallery: jump to a step with the same fixture values the app's snapshots use. */
  jump(id: string) {
    this.clear();
    this.busy = false;
    this.error = null;
    this.answer = '';
    this.finishStatus = '';
    this.recoveryConfirmed = false;
    this.choice = id === 'done-backblaze' ? 'backblaze' : 'glaze';
    this.serverURL = 'https://backup.example.com';
    this.email = this.email || 'mum@example.com';
    this.folders = ['~', '/Volumes/Photos SSD/Family'];
    switch (id) {
      case 'password-error':
        this.step = 'password'; this.answer = 'hunter22'; this.error = badPasswordMessage; break;
      case 'password': this.step = 'password'; break;
      case 'code': this.step = 'code'; this.answer = '482'; break;
      case 'recovery-key': this.step = 'recovery-key'; break;
      case 'finishing': this.step = 'finishing'; this.finishStatus = 'Looking through your folders…'; break;
      case 'done':
      case 'done-backblaze': this.step = 'done'; break;
      default: this.step = id as SetupStepId;
    }
  }

  /** The id the gallery selector shows for the current step. */
  get jumpId() {
    if (this.step === 'password' && this.error) return 'password-error';
    if (this.step === 'done' && this.isBackblaze) return 'done-backblaze';
    return this.step;
  }
}

export const setup = new SetupStore();
