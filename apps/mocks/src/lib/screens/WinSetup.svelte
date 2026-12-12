<script lang="ts">
  /**
   * Windows setup, as the WinUI scaffold builds it (apps/glaze-windows: Setup/SetupWindow.xaml and one page per step; wording in
   * Glaze.Core/SetupContent.cs). It is a window of its own, fixed at 640 × 650 with Mica and the Windows App SDK title bar, not a
   * dialog over Settings. Each page has a title block (glyph, “Step 2 of 4” caption, title, subtitle), the page, and a footer band
   * with Back, the accent button and Cancel at the bottom right, as a Windows wizard has them.
   *
   * What differs from the other platforms, on purpose (windows-app.md): no Full Disk Access step; taking over, signing in, recording
   * the folders and making a new recovery key run an elevated helper, so the button that starts it carries the UAC shield and a
   * caption says Windows will ask once; the two-factor code is its own page; and a last “Keep Glaze in view” page, because Windows
   * hides a new tray icon in the overflow.
   */
  import { untrack } from 'svelte';
  import { Checkbox, ContentDialog, Group, Icon, InfoBar, ProgressRing, RadioButtons, Row, Toggle, UacShield } from '../ui';
  import { setup as s, type Intent } from '../model/setup.svelte';
  import { store } from '../model/store.svelte';
  import { backupsView } from '../model/backups.svelte';
  import { folderLabel, thisComputer } from '../model/platform';
  import { alsoIn, recoveryKeyRows } from '../model/contract';

  let { onclose }: { onclose: () => void } = $props();

  const p = 'windows';
  const step = $derived(s.step);
  const isAdd = $derived(s.purpose === 'add');
  /** The takeover has run: the folders page and the rest speak of a Backblaze upload that was carried on. */
  const tookOver = $derived(s.takeoverChecked && step !== 'takeover');
  const backblaze = $derived(tookOver || s.choice === 'backblaze');
  const finishing = $derived(step === 'folders' && s.busy);
  const serverHost = $derived((() => { try { return new URL(s.serverURL.trim()).host; } catch { return ''; } })());
  const backupName = $derived(isAdd ? s.name.trim() || s.defaultName : backupsView.selected ?? store.report.backups[0]?.name ?? thisComputer('windows').name);

  // ── Words (SetupText in SetupContent.cs) ────────────────────────────────────
  const intentTitle = (i: Intent) =>
    i === 'takeover' ? 'Take over from the Backblaze app' : i === 'backup' ? (s.backblazeApp ? 'Start a new backup' : 'Back up this computer')
      : i === 'restore' ? 'Restore files' : 'Replace a computer';
  const intentDetail = (i: Intent) =>
    i === 'takeover' ? 'Carry on this computer’s backup without uploading everything again.'
      : i === 'backup' ? (s.backblazeApp ? 'Upload everything again, beside the Backblaze app.' : 'Start a new backup.')
      : i === 'restore' ? 'Get files from any computer on your account. This computer isn’t backed up.'
      : 'Bring your old computer’s files here and carry on its backup.';
  const intents = $derived((['takeover', 'backup', 'restore', 'replace'] as Intent[])
    .filter((i) => i !== 'takeover' || s.backblazeApp)
    .map((i) => ({ value: i, label: intentTitle(i), detail: intentDetail(i) })));
  let notBuilt = $state(false);

  const challenge = (t: string) =>
    t === 'sms' ? 'We texted you a code' : t === 'email' ? 'We emailed you a code' : t === 'totp' ? 'Enter the 6-digit code from your authenticator app' : 'Enter your verification code';
  const question = $derived(backblaze ? 'What should Glaze upload?' : 'What should Glaze back up?');

  const head = $derived.by((): { glyph: string; title: string; sub: string } => {
    switch (step) {
      case 'welcome': return { glyph: 'cloud', title: 'Welcome to Glaze', sub: 'Glaze keeps a copy of your files in your Backblaze account or on your own server. You can also get files back from a backup you already have.' };
      case 'takeover': return { glyph: 'refresh', title: 'Take over from the Backblaze app', sub: 'No sign-in needed. Glaze reads the backup already on this computer and carries it on.' };
      case 'signin': return isAdd
        ? { glyph: 'plus', title: 'Add a backup', sub: 'Where should Glaze keep it? Your other backups carry on as they are.' }
        : { glyph: 'user', title: 'Back up this computer', sub: 'Where should Glaze keep your backup?' };
      case 'code': return { glyph: isAdd ? 'plus' : 'user', title: 'Verify your sign-in', sub: `${challenge(s.codeType)}.` };
      case 'recovery-key': return s.purpose === 'new-key'
        ? { glyph: 'key', title: 'Your new recovery key', sub: 'Your previous recovery key no longer works. Keep this one somewhere safe, like a password manager.' }
        : { glyph: 'key', title: 'Your recovery key', sub: 'Keep this somewhere safe, like a password manager. With your sign-in, it restores your files on a new computer.' };
      case 'new-key-intro': return { glyph: 'key', title: 'Create a new recovery key?', sub: 'Your current recovery key will stop working as soon as the new one is created. The new key is shown once, so have somewhere ready to save it.' };
      case 'folders':
        if (isAdd) return { glyph: 'folder', title: `What should go in “${backupName}”?`, sub: 'A folder can be in more than one backup, so you have a second copy somewhere else.' };
        if (tookOver) return { glyph: 'folder', title: question, sub: 'Files Backblaze already has aren’t sent again. Your whole home folder is a good start.' };
        if (s.purpose === 'finish') return { glyph: 'folder', title: question, sub: 'Your backup is registered, but no folders are chosen yet. Your whole home folder is a good start.' };
        return { glyph: 'folder', title: question, sub: 'Choose the folders to protect. Your whole home folder is a good start.' };
      case 'keep-in-view': return { glyph: 'pin', title: 'Keep Glaze in view', sub: 'Windows hides the icon of a new app in the overflow. Pin the Glaze icon to see how your backup is doing at a glance.' };
      default: return { glyph: 'cloud', title: '', sub: '' };
    }
  });

  /**
   * “Step 2 of 4”, counted along the path chosen on the welcome page: sign in, recovery key, folders, keep in view; or takeover,
   * folders, keep in view. No count on the welcome page or in the short side flows (add a backup, a new recovery key).
   */
  const progress = $derived.by((): string | null => {
    if (isAdd || s.purpose === 'new-key' || step === 'welcome' || step === 'done') return null;
    const path: string[] = [];
    if (s.purpose === 'setup') path.push(...(s.intent === 'takeover' || tookOver ? ['takeover'] : ['signin', 'recovery-key']));
    path.push('folders', 'keep-in-view');
    const i = path.indexOf(step === 'code' ? 'signin' : step);
    return i < 0 ? null : `Step ${i + 1} of ${path.length}`;
  });

  // ── Buttons (SetupContent.Buttons) ──────────────────────────────────────────
  const canGoBack = $derived(
    step === 'takeover' ? !s.busy : step === 'code' ? !s.busy : step === 'signin' ? s.purpose === 'setup' && !s.busy : false);
  /** The primary action starts a command that needs administrator rights, and the helper isn't running yet. */
  const asksWindows = $derived(!s.elevated && (
    (step === 'takeover' && !s.takeoverChecked) || step === 'signin' || (step === 'folders' && !finishing) || step === 'new-key-intro'));
  const nextLabel = $derived(
    step === 'takeover' ? (s.takeoverChecked ? 'Take over' : 'Check backup')
      : step === 'signin' ? 'Sign in'
      : step === 'recovery-key' ? (s.purpose === 'new-key' ? 'Done' : 'Next')
      : step === 'folders' ? (finishing ? 'Starting…' : backblaze ? 'Start upload' : 'Start backup')
      : step === 'new-key-intro' ? 'Create new key'
      : step === 'keep-in-view' ? 'Done' : 'Next');
  const nextEnabled = $derived(
    step === 'takeover' ? !s.busy : step === 'signin' ? s.canSignIn : step === 'code' ? s.canSubmitAnswer
      : step === 'recovery-key' ? s.canContinueRecovery : step === 'folders' ? s.folders.length > 0 && !s.busy
      : step === 'new-key-intro' ? !s.busy : true);
  const showCancel = $derived(step !== 'keep-in-view' && !finishing);
  const cancelEnabled = $derived(!(s.busy && (step === 'new-key-intro' || (step === 'takeover' && s.takeoverChecked))));
  /** A destructive button is never the default: Create new key is an ordinary button. */
  const destructive = $derived(step === 'new-key-intro');

  /** The caption above the footer: the shield note on a step whose button asks Windows for permission, or that it already did. */
  const note = $derived(
    asksWindows
      ? step === 'takeover' ? 'Windows will ask for permission once. Glaze needs administrator rights to read the Backblaze backup and to stop its service.'
        : step === 'signin' ? 'Windows will ask for permission once, when you sign in. Glaze needs administrator rights to set up its background service.'
        : step === 'folders' ? 'Windows will ask for permission once, when you start. Glaze needs administrator rights to record the folders for its background service.'
        : 'Windows will ask for permission once. Glaze needs administrator rights to change the backup’s keys.'
      : step === 'takeover' && s.takeoverChecked && s.elevated ? 'Windows has already given Glaze permission, so it won’t ask again.' : null);

  // ── Actions ────────────────────────────────────────────────────────────────
  function next() {
    if (!nextEnabled) return;
    switch (step) {
      case 'welcome':
        if (s.intent === 'restore' || s.intent === 'replace') notBuilt = true; else s.continueFromWelcome();
        break;
      case 'takeover': s.advanceTakeover(); break;
      case 'signin': s.signIn(); break;
      case 'code': s.submitCode(); break;
      case 'recovery-key': s.continueFromRecoveryKey(); break;
      case 'folders': s.continueFromFolders(isAdd ? 'done' : 'keep-in-view'); break;
      case 'new-key-intro': s.createNewKey(); break;
      case 'keep-in-view': finish(); break;
    }
  }
  function back() {
    if (!canGoBack) return;
    if (step === 'code') s.back(); else s.backToWelcome();
  }
  /** Cancel, Esc and the close button: asks first while a recovery key is unconfirmed. */
  function cancel() {
    if (step === 'keep-in-view') { finish(); return; }
    if (s.requestClose()) { s.keepUnfinished(); s.reset(); onclose(); }
  }
  function finish() {
    if (s.purpose === 'setup') store.completeSetup(s.choice);
    if (s.purpose === 'add') backupsView.selected = s.name.trim();
    s.reset();
    onclose();
  }
  function closeAnyway() { s.closeAnyway(); onclose(); }
  $effect(() => { if (step === 'done') untrack(finish); });

  const enter = (e: KeyboardEvent) => { if (e.key === 'Enter') next(); };

  let copied = $state(false);
  let saved = $state(false);
  async function copy() {
    try { await navigator.clipboard?.writeText(s.recoveryKey); } catch { /* the mock still says Copied */ }
    copied = true;
  }
  let startAtSignIn = $state(true);
  let sameOpen = $state(false);
</script>

<svelte:window onkeydown={(e) => {
  if (e.key !== 'Escape') return;
  if (s.closePrompt) s.showKeyAgain(); else if (showCancel && cancelEnabled) cancel();
}} />

<!-- “Set up Glaze”: the Windows App SDK TitleBar (icon, title, caption buttons) over Mica. -->
<div class="sheet wsetup" role="dialog" aria-label="Set up Glaze" inert={s.closePrompt}>
  <header class="titlebar">
    <Icon name="cloud" size={14} /><span>Set up Glaze</span>
    <div class="caption">
      <span><Icon name="minus" size={14} /></span><span class="off"><svg width="10" height="10" aria-hidden="true"><rect x=".5" y=".5" width="9" height="9" fill="none" stroke="currentColor" /></svg></span>
      <button class="close" aria-label="Close" onclick={cancel}><Icon name="x" size={14} /></button>
    </div>
  </header>

  <div class="head">
    <span class="glyph"><Icon name={head.glyph} size={32} /></span>
    <div class="titles">
      {#if progress}<span class="stepcount">{progress}</span>{/if}
      <h2>{head.title}</h2>
      <p>{head.sub}</p>
    </div>
  </div>

  <div class="page">
    {#if step === 'welcome'}
      {#if notBuilt}<InfoBar severity="informational" title="This isn’t built yet" message="For now, Glaze can only start a new backup." />{/if}
      <div class="rb">
        <span class="header">What would you like to do?</span>
        <RadioButtons label="What would you like to do?" value={s.intent} options={intents} onchange={(v) => { s.intent = v; notBuilt = false; }} />
      </div>

    {:else if step === 'takeover'}
      {#if s.takeoverProblem}<InfoBar severity="error" message={s.takeoverProblem.message} />{/if}
      <ol class="steps" aria-label="What taking over does">
        {#each [
          ['Check the existing backup', 'Glaze only reads it. Nothing changes yet.'],
          ['Stop the Backblaze service', 'Glaze turns off Backblaze’s background service. Only one app can run this backup.'],
          ['Take over', 'Files already uploaded aren’t sent again.'],
        ] as [title, detail], n (title)}
          {@const done = n === 0 && s.takeoverChecked}
          <li>
            <span class="marker" class:done>{#if done}<Icon name="check-circle" size={20} />{:else}{n + 1}{/if}</span>
            <span class="what"><span>{title}</span><small>{detail}</small></span>
          </li>
        {/each}
      </ol>
      {#if s.takeoverChecked}
        <Group title="Found on this computer">
          <Row title="Already uploaded">{#snippet trailing()}<span class="value">120,102 files, 412 GB</span>{/snippet}</Row>
          <Row title="Changed since">{#snippet trailing()}<span class="value">243 files, 1.3 GB</span>{/snippet}</Row>
        </Group>
      {/if}
      {#if s.busy}<p class="busy" role="status"><ProgressRing /><span>{s.takeoverChecked ? 'Taking over…' : 'Reading the backup…'}</span></p>{/if}

    {:else if step === 'signin'}
      {#if s.error}<InfoBar severity="error" message={s.error} />{/if}
      <RadioButtons label="Where should Glaze keep your backup?" value={s.choice} disabled={s.busy}
        onchange={(v) => { s.choice = v; s.error = null; }}
        options={[
          { value: 'backblaze', label: 'Backblaze', detail: `Upload to your Backblaze Personal Backup account.${!isAdd && s.backblazeApp ? ' This starts a new backup beside the Backblaze app. To replace the app, go back and choose Take over.' : ''}` },
          { value: 'glaze', label: 'My Glaze server', detail: 'Back up to a server you or someone you trust runs. Only you hold the key to your files.' },
        ]} />
      <a class="link" href={s.choice === 'glaze' ? 'https://github.com/kasparsd/glaze/blob/main/docs/apps/server.md' : 'https://www.backblaze.com/'} target="_blank" rel="noreferrer">{s.choice === 'glaze' ? 'How to set one up' : 'About Backblaze'}</a>
      <div class="fields">
        {#if s.choice === 'glaze'}
          <label class="field"><span>Server</span><input inputmode="url" placeholder="https://backup.example.com" bind:value={s.serverURL} disabled={s.busy} onkeydown={enter} /></label>
        {/if}
        <label class="field"><span>Email</span><input type="email" autocomplete="username" placeholder="name@example.com" bind:value={s.email} disabled={s.busy} onkeydown={enter} /></label>
        <label class="field"><span>Password</span><input type="password" autocomplete="current-password" placeholder="Required" bind:value={s.password} disabled={s.busy} onkeydown={enter} /></label>
        {#if isAdd}
          {#if s.nameTaken}<InfoBar severity="warning" message="You already have a backup with this name." />{/if}
          <label class="field"><span>Name</span><input placeholder={s.defaultName} bind:value={s.name} disabled={s.busy} onkeydown={enter} /></label>
        {/if}
      </div>
      {#if s.busy}<p class="busy" role="status"><ProgressRing /><span>Signing in…</span></p>{/if}

    {:else if step === 'code'}
      {#if s.error}<InfoBar severity="error" message={s.error} />{/if}
      <p class="who">Signing in as {s.email} to {backblaze ? 'Backblaze' : serverHost || 'your server'}.</p>
      <label class="field narrow"><span>Code</span><input inputmode="numeric" autocomplete="one-time-code" placeholder="6 digits" bind:value={s.answer} disabled={s.busy} onkeydown={enter} /></label>
      {#if s.codeType === 'sms'}
        <p class="resend">{#if s.codeResent}<span>Sent a new one.</span>{:else}<button class="link" disabled={s.busy} onclick={() => s.resendCode()}>Send a new code</button>{/if}</p>
      {/if}
      {#if s.busy}<p class="busy" role="status"><ProgressRing /><span>Checking…</span></p>{/if}

    {:else if step === 'recovery-key'}
      {#if s.recoveryWarning}<InfoBar severity="warning" message={s.recoveryWarning} />{/if}
      <div class="keycard" role="group" aria-label="Recovery key: {s.recoveryKey.replaceAll('-', ' ')}">
        {#each recoveryKeyRows(s.recoveryKey) as row, i (i)}<div>{row.join('   ')}</div>{/each}
      </div>
      <div class="pair">
        <button class="btn" onclick={copy}><Icon name={copied ? 'check' : 'copy'} size={16} />{copied ? 'Copied' : 'Copy'}</button>
        <button class="btn" onclick={() => (saved = true)}><Icon name={saved ? 'check' : 'save'} size={16} />{saved ? 'Saved' : 'Save as text…'}</button>
      </div>
      <label class="confirm">
        <Checkbox checked={s.recoveryConfirmed} onchange={(v) => (s.recoveryConfirmed = v)} label="I’ve saved my recovery key" />
        I’ve saved my recovery key
      </label>

    {:else if step === 'new-key-intro'}
      {#if s.error}<InfoBar severity="error" message={s.error} />{/if}
      <Group>
        <Row title="Backup">{#snippet trailing()}<span class="value">{backupName}</span>{/snippet}</Row>
      </Group>
      {#if s.busy}<p class="busy" role="status"><ProgressRing /><span>Creating your new recovery key…</span></p>{/if}

    {:else if step === 'folders'}
      {#if s.error}<InfoBar severity="error" message={s.error} />{/if}
      <h3>Folders</h3>
      {#if s.folders.length}
        <ul class="list" aria-label="Folders" class:locked={finishing}>
          {#each s.folders as path (path)}
            {@const also = isAdd ? alsoIn(path.replace(/^~/, '/Users/me'), store.report.backups) : null}
            <li>
              <Icon name="folder" size={18} />
              <span class="what"><span>{folderLabel(p, path)}</span>{#if also}<small>{also}</small>{/if}</span>
              <button class="btn" disabled={finishing} aria-label="Remove {folderLabel(p, path)}" onclick={() => s.removeFolder(path)}>Remove</button>
            </li>
          {/each}
        </ul>
      {:else}<p class="none">No folders chosen</p>{/if}
      <div class="pair left">
        <button class="btn" disabled={finishing} onclick={() => s.addFolder()}><Icon name="plus" size={16} />Add folder…</button>
        {#if isAdd && store.report.backups.length}
          <span class="menuhost">
            <button class="btn" disabled={finishing} aria-haspopup="menu" aria-expanded={sameOpen} onclick={() => (sameOpen = !sameOpen)}>Same folders as<Icon name="chevron-down" size={12} /></button>
            {#if sameOpen}
              <div class="menu" role="menu">
                {#each store.report.backups as b (b.name)}<button role="menuitem" onclick={() => { s.addFoldersFrom(b.name); sameOpen = false; }}>{b.name}</button>{/each}
              </div>
            {/if}
          </span>
        {/if}
      </div>
      {#if finishing}
        <p class="busy" role="status"><ProgressRing /><span>{s.finishStatus || 'Working…'}</span></p>
      {:else}
        <p class="more">{tookOver ? 'Glaze has taken over from the Backblaze app and uploads this backup now. Keep that app closed.' : backblaze ? 'Glaze uploads these folders to your Backblaze account.' : 'Glaze backs up in the background. You can close this window once it has started.'}</p>
      {/if}

    {:else if step === 'keep-in-view'}
      <p class="started">{tookOver ? 'Glaze has taken over from the Backblaze app and uploads this backup now. Keep that app closed.' : backblaze ? 'Glaze has started uploading your folders to your Backblaze account.' : 'Glaze has started backing up your folders.'}</p>
      <Group>
        <Row icon="info" title="How to pin the Glaze icon" subtitle="Select the arrow (^) at the right of the taskbar, then drag the Glaze icon out onto the taskbar." />
        <Row icon="settings" title="Taskbar settings" subtitle="Settings › Personalization › Taskbar › Other system tray icons. Turn Glaze on.">
          {#snippet trailing()}<button class="btn" onclick={() => {}}>Open taskbar settings</button>{/snippet}
        </Row>
      </Group>
      <div class="gap">
        <Group>
          <Row icon="power" title="Start Glaze when I sign in" subtitle="Backups run in the background whether or not this is on. It only starts the tray icon.">
            {#snippet trailing()}<Toggle checked={startAtSignIn} onchange={(v) => (startAtSignIn = v)} label="Start Glaze when I sign in" />{/snippet}
          </Row>
        </Group>
      </div>
    {/if}
  </div>

  {#if note}
    <div class="noterow">
      {#if asksWindows}<UacShield />{/if}
      <span>{note}</span>
    </div>
  {/if}

  <footer>
    {#if canGoBack}<button class="btn wide" onclick={back}>Back</button>{/if}
    <button class="btn wide" class:accent={!destructive} disabled={!nextEnabled} onclick={next} aria-label={asksWindows ? `${nextLabel}. Windows will ask for permission.` : undefined}>
      {#if asksWindows}<UacShield />{/if}{nextLabel}
    </button>
    {#if showCancel}<button class="btn wide" disabled={!cancelEnabled} onclick={cancel}>Cancel</button>{/if}
  </footer>

  {#if s.closePrompt}
    <!-- ContentDialog: Close anyway is the primary button but not the default; Cancel (the close button) is. -->
    <ContentDialog title="Your recovery key hasn’t been saved yet" primary="Close anyway" close="Cancel" defaultButton="close" onprimary={closeAnyway} onclose={() => s.showKeyAgain()}>
      <p class="dialogtext">Without it you can’t restore your files on a new computer. Select Cancel to go back to the key, or close now and find it under Show recovery key… in the Glaze tray menu until you’ve saved it.</p>
    </ContentDialog>
  {/if}
</div>

<style>
  .sheet {
    position: relative; width: 640px; height: 650px; box-sizing: border-box; display: flex; flex-direction: column; overflow: hidden;
    background: var(--bg-window); color: var(--text); border-radius: 8px; box-shadow: var(--shadow-window);
  }
  .titlebar { flex: none; height: 32px; display: flex; align-items: center; gap: 12px; padding-left: 16px; font-size: 12px; }
  .caption { margin-left: auto; display: flex; align-self: stretch; }
  .caption > span, .caption > button { width: 46px; display: grid; place-items: center; color: var(--text); border: 0; background: none; padding: 0; }
  .caption .off { color: var(--text-3); }
  .caption .close:hover { background: #c42b1c; color: #fff; }

  .head { flex: none; display: flex; gap: 16px; padding: 4px 32px 8px; }
  .glyph { flex: none; width: 32px; margin-top: 4px; color: var(--accent); display: grid; align-content: start; }
  .titles { min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .stepcount { font-size: 12px; color: var(--text-2); line-height: 16px; }
  h2 { margin: 0; font-size: 28px; line-height: 36px; font-weight: 600; }
  .titles p { margin: 2px 0 0; color: var(--text-2); }

  .page { flex: 1; min-height: 0; overflow: auto; padding: 22px 32px 16px; display: flex; flex-direction: column; gap: 12px; }
  .page > :global(.g-infobar) { flex: none; }
  .page h3 { margin: 0; font-size: 14px; font-weight: 600; }
  .rb { display: flex; flex-direction: column; gap: 8px; }
  .rb .header { line-height: 20px; }

  .link { align-self: flex-start; margin: -6px 0 0; padding: 0; border: 0; background: none; font: inherit; color: var(--accent); text-decoration: none; cursor: default; }
  .link:disabled { opacity: .5; }
  .fields { display: flex; flex-direction: column; gap: 8px; width: 400px; max-width: 100%; }
  .field { display: flex; flex-direction: column; gap: 4px; line-height: 20px; }
  .field.narrow { max-width: 240px; }
  .field input {
    box-sizing: border-box; min-height: 32px; padding: 4px 10px; border-radius: 4px; background: var(--control-bg); color: var(--text);
    border: 1px solid var(--control-border); border-bottom-color: var(--text-3); font: inherit; outline: none;
  }
  .field input:focus { border-bottom: 2px solid var(--accent); padding-bottom: 3px; }
  .field input::placeholder { color: var(--text-2); }
  .field input:disabled { opacity: .5; }
  .who { margin: 0; color: var(--text-2); }
  .resend { margin: -4px 0 0; color: var(--text-2); }
  .busy { display: flex; align-items: center; gap: 12px; margin: 0; color: var(--text-2); }

  .steps { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; }
  .steps li { display: flex; gap: 12px; align-items: flex-start; }
  .marker { flex: none; width: 24px; display: grid; place-items: center; font-weight: 600; color: var(--text-2); line-height: 20px; }
  .marker.done { color: var(--ok); }
  .what { display: flex; flex-direction: column; min-width: 0; }
  .what span { line-height: 20px; }
  .what small { font-size: 12px; line-height: 16px; color: var(--text-2); }
  .value { color: var(--text-2); }
  .page :global(.g-row) { min-height: 52px; }

  .keycard {
    padding: 16px 20px; border-radius: var(--r-md); background: var(--bg-group); box-shadow: 0 0 0 1px var(--border); text-align: center;
    font: 600 22px/36px Consolas, ui-monospace, monospace; user-select: text; white-space: pre;
  }
  .pair { display: flex; gap: 8px; justify-content: center; }
  .pair.left { justify-content: flex-start; }
  .confirm { display: flex; align-items: center; justify-content: center; gap: 8px; }

  .list { list-style: none; margin: 0; padding: 4px; display: flex; flex-direction: column; border-radius: 4px; background: var(--bg-group); box-shadow: 0 0 0 1px var(--border); max-height: 190px; overflow: auto; }
  .list.locked { opacity: .6; }
  .list li { display: flex; align-items: center; gap: 12px; padding: 6px 8px; }
  .list li .what { flex: 1; }
  .none { margin: 0; color: var(--text-2); }
  .more { margin: 0; color: var(--text-2); }
  .started { margin: 0 0 4px 1px; color: var(--text-2); }
  .gap { margin-top: 8px; }
  .menuhost { position: relative; }
  .menu { position: absolute; top: 36px; left: 0; z-index: 5; min-width: 180px; padding: 4px; border-radius: 8px; background: var(--popover-bg); box-shadow: var(--shadow-pop); display: flex; flex-direction: column; }
  .menu button { border: 0; background: none; color: var(--text); font: inherit; text-align: left; padding: 6px 12px; border-radius: 4px; cursor: default; }
  .menu button:hover { background: var(--bg-hover); }

  .noterow { flex: none; display: flex; align-items: flex-start; gap: 8px; padding: 4px 32px 10px; font-size: 12px; line-height: 16px; color: var(--text-2); }
  .noterow :global(.g-shield) { margin-top: 0; }
  .noterow span { max-width: 540px; }

  footer { flex: none; display: flex; justify-content: flex-end; gap: 8px; padding: 16px 32px; background: var(--bg-content); border-top: 1px solid var(--separator-strong); }
  .btn {
    display: inline-flex; align-items: center; justify-content: center; gap: 8px; min-height: 32px; padding: 0 12px; box-sizing: border-box;
    border: 1px solid var(--control-border); border-bottom-color: rgba(0,0,0,.16); border-radius: 4px; background: var(--control-bg); color: var(--text);
    font: inherit; white-space: nowrap; cursor: default;
  }
  .btn.wide { min-width: 96px; }
  .btn:disabled { background: var(--control-bg-disabled); color: var(--text-3); pointer-events: none; }
  .btn.accent { background: var(--accent); color: var(--accent-text); border-color: rgba(255,255,255,.08); border-bottom-color: rgba(0,0,0,.4); }
  .btn.accent:disabled { background: var(--accent-disabled); color: var(--accent-text-disabled); }
  .dialogtext { margin: 0; }
</style>
