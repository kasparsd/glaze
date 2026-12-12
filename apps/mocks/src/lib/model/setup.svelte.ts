import { store } from './store.svelte';
import { backupsView } from './backups.svelte';
import {
  badCodeMessage, badPasswordMessage, badServerMessage, catalogRepublishPending, exampleRecoveryKey, looksLikeEmail, validateServerURL,
} from './contract';

/**
 * The setup flow. First run starts with what the person came to do (of the answers, only a new backup is
 * built; the rest is design). It is the implemented flow (apps/glaze-macos/Sources/GlazeCore/SetupCoordinator.swift):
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
export type SetupStepId = 'signin' | 'code' | 'recovery-key' | 'folders' | 'done' | 'new-key-intro' | 'welcome' | 'takeover' | 'pick' | 'unlock'
  // Windows only: where the tray icon is and starting it at sign-in, after the folders (WinSetup.svelte).
  | 'keep-in-view';
/**
 * Why the window is open: the full setup, resuming a half-finished one, changing folders, a new recovery key, or
 * (Future) getting at another computer's backup.
 */
export type Purpose = 'setup' | 'add' | 'finish' | 'new-key' | 'restore';
export type Choice = 'glaze' | 'backblaze';
/** The first-run answer to “What would you like to do?”. Takeover is offered in place of backup when the Backblaze app is installed. */
export type Intent = 'backup' | 'takeover' | 'restore' | 'replace';

/** The steps in order, with their gallery labels. */
export const setupSteps: { id: SetupStepId; label: string }[] = [
  { id: 'signin', label: 'Sign in' },
  { id: 'code', label: 'Sign in (code asked)' },
  { id: 'recovery-key', label: 'Recovery key (right after sign-in)' },
  { id: 'folders', label: 'Folders' },
];

/** Gallery jump targets: the steps plus two snapshot variants. */
export const setupJumps = [
  { id: 'welcome', label: 'Welcome' },
  { id: 'welcome-takeover', label: 'Welcome, Backblaze app installed' },
  { id: 'takeover', label: 'Take over from the Backblaze app' },
  { id: 'takeover-declined', label: 'Take over: permission declined (Windows)' },
  { id: 'takeover-running', label: 'Take over: Backblaze still running (Windows)' },
  setupSteps[0],
  { id: 'password-error', label: 'Sign in (wrong password)' },
  { id: 'code', label: 'Code from an authenticator app' },
  { id: 'code-error', label: 'Code (wrong code)' },
  { id: 'code-sms', label: 'Code by text message (Backblaze)' },
  ...setupSteps.slice(2),
  { id: 'finishing', label: 'Folders (starting the backup)' },
  { id: 'keep-in-view', label: 'Keep Glaze in view (Windows)' },
  { id: 'finish-folders', label: 'Finish setup (resume at folders)' },
  { id: 'new-key-intro', label: 'New Recovery Key… (warning)' },
  { id: 'new-key', label: 'New Recovery Key (shown)' },
  { id: 'new-key-warning', label: 'New Recovery Key (with warning)' },
  { id: 'restore-signin', label: 'Restore files: sign in (Future)' },
  { id: 'restore-pick', label: 'Restore files: choose the backup (Future)' },
  { id: 'restore-unlock', label: 'Restore files: recovery key (Future)' },
  { id: 'restore-unlock-error', label: 'Restore files: wrong recovery key (Future)' },
  { id: 'replace-signin', label: 'Replace a computer: sign in (Future)' },
  { id: 'replace-folders', label: 'Replace a computer: folders (Future)' },
  { id: 'add-signin', label: 'Add a backup: sign in' },
  { id: 'add-folders', label: 'Add a backup: folders' },
];

/**
 * The account’s backups, as `bzclient recover` lists them before the key: a name, when it last synced, and
 * whether it has a recovery envelope. The file count is only known once the key has opened it.
 */
export const remoteBackups = [
  { name: 'Mum’s old MacBook', last: 'Last backup 3 weeks ago', recoverable: true, files: 48_210, sources: ['/Users/me/Documents', '/Users/me/Pictures'] },
  { name: 'Studio iMac', last: 'Last backup yesterday', recoverable: true, files: 121_904, sources: ['/Users/me'] },
  { name: 'Work laptop', last: 'Last backup in March', recoverable: false, files: 0, sources: [] },
];

/** The computers on a Backblaze account (`restore-account`, which can’t read one with a private encryption key). */
export const backblazeComputers: typeof remoteBackups = [
  { name: 'Mum’s old MacBook', last: 'Last backup 3 weeks ago', recoverable: true, files: 48_210, sources: ['/Users/me/Documents', '/Users/me/Pictures'] },
  { name: 'Office PC', last: 'Last backup yesterday', recoverable: true, files: 86_377, sources: ['/Users/me'] },
  { name: 'Work laptop', last: 'Last backup in March', recoverable: false, files: 0, sources: [] },
];

export const FOLDER_SUGGESTIONS = ['~/Documents', '/Volumes/Photos SSD', '~/Pictures', '/Volumes/Scratch'];

class SetupStore {
  /** Which platform's Settings window has the setup sheet up. */
  sheetOn = $state<string | null>(null);
  step = $state<SetupStepId>('welcome');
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
  /** Restore: the chosen backup on the account, and its recovery key as typed. */
  remote = $state(remoteBackups[0].name);
  typedKey = $state('');
  intent = $state<Intent>('backup');
  /** The official Backblaze app was found on this computer. */
  backblazeApp = $state(false);
  /** Takeover: the existing backup has been read and can be carried on. */
  takeoverChecked = $state(false);
  /** Windows: why the takeover check stopped (permission declined, the Backblaze app still running). */
  takeoverProblem = $state<{ message: string; declined: boolean } | null>(null);
  /** Windows: the elevated helper is running, so Windows already gave permission and the next command shows no shield. */
  elevated = $state(false);
  /** Where the folders step goes once the backup has started: the end, or Windows' “Keep Glaze in view”. */
  private afterFinish: 'done' | 'keep-in-view' = 'done';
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
  /** What can be restored from: the account’s computers (Backblaze) or backups (Glaze server). */
  get remotes() { return this.isBackblaze ? backblazeComputers : remoteBackups; }
  get chosen() { return this.remotes.find((b) => b.name === this.remote) ?? this.remotes[0]; }
  /** 32 base32 characters, however they are spaced. */
  get canUnlock() { return /^[A-Z2-7]{32}$/i.test(this.typedKey.replace(/[\s-]/g, '')) && !this.busy; }

  /** Leave the welcome screen: takeover has its own steps, everything else signs in. */
  continueFromWelcome() {
    this.error = null;
    if (this.intent === 'takeover') { this.step = 'takeover'; return; }
    this.purpose = this.intent === 'backup' ? 'setup' : 'restore';
    this.step = 'signin';
  }

  backToWelcome() {
    this.clear(); this.busy = false; this.error = null; this.password = ''; this.typedKey = '';
    this.takeoverChecked = false; this.takeoverProblem = null; this.purpose = 'setup'; this.step = 'welcome';
  }

  /** `bzclient inherit --dry-run` first, then `bzclient inherit` once the Backblaze app is stopped; then the folders. */
  advanceTakeover() {
    if (this.busy) return;
    this.busy = true;
    this.takeoverProblem = null;
    this.later(1200, () => {
      this.busy = false;
      this.elevated = true;
      if (this.takeoverChecked) { this.choice = 'backblaze'; this.step = 'folders'; } else this.takeoverChecked = true;
    });
  }

  /** A key starting “AAAA” is rejected in the mock. */
  unlock() {
    if (!this.canUnlock) return;
    this.error = null;
    this.busy = true;
    this.later(1200, () => {
      this.busy = false;
      if (/^aaaa/i.test(this.typedKey.trim())) { this.error = 'That key doesn’t open this backup. Check it and try again.'; return; }
      this.openRemote();
    });
  }

  /** The chosen backup is readable: show its files, or (replacing a computer) choose where they go. */
  openRemote() {
    if (this.intent === 'restore') { this.step = 'done'; return; }
    this.folders = this.chosen.sources.map((s) => s.replace(/^\/Users\/me/, '~'));
    this.step = 'folders';
  }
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
      this.elevated = true;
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
    if (this.purpose === 'restore') { this.remote = this.remotes[0].name; this.step = 'pick'; return; }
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

  /** `next` is where the backup goes once it has started: closing, or (Windows) the “Keep Glaze in view” step. */
  continueFromFolders(next: 'done' | 'keep-in-view' = 'done') {
    if (!this.folders.length) { this.error = 'Choose at least one folder to back up.'; return; }
    this.error = null;
    this.afterFinish = next;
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
    this.closePrompt = false; this.step = 'welcome'; this.purpose = 'setup';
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
    else if (mode === 'new-key') this.step = 'new-key-intro';
    else this.step = mode ? 'signin' : 'welcome';
    this.intent = this.backblazeApp ? 'takeover' : 'backup';
    this.takeoverChecked = false; this.takeoverProblem = null; this.elevated = false;
  }

  /** Design: “Add Backup…”, or “Copy to Another Destination…” with that backup’s folders filled in. */
  startAdd(copyFrom?: string) {
    // One recovery key can be waiting at a time, so finish that one first.
    if (store.pendingKey) { this.openFor(null); return; }
    this.reset();
    this.purpose = 'add';
    this.step = 'signin';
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
      } else if (this.purpose === 'restore') {
        // On a computer with nothing set up, the sheet's `done` shows the first backup instead.
        if (store.report.backups.some((b) => b.registered)) {
          store.addBackup({
            name: this.remote, destination: this.choice, server: this.serverURL.trim(), account: this.email.trim(),
            sources: this.folders.map((f) => f.replace(/^~/, '/Users/me')),
          });
        }
      } else store.foldersSaved(this.folders.map((f) => f.replace(/^~/, '/Users/me')), this.target?.name);
      this.elevated = true;
      this.step = this.afterFinish;
    });
  }

  reset() {
    this.clear();
    this.step = 'welcome';
    this.purpose = 'setup'; this.closePrompt = false;
    this.choice = 'backblaze';
    this.name = '';
    this.serverURL = ''; this.email = ''; this.password = ''; this.answer = ''; this.codeResent = false;
    this.folders = ['~'];
    this.recoveryConfirmed = false; this.recoveryWarning = null;
    this.error = null; this.busy = false; this.finishStatus = '';
    this.remote = remoteBackups[0].name; this.typedKey = '';
    this.intent = 'backup'; this.backblazeApp = false; this.takeoverChecked = false;
    this.takeoverProblem = null; this.elevated = false; this.afterFinish = 'done';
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
    this.choice = ['welcome', 'welcome-takeover', 'takeover', 'takeover-declined', 'takeover-running', 'keep-in-view', 'signin', 'password-error', 'code-sms'].includes(id) ? 'backblaze' : 'glaze';
    this.backblazeApp = ['welcome-takeover', 'takeover', 'takeover-declined', 'takeover-running'].includes(id);
    this.takeoverProblem = null;
    // Windows: Windows has been asked for permission once the sign-in or the takeover check has run.
    this.elevated = !['welcome', 'welcome-takeover', 'takeover', 'takeover-declined', 'signin', 'password-error', 'finish-folders', 'new-key-intro', 'add-signin'].includes(id);
    this.intent = this.backblazeApp ? 'takeover' : 'backup';
    this.takeoverChecked = false;
    this.name = '';
    this.serverURL = 'https://backup.example.com';
    this.email = this.email || 'mum@example.com';
    this.folders = ['~', '/Volumes/Photos SSD/Family'];
    this.purpose = 'setup';
    this.remote = remoteBackups[0].name; this.typedKey = '';
    if (id.startsWith('restore-') || id.startsWith('replace-')) {
      const [intent, step] = id.split('-') as ['restore' | 'replace', SetupStepId];
      this.intent = intent; this.purpose = 'restore'; this.choice = 'glaze'; this.step = step;
      if (step === 'folders') this.folders = ['~/Documents', '~/Pictures'];
      if (id.endsWith('error')) { this.typedKey = 'AAAA-EFGH-IJKL-MNOP-QRST-UVWX-YZ23-4567'; this.error = 'That key doesn’t open this backup. Check it and try again.'; }
      return;
    }
    switch (id) {
      case 'welcome':
      case 'welcome-takeover': this.step = 'welcome'; break;
      case 'takeover-declined':
        this.step = 'takeover';
        this.takeoverProblem = { message: 'Windows didn’t give Glaze permission. Select Check backup and choose Yes when Windows asks.', declined: true };
        break;
      case 'takeover-running':
        this.step = 'takeover'; this.takeoverChecked = true;
        this.takeoverProblem = { message: 'The Backblaze app is still running. Exit it from the system tray, then try again.', declined: false };
        break;
      case 'keep-in-view': this.step = 'keep-in-view'; this.folders = ['~']; break;
      case 'add-signin':
        this.purpose = 'add'; this.step = 'signin'; this.serverURL = 'https://offsite.example.com'; this.name = 'Photos offsite'; this.folders = [];
        break;
      case 'add-folders':
        this.purpose = 'add'; this.step = 'folders'; this.serverURL = 'https://offsite.example.com'; this.name = 'Photos offsite'; this.folders = ['~/Pictures'];
        break;
      case 'finish-folders': this.purpose = 'finish'; this.step = 'folders'; this.folders = ['~']; break;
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
    if (this.step === 'welcome') return this.backblazeApp ? 'welcome-takeover' : 'welcome';
    if (this.step === 'keep-in-view') return 'keep-in-view';
    if (this.step === 'takeover' && this.takeoverProblem) return this.takeoverProblem.declined ? 'takeover-declined' : 'takeover-running';
    if (this.purpose === 'add' && (this.step === 'signin' || this.step === 'folders')) return `add-${this.step}`;
    if (this.purpose === 'restore') {
      if (this.step === 'folders') return 'replace-folders';
      if (this.step === 'unlock') return this.error ? 'restore-unlock-error' : 'restore-unlock';
      if (this.step === 'pick') return 'restore-pick';
      return `${this.intent}-signin`;
    }
    if (this.step === 'signin' && this.error) return 'password-error';
    if (this.step === 'code' && this.isBackblaze) return 'code-sms';
    if (this.step === 'code' && this.error) return 'code-error';
    if (this.step === 'folders' && this.busy) return 'finishing';
    if (this.step === 'folders' && this.purpose === 'finish') return 'finish-folders';
    if (this.step === 'new-key-intro') return 'new-key-intro';
    if (this.step === 'recovery-key' && this.purpose === 'new-key') return this.recoveryWarning ? 'new-key-warning' : 'new-key';
    return this.step;
  }
}

export const setup = new SetupStore();
