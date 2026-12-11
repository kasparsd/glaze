<script lang="ts">
  /**
   * First-run setup, one step per screen. Mirrors the implemented flow
   * (apps/glaze-macos/Sources/GlazeUI/SetupView.swift): destination, email, password,
   * code, recovery key (right after sign-in), folders, finishing, done; plus resuming, changing folders and a new recovery key. Wording is Strings.swift via contract.ts.
   *
   * macOS shows it in its own window (shells/macos/MacSetupWindow). Windows, Linux and the
   * iOS companion embed the same flow (design only: no native app yet).
   */
  import { AppIcon, Checkbox, Icon } from '../ui';
  import { setup, type SetupStepId } from '../model/setup.svelte';
  import { store } from '../model/store.svelte';
  import { folderLabel, terms, usePlatform } from '../model/platform';
  import {
    backblazeChoiceTitle, challengePrompt, glazeChoiceTitle, menuBarHint, newRecoveryKeyDetail, newRecoveryKeyExplanation,
    alsoIn, destinationName, newRecoveryKeyTitle, recoveryKeyExplanation, recoveryKeyRows, serverPlaceholder, setupDoneDetailBackblaze,
    setupDoneDetailGlaze, setupDoneTitle, setupDoneTitleBackblaze,
  } from '../model/contract';

  let { viewer = false, onclose }: { viewer?: boolean; onclose?: () => void } = $props();

  // The wording is the macOS app's; the other platforms only swap the OS words (Mac, menu bar).
  const p = usePlatform();
  const os = (text: string) => p === 'macos' ? text : text.replaceAll('new Mac', 'new computer').replaceAll('this Mac', 'this computer').replaceAll('your menu bar', `your ${terms[p].tray}`);

  // The iOS viewer has no folders, recovery key or finishing: it ends after sign-in.
  const step = $derived<SetupStepId>(viewer && ['folders', 'recovery-key', 'finishing'].includes(setup.step) ? 'done' : setup.step);
  const rotating = $derived(setup.purpose === 'new-key');

  const info = $derived.by((): { icon: string; title: string; sub: string } => {
    switch (step) {
      case 'destination': return setup.purpose === 'add'
        ? { icon: 'plus', title: 'Add a backup', sub: 'Name it and choose where Glaze should keep it. Your other backups carry on as they are.' }
        : { icon: 'hard-drive', title: 'Set up Glaze', sub: 'Where should Glaze keep your backups?' };
      case 'email': return { icon: 'user', title: 'Sign in', sub: 'Enter the email address of your account.' };
      case 'password': return { icon: 'lock', title: 'Your password', sub: 'Enter the password for your account.' };
      case 'code': return { icon: 'shield-check', title: 'Verification code', sub: challengePrompt(setup.codeType) };
      case 'folders':
        if (setup.purpose === 'edit-folders') return { icon: 'folder', title: 'Choose folders', sub: setup.isBackblaze ? 'Glaze uploads these folders. Changes apply to the next upload.' : 'Glaze backs up these folders. Changes apply to your next backup.' };
        if (setup.purpose === 'finish') return { icon: 'folder', title: 'What should Glaze back up?', sub: 'Your backup is registered, but no folders are chosen yet. Your whole home folder is a good start.' };
        if (setup.purpose === 'add') return { icon: 'folder', title: `What should go in “${setup.name.trim()}”?`, sub: 'A folder can be in more than one backup, so you have a second copy somewhere else.' };
        return { icon: 'folder', title: 'What should Glaze back up?', sub: 'Choose the folders to protect. Your whole home folder is a good start.' };
      case 'recovery-key': return rotating
        ? { icon: 'key', title: 'Your new recovery key', sub: os(newRecoveryKeyExplanation) }
        : { icon: 'key', title: 'Your recovery key', sub: os(recoveryKeyExplanation) };
      case 'new-key-intro': return { icon: 'key', title: newRecoveryKeyTitle, sub: newRecoveryKeyDetail };
      case 'finishing': return { icon: 'refresh', title: 'Almost there', sub: 'Getting everything ready.' };
      case 'done':
        if (viewer) return { icon: 'check-circle', title: "You're signed in.", sub: 'Your computers appear in the Computers tab.' };
        if (setup.purpose === 'edit-folders') return { icon: 'check-circle', title: 'Folders updated', sub: setup.isBackblaze ? 'Glaze will upload the new folders in the background.' : 'Glaze will back up the new folders in the background.' };
        if (setup.purpose === 'new-key') return { icon: 'check-circle', title: 'Recovery key saved', sub: 'Your previous recovery key no longer works. Keep this one somewhere safe.' };
        return setup.isBackblaze
          ? { icon: 'info', title: setupDoneTitleBackblaze, sub: os(setupDoneDetailBackblaze) }
          : { icon: 'check-circle', title: setupDoneTitle, sub: os(setupDoneDetailGlaze) };
    }
  });

  // The first screen introduces the app, so it shows the app icon (as SetupView.swift does).
  const welcome = $derived(setup.purpose === 'setup' && (step === 'destination' || (viewer && step === 'email')));

  let copied = $state(false);
  async function copy() {
    try { await navigator.clipboard?.writeText(setup.recoveryKey); } catch { /* the mock still says Copied */ }
    copied = true;
  }

  let saved = $state(false);
  function saveText() { saved = true; /* the app opens a save panel; the mock can only say so */ }

  function done() {
    if (setup.purpose === 'setup') store.completeSetup(setup.isBackblaze ? 'backblaze' : 'glaze');
    setup.reset();
    onclose?.();
  }

  const enter = (fn: () => void) => (e: KeyboardEvent) => { if (e.key === 'Enter') fn(); };
</script>

<div class="setup">
  <header>
    {#if welcome}
      <AppIcon size={p === 'macos' ? 56 : 48} />
    {:else}
      <Icon name={info.icon} size={34} class={step === 'done' ? (setup.isBackblaze ? 'info' : 'done') : ''} />
    {/if}
    <div>
      <h2>{info.title}</h2>
      <p>{info.sub}</p>
    </div>
  </header>

  <div class="content">
    {#if step === 'destination'}
      {#if setup.purpose === 'add'}
        <input class="field" placeholder="Name, e.g. Photos offsite" aria-label="Backup name" bind:value={setup.name} />
        {#if setup.nameTaken}<p class="warnnote"><Icon name="alert-triangle" size={14} />You already have a backup with this name.</p>{/if}
      {/if}
      <div class="choices">
        <button class="choice" aria-pressed={setup.choice === 'glaze'} onclick={() => (setup.choice = 'glaze')}>
          <i class="radio" class:on={setup.choice === 'glaze'}></i>{glazeChoiceTitle}
        </button>
        {#if setup.choice === 'glaze'}
          <input class="field indent" placeholder={serverPlaceholder} aria-label="Server address" bind:value={setup.serverURL}
            onkeydown={enter(() => setup.continueFromDestination())} />
        {/if}
        <button class="choice" aria-pressed={setup.choice === 'backblaze'} onclick={() => (setup.choice = 'backblaze')}>
          <i class="radio" class:on={setup.choice === 'backblaze'}></i>{backblazeChoiceTitle}
        </button>
      </div>
      {#if setup.purpose === 'add' && setup.choice === 'backblaze'}
        <p class="busy">Backblaze lists each backup as a separate computer, which may need its own license.</p>
      {/if}
    {:else if step === 'email'}
      <input class="field" placeholder="Email" aria-label="Email" bind:value={setup.email} onkeydown={enter(() => setup.submitEmail())} />
      {#if setup.busy}<p class="busy"><Icon name="refresh" size={14} />Signing in…</p>{/if}
    {:else if step === 'password' || step === 'code'}
      <input class="field" type={step === 'password' ? 'password' : 'text'} placeholder={step === 'password' ? 'Password' : 'Code'}
        aria-label={step === 'password' ? 'Password' : 'Code'} bind:value={setup.answer} onkeydown={enter(() => setup.submitAnswer(viewer))} />
      {#if setup.busy}<p class="busy"><Icon name="refresh" size={14} />Checking…</p>{/if}
    {:else if step === 'folders'}
      <ul class="folders">
        {#each setup.folders as path (path)}
          <li>
            <Icon name="folder" size={16} />
            <span>{folderLabel(p, path)}
              {#if setup.purpose === 'add'}
                {@const also = alsoIn(path.replace(/^~/, '/Users/me'), store.report.backups)}
                {#if also}<small>{also}</small>{/if}
              {/if}
            </span>
            <button class="rm" aria-label="Remove {folderLabel(p, path)}" onclick={() => setup.removeFolder(path)}><Icon name="minus" size={14} /></button>
          </li>
        {/each}
        {#if !setup.folders.length}<li class="none">No folders chosen</li>{/if}
      </ul>
      <div class="row2">
        <button class="btn" onclick={() => setup.addFolder()}>Add Folder…</button>
        {#if setup.purpose === 'add'}
          <select class="btn" aria-label="Same folders as" value="" onchange={(e) => { setup.addFoldersFrom(e.currentTarget.value); e.currentTarget.value = ''; }}>
            <option value="" disabled>Same Folders As…</option>
            {#each store.report.backups as b (b.name)}<option value={b.name}>{b.name}</option>{/each}
          </select>
        {/if}
      </div>
    {:else if step === 'recovery-key'}
      <div class="key" aria-label="Recovery key: {setup.recoveryKey.replaceAll('-', ' ')}">
        {#each recoveryKeyRows(setup.recoveryKey) as row, i (i)}
          <div>{#each row as g (g)}<span>{g}</span>{/each}</div>
        {/each}
      </div>
      <div class="center row2">
        <button class="btn" onclick={copy}>{copied ? 'Copied' : 'Copy'}</button>
        <button class="btn" onclick={saveText}>{saved ? 'Saved' : 'Save as Text…'}</button>
      </div>
      {#if setup.recoveryWarning}<p class="warnnote"><Icon name="alert-triangle" size={14} />{setup.recoveryWarning}</p>{/if}
      <label class="confirm">
        <Checkbox checked={setup.recoveryConfirmed} onchange={(v) => (setup.recoveryConfirmed = v)} label="I've saved my recovery key" />
        I've saved my recovery key
      </label>
    {:else if step === 'new-key-intro'}
      {#if setup.busy}<p class="busy"><Icon name="refresh" size={14} />Creating your new recovery key…</p>{/if}
    {:else if step === 'done' && !viewer}
      <ul class="summary">
        {#if setup.purpose !== 'new-key'}
          <li><Icon name="folder" size={16} /><div><strong>{setup.isBackblaze ? 'Uploading' : 'Backing up'}</strong><span>{setup.folders.map((f) => folderLabel(p, f)).join(' · ')}</span></div></li>
          <li><Icon name="hard-drive" size={16} /><div><strong>{setup.isBackblaze ? 'Destination' : 'Server'}</strong><span>{setup.isBackblaze ? 'Backblaze' : setup.purpose === 'add' ? destinationName(store.report.backups[store.report.backups.length - 1]) : 'backup.example.com'}</span></div></li>
        {/if}
        {#if !setup.isBackblaze && setup.purpose !== 'edit-folders'}
          <li><Icon name="check-circle" size={16} class="ok" /><div><strong>Recovery key saved ✓</strong></div></li>
        {/if}
        <li><Icon name="monitor" size={16} /><div><strong>In the menu bar</strong><span>{os(menuBarHint)}</span></div></li>
      </ul>
    {:else if step === 'finishing'}
      {#if !setup.error}<p class="busy"><Icon name="refresh" size={14} />{setup.finishStatus || 'Working…'}</p>{/if}
    {/if}
  </div>

  {#if setup.error}
    <p class="err"><Icon name="alert-triangle" size={14} />{setup.error}</p>
  {/if}

  <footer>
    {#if step === 'destination'}
      {#if setup.purpose === 'add'}<button class="btn" onclick={done}>Cancel</button>{:else}<span></span>{/if}
      <button class="btn primary" disabled={!setup.canContinueDestination} onclick={() => setup.continueFromDestination()}>Continue</button>
    {:else if step === 'email'}
      <button class="btn" disabled={setup.busy} onclick={() => setup.back()}>Back</button>
      <button class="btn primary" disabled={!setup.canSubmitEmail} onclick={() => setup.submitEmail()}>Continue</button>
    {:else if step === 'password' || step === 'code'}
      <button class="btn" onclick={() => setup.back()}>Back</button>
      <button class="btn primary" disabled={!setup.canSubmitAnswer} onclick={() => setup.submitAnswer(viewer)}>Continue</button>
    {:else if step === 'folders'}
      {#if setup.purpose === 'edit-folders'}<button class="btn" onclick={done}>Cancel</button>{:else}<span></span>{/if}
      <button class="btn primary" disabled={!setup.folders.length} onclick={() => setup.continueFromFolders()}>{setup.purpose === 'edit-folders' ? 'Save' : 'Continue'}</button>
    {:else if step === 'new-key-intro'}
      <button class="btn" disabled={setup.busy} onclick={done}>Cancel</button>
      <button class="btn primary" disabled={setup.busy} onclick={() => setup.createNewKey()}>Create New Key</button>
    {:else if step === 'recovery-key'}
      <span></span>
      <button class="btn primary" disabled={!setup.canContinueRecovery} onclick={() => setup.continueFromRecoveryKey()}>Continue</button>
    {:else if step === 'finishing'}
      <span></span>
    {:else}
      <span></span>
      <button class="btn primary" onclick={done}>Done</button>
    {/if}
  </footer>
</div>

<style>
  .setup { display: flex; flex-direction: column; min-height: 100%; padding: 28px; background: var(--bg-window); }
  header { display: flex; align-items: flex-start; gap: 14px; }
  header > :global(.g-icon) { width: 40px; color: var(--accent); }
  header > :global(.g-icon.done) { color: var(--ok); }
  h2 { margin: 0 0 4px; font-size: 20px; font-weight: 600; }
  header p { margin: 0; font-size: 13px; color: var(--text-2); }
  .content { margin-top: 18px; flex: 1; display: flex; flex-direction: column; gap: 8px; min-height: 0; }

  .choices { display: flex; flex-direction: column; gap: 14px; }
  .choice { display: flex; align-items: baseline; gap: 8px; border: 0; background: none; padding: 0; font-size: 14px; text-align: left; cursor: default; }
  .radio { flex: none; width: 14px; height: 14px; border-radius: 50%; border: 1.5px solid var(--text-3); transform: translateY(2px); }
  .radio.on { border: 4.5px solid var(--accent); }
  .field {
    width: 100%; padding: 6px 8px; font-size: 14px; border-radius: 6px; outline: none;
    background: var(--control-bg); border: 1px solid var(--control-border); color: var(--text);
  }
  .field:focus { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
  .field::placeholder { color: var(--text-3); }
  .indent { width: calc(100% - 26px); margin-left: 26px; }
  .warnnote { display: flex; align-items: baseline; gap: 6px; margin: 0; font-size: 12px; }
  .warnnote :global(.g-icon) { color: var(--warn); flex: none; transform: translateY(2px); }
  .busy { display: flex; align-items: center; gap: 8px; margin: 0; font-size: 13px; color: var(--text-2); }

  .folders { list-style: none; margin: 0; padding: 0; border-radius: 8px; background: var(--bg-group); box-shadow: inset 0 0 0 1px var(--border); }
  .folders li { display: flex; align-items: center; gap: 8px; padding: 7px 10px; font-size: 13px; }
  .folders li + li { border-top: 1px solid var(--separator); }
  .folders li :global(.g-icon) { color: var(--accent); }
  .folders li span { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .folders small { display: block; font-size: 11px; color: var(--text-2); }
  .folders .none { color: var(--text-2); padding: 10px; }
  .rm { border: 1px solid var(--text-3); width: 16px; height: 16px; padding: 0; border-radius: 50%; display: grid; place-items: center; background: none; color: var(--text-2); cursor: default; }

  .key { padding: 16px 0; border-radius: 8px; background: var(--bg-group); display: flex; flex-direction: column; gap: 6px; align-items: center; }
  .key div { display: flex; gap: 14px; }
  .key span { font: 600 22px ui-monospace, "SF Mono", Menlo, monospace; }
  .center { align-self: center; }
  .row2 { display: flex; gap: 10px; }
  .summary { list-style: none; margin: 0; padding: 0; border-radius: 12px; background: var(--bg-group); box-shadow: inset 0 0 0 1px var(--border); }
  .summary li { display: flex; gap: 12px; align-items: baseline; padding: 9px 12px; font-size: 13px; }
  .summary li + li { border-top: 1px solid var(--separator); }
  .summary li > :global(.g-icon) { color: var(--text-2); flex: none; transform: translateY(2px); }
  .summary li > :global(.g-icon.ok) { color: var(--ok); }
  .summary div { display: flex; flex-direction: column; gap: 2px; }
  .summary span { color: var(--text-2); font-size: 12px; }
  .confirm { display: flex; align-items: center; gap: 8px; font-size: 13px; margin-top: 6px; }

  .err { display: flex; align-items: flex-start; gap: 6px; margin: 0 0 10px; font-size: 12px; }
  .err :global(.g-icon) { color: var(--warn); margin-top: 1px; }
  footer { display: flex; justify-content: space-between; align-items: center; }
  .btn {
    font-size: 13px; padding: 5px 16px; border: 0; border-radius: 6px; cursor: default;
    background: var(--bg-selected); color: var(--text);
  }
  .btn.primary { background: var(--accent); color: var(--accent-text); font-weight: 500; }
  .btn:disabled { opacity: .4; pointer-events: none; }
  .content > .row2 { align-self: flex-start; }
  .content > .center { align-self: center; }

  /* macOS 26 (SetupView.swift): a tinted SF Symbol (no drawn disc), a grouped Form with a Picker(.radioGroup)
     for the destination (radio on the right of each row), LabeledContent rows, standard bordered buttons;
     the primary is the default action. */
  :global(.p-macos) header > :global(.g-icon) { width: 40px; height: 40px; flex: none; color: var(--accent); }
  :global(.p-macos) header > :global(.g-icon.done) { color: var(--ok); }
  header > :global(.g-icon.info) { color: var(--accent); }
  :global(.p-macos) h2 { font-size: 22px; }
  :global(.p-macos) header p { font-size: 13px; }
  :global(.p-macos) .choices { gap: 0; border-radius: var(--r-md); background: var(--bg-group); box-shadow: inset 0 0 0 .5px var(--separator); padding: 2px 12px; }
  :global(.p-macos) .choice { justify-content: space-between; flex-direction: row-reverse; width: 100%; padding: 9px 0; align-items: center; font-size: 13px; }
  :global(.p-macos) .choice + :global(.field), :global(.p-macos) .choices > :global(.field) { margin: 4px 0 8px; width: 100%; }
  :global(.p-macos) .choices > .choice + .choice, :global(.p-macos) .choices > .field + .choice { border-top: 1px solid var(--separator); }
  :global(.p-macos) .radio { transform: none; }
  :global(.p-macos) .folders, :global(.p-macos) .key { border-radius: var(--r-md); }
  :global(.p-macos) .btn { border-radius: 999px; padding: 6px 18px; background: var(--control-bg); box-shadow: 0 0 0 .5px var(--control-border), 0 1px 2px rgba(0,0,0,.1); }
  :global(.p-macos) .btn.primary { background: var(--accent); box-shadow: none; }

  :global(.p-ios) .btn { border-radius: 999px; padding: 10px 20px; }
  :global(.p-ios) .setup { padding: 0; background: transparent; }
  :global(.p-linux) .btn { border-radius: 8px; font-weight: 700; }
  :global(.p-windows) .btn { border-radius: 4px; }
</style>
