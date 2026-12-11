import { store } from './store.svelte';
import { backupsView } from './backups.svelte';
import {
  badCodeMessage, badPasswordMessage, badServerMessage, catalogRepublishPending, exampleRecoveryKey, looksLikeEmail, validateServerURL,
} from './contract';

/**
 * The implemented setup flow (apps/glaze-macos/Sources/GlazeCore/SetupCoordinator.swift):
 *
 *   sign in (+ code on the same page) → recovery key → folders (starts the backup there, then closes)
 *
 * Design: destination, email and password are one page (the app asks them one by one today).
 * Sign-in is `bzclient signin --json`: the password and the code are two `challenge`
 * events, so the app answers the first from the form and shows the code field when the second
 * arrives. `registered` follows the last one. The recovery key step exists only
 * for a Glaze server (Backblaze reports `recovery: unsupported`). Nothing here is a real
 * network call; timers stand in for the CLI.
 */
export type SetupStepId = 'signin' | 'code' | 'recovery-key' | 'folders' | 'done' | 'new-key-intro';
/** Why the window is open: the full setup, resuming a half-finished one, changing folders, or a new recovery key. */
export type Purpose = 'setup' | 'add' | 'finish' | 'edit-folders' | 'new-key';
export type Choice = 'glaze' | 'backblaze';

/** The steps in order, with their gallery labels. */
export const setupSteps: { id: SetupStepId; label: string }[] = [
  { id: 'signin', label: 'Sign in' },
  { id: 'code', label: 'Sign in (code asked)' },
  { id: 'recovery-key', label: 'Recovery key (right after sign-in)' },
  { id: 'folders', label: 'Folders' },
];

/** Gallery jump targets: the steps plus two snapshot variants. */
export const setupJumps = [
  setupSteps[0],
  { id: 'password-error', label: 'Sign in (wrong password)' },
  { id: 'code', label: 'Code from an authenticator app' },
  { id: 'code-error', label: 'Code (wrong code)' },
  { id: 'code-sms', label: 'Code by text message (Backblaze)' },
  ...setupSteps.slice(2),
  { id: 'finishing', label: 'Folders (starting the backup)' },
  { id: 'finish-folders', label: 'Finish setup (resume at folders)' },
  { id: 'edit-folders', label: 'Choose Folders…' },
  { id: 'new-key-intro', label: 'New Recovery Key… (warning)' },
  { id: 'new-key', label: 'New Recovery Key (shown)' },
  { id: 'new-key-warning', label: 'New Recovery Key (with warning)' },
];

export const FOLDER_SUGGESTIONS = ['~/Documents', '/Volumes/Photos SSD', '~/Pictures', '/Volumes/Scratch'];

class SetupStore {
  /** Which platform's Settings window has the setup sheet up. */
  sheetOn = $state<string | null>(null);
  step = $state<SetupStepId>('signin');
  purpose = $state<Purpose>('setup');
  /** The close-without-saving prompt is up (the app shows an alert). */
  closePrompt = $state(false);
  choice = $state<Choice>('backblaze');
  /** Design (`add`): what to call the new backup. */
  name = $state('');
  serverURL = $state('');
  email = $state('');
  password = $state('');
  /** The two-factor code. */
  answer = $state('');
  /** A new text message was just asked for. */
  codeResent = $state(false);
  folders = $state<string[]>(['~']);
  recoveryKey = $state(exampleRecoveryKey);
  recoveryConfirmed = $state(false);
  /** The engine's note about the key on screen (`recovery setup --json` `warning`). */
  recoveryWarning = $state<string | null>(null);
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
  get nameTaken() {
    const n = this.name.trim().toLowerCase();
    return this.purpose === 'add' && store.report.backups.some((b) => b.name.toLowerCase() === n);
  }
  /** What a new backup is called if the name is left empty: where it goes. */
  get defaultName() {
    const base = this.isBackblaze ? 'Backblaze' : validateServerURL(this.serverURL) ? this.serverURL.trim().replace(/^\w+:\/\//, '').split('/')[0] : 'My server';
    const used = (n: string) => store.report.backups.some((b) => b.name.toLowerCase() === n.toLowerCase());
    let name = base;
    for (let i = 2; used(name); i++) name = `${base} ${i}`;
    return name;
  }
  get canSignIn() { return this.serverValid && looksLikeEmail(this.email) && this.password !== '' && !this.nameTaken && !this.busy; }
  get canSubmitAnswer() { return this.answer.length > 0 && !this.busy; }
  get canContinueRecovery() { return this.recoveryConfirmed; }
  get unsavedKey() { return store.pendingKey !== null; }

  /** The password "wrong" is rejected in the mock, to show the retry state; anything else is accepted. */
  signIn() {
    if (!this.canSignIn) return;
    if (this.purpose === 'add' && !this.name.trim()) this.name = this.defaultName;
    this.error = null;
    this.busy = true;
    this.later(900, () => {
      this.busy = false;
      if (this.password.toLowerCase() === 'wrong') { this.password = ''; this.error = badPasswordMessage; return; }
      this.answer = '';
      this.codeResent = false;
      this.step = 'code';
    });
  }

  /** Back to editing the details; the sign-in in progress is dropped. */
  back() {
    this.clear(); this.busy = false; this.error = null; this.answer = ''; this.step = 'signin';
  }

  /** The app restarts the sign-in, which makes Backblaze text a new code. */
  resendCode() { this.answer = ''; this.error = null; this.codeResent = true; }

  /** The code “000000” is rejected in the mock. `viewer` is the iOS companion (design only): it signs in to watch other computers, with no folders or recovery key. */
  submitCode(viewer = false) {
    if (!this.canSubmitAnswer) return;
    this.error = null;
    this.busy = true;
    this.later(700, () => {
      this.busy = false;
      if (this.answer === '000000') {
        this.answer = '';
        // By text message, a new code is sent before asking again.
        this.error = this.codeType === 'sms' ? 'That code didn’t work. Enter the new one we just texted you.' : badCodeMessage;
        return;
      }
      this.answer = '';
      this.password = '';
      this.registered(viewer);
    });
  }

  /** The `registered` event: folders next (or straight to the end for the viewer). */
  private registered(viewer: boolean) {
    this.recoveryConfirmed = false;
    if (viewer) { this.step = 'done'; return; }
    // The key exists now: show it now, before anything else can lose it (Glaze server only).
    if (this.isBackblaze) { this.step = 'folders'; return; }
    store.pendingKey = this.recoveryKey;
    this.step = 'recovery-key';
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
    this.beginFinishing();
  }

  continueFromRecoveryKey() {
    if (!this.canContinueRecovery) return;
    store.confirmKey();
    this.pendingAdd = null;
    this.step = this.purpose === 'new-key' ? 'done' : 'folders';
  }

  /** “Create New Key”: the old key stops working, the new one is shown once. */
  createNewKey() {
    this.busy = true;
    this.later(900, () => {
      this.busy = false;
      this.recoveryKey = 'WXYZ-2345-ABCD-EFGH-JKLM-NPQR-STUV-6789';
      this.recoveryWarning = null;
      this.recoveryConfirmed = false;
      store.pendingKey = this.recoveryKey;
      this.step = 'recovery-key';
    });
  }

  /** The window's close button: asks first while a key is unconfirmed. Returns true if it may close. */
  requestClose(): boolean {
    if (this.unsavedKey) { this.closePrompt = true; return false; }
    return true;
  }
  /** Cancelled after signing in: the computer is registered, so keep the backup, without folders yet. */
  keepUnfinished() {
    if (this.step !== 'folders' || this.busy) return;
    if (this.purpose === 'setup') store.load('finish-setup');
    else if (this.purpose === 'add') {
      store.addBackup({ name: this.name.trim(), destination: this.choice, server: this.serverURL.trim(), account: this.email.trim(), sources: [] });
      backupsView.selected = this.name.trim();
    }
  }

  showKeyAgain() { this.closePrompt = false; if (store.pendingKey) this.step = 'recovery-key'; }
  closeAnyway() {
    // A new backup closed at its recovery key is resumed as that backup, never as another one.
    if (this.purpose === 'add' && store.pendingKey) {
      this.pendingAdd = { name: this.name, choice: this.choice, serverURL: this.serverURL, email: this.email, folders: this.folders };
    }
    this.closePrompt = false; this.step = 'signin'; this.purpose = 'setup';
  }
  private pendingAdd: { name: string; choice: 'glaze' | 'backblaze'; serverURL: string; email: string; folders: string[] } | null = null;

  /** The backup being changed: the one picked in Settings › Backups, else the first. */
  private get target() {
    return store.report.backups.find((b) => b.name === backupsView.selected) ?? store.report.backups[0];
  }

  /** The menu asked for something: resume an unconfirmed key first, then the request. */
  openFor(mode: Purpose | null) {
    this.clear(); this.busy = false; this.error = null; this.closePrompt = false; this.recoveryConfirmed = false; this.password = ''; this.answer = '';
    const target = this.target;
    this.choice = target && target.destination !== 'backblaze' ? 'glaze' : 'backblaze';
    const known = target?.sources ?? [];
    this.folders = known.length ? known : ['~'];
    if (store.pendingKey) {
      this.recoveryKey = store.pendingKey;
      if (this.pendingAdd) {
        Object.assign(this, this.pendingAdd);
        this.purpose = 'add';
      } else this.purpose = mode === 'new-key' ? 'new-key' : 'finish';
      this.step = 'recovery-key';
      return;
    }
    this.pendingAdd = null;
    this.purpose = mode ?? 'setup';
    if (mode === 'finish') this.step = 'folders';
    else if (mode === 'edit-folders') this.step = 'folders';
    else if (mode === 'new-key') this.step = 'new-key-intro';
    else this.step = 'signin';
  }

  /** Design: “Add Backup…”, or “Copy to Another Destination…” with that backup’s folders filled in. */
  startAdd(copyFrom?: string) {
    // One recovery key can be waiting at a time, so finish that one first.
    if (store.pendingKey) { this.openFor(null); return; }
    this.reset();
    this.purpose = 'add';
    const source = store.report.backups.find((b) => b.name === copyFrom);
    this.name = source ? `${source.name} copy` : '';
    this.folders = source ? source.sources.map((s) => s.replace(/^\/Users\/me/, '~')) : [];
    this.email = source?.account ?? '';
  }

  addFoldersFrom(name: string) {
    const more = store.report.backups.find((b) => b.name === name)?.sources.map((s) => s.replace(/^\/Users\/me/, '~')) ?? [];
    this.folders = [...new Set([...this.folders, ...more])];
  }

  /** `sources set <folders>` records the folders (keeping the excludes); then `service install` starts the daemon. */
  private beginFinishing() {
    this.busy = true;
    this.error = null;
    this.finishStatus = 'Looking through your folders…';
    this.later(1100, () => { this.finishStatus = this.isBackblaze ? 'Starting background uploads…' : 'Starting background backups…'; });
    this.later(2200, () => {
      this.finishStatus = '';
      this.busy = false;
      if (this.purpose === 'add') {
        store.addBackup({
          name: this.name.trim(), destination: this.choice, server: this.serverURL.trim(), account: this.email.trim(),
          sources: this.folders.map((f) => f.replace(/^~/, '/Users/me')),
        });
      } else store.foldersSaved(this.folders.map((f) => f.replace(/^~/, '/Users/me')), this.target?.name);
      this.step = 'done';
    });
  }

  reset() {
    this.clear();
    this.step = 'signin';
    this.purpose = 'setup'; this.closePrompt = false;
    this.choice = 'backblaze';
    this.name = '';
    this.serverURL = ''; this.email = ''; this.password = ''; this.answer = ''; this.codeResent = false;
    this.folders = ['~'];
    this.recoveryConfirmed = false; this.recoveryWarning = null;
    this.error = null; this.busy = false; this.finishStatus = '';
  }

  /** Gallery: jump to a step with the same fixture values the app's snapshots use. */
  jump(id: string) {
    this.clear();
    this.busy = false;
    this.error = null;
    this.answer = '';
    this.password = '';
    this.codeResent = false;
    this.finishStatus = '';
    this.recoveryConfirmed = false;
    this.recoveryWarning = null;
    this.choice = ['signin', 'password-error', 'code-sms'].includes(id) ? 'backblaze' : 'glaze';
    this.serverURL = 'https://backup.example.com';
    this.email = this.email || 'mum@example.com';
    this.folders = ['~', '/Volumes/Photos SSD/Family'];
    this.purpose = 'setup';
    switch (id) {
      case 'finish-folders': this.purpose = 'finish'; this.step = 'folders'; this.folders = ['~']; break;
      case 'edit-folders': this.purpose = 'edit-folders'; this.step = 'folders'; this.folders = ['~/Documents', '~/Pictures']; break;
      case 'new-key-intro': this.purpose = 'new-key'; this.step = 'new-key-intro'; break;
      case 'new-key': this.purpose = 'new-key'; this.step = 'recovery-key'; this.recoveryKey = 'WXYZ-2345-ABCD-EFGH-JKLM-NPQR-STUV-6789'; break;
      case 'new-key-warning': this.purpose = 'new-key'; this.step = 'recovery-key'; this.recoveryKey = 'WXYZ-2345-ABCD-EFGH-JKLM-NPQR-STUV-6789'; this.recoveryWarning = catalogRepublishPending; break;
      case 'password-error': this.step = 'signin'; this.error = badPasswordMessage; break;
      case 'code':
      case 'code-sms': this.step = 'code'; this.password = 'hunter22'; this.answer = '482'; break;
      case 'recovery-key': this.step = 'recovery-key'; break;
      case 'finishing': this.step = 'folders'; this.busy = true; this.finishStatus = 'Looking through your folders…'; break;
      case 'code-error': this.step = 'code'; this.password = 'hunter22'; this.error = badCodeMessage; break;
      default: this.step = id as SetupStepId;
    }
    if (this.step === 'recovery-key') store.pendingKey = this.recoveryKey;
  }

  /** The id the gallery selector shows for the current step. */
  get jumpId() {
    if (this.step === 'signin' && this.error) return 'password-error';
    if (this.step === 'code' && this.isBackblaze) return 'code-sms';
    if (this.step === 'code' && this.error) return 'code-error';
    if (this.step === 'folders' && this.busy) return 'finishing';
    if (this.step === 'folders' && this.purpose === 'finish') return 'finish-folders';
    if (this.step === 'folders' && this.purpose === 'edit-folders') return 'edit-folders';
    if (this.step === 'new-key-intro') return 'new-key-intro';
    if (this.step === 'recovery-key' && this.purpose === 'new-key') return this.recoveryWarning ? 'new-key-warning' : 'new-key';
    return this.step;
  }
}

export const setup = new SetupStore();
