<script lang="ts">
  /**
   * First-run setup, one step per screen. Mirrors the implemented flow
   * (apps/glaze-macos/Sources/GlazeUI/SetupView.swift), except that destination, email,
   * password and code are one sign-in page here (design): then recovery key (right after sign-in) and folders, which starts the backup and closes; plus resuming, changing folders and a new recovery key. Wording is Strings.swift via contract.ts.
   *
   * The desktops show it as a sheet over Settings (SetupSheet), which passes `oncancel`; the
   * app still uses its own window. The iOS companion embeds it. The sheet is design only.
   */
  import { untrack } from 'svelte';
  import { slide } from 'svelte/transition';
  import { AppIcon, Checkbox, Icon } from '../ui';
  import { setup, type SetupStepId } from '../model/setup.svelte';
  import { store } from '../model/store.svelte';
  import { backupsView } from '../model/backups.svelte';
  import { folderLabel, terms, usePlatform } from '../model/platform';
  import {
    alsoIn, challengePrompt, glazeChoiceTitle, newRecoveryKeyDetail, newRecoveryKeyExplanation, newRecoveryKeyTitle,
    recoveryKeyExplanation, recoveryKeyRows, serverPlaceholder, setupDoneDetailBackblaze,
  } from '../model/contract';

  let { viewer = false, onclose, oncancel }: { viewer?: boolean; onclose?: () => void; oncancel?: () => void } = $props();

  // The wording is the macOS app's; the other platforms only swap the OS words (Mac, menu bar).
  const p = usePlatform();
  const os = (text: string) => p === 'macos' ? text : text.replaceAll('new Mac', 'new computer').replaceAll('this Mac', 'this computer').replaceAll('your menu bar', `your ${terms[p].tray}`);

  // The iOS viewer has no folders or recovery key: it ends after sign-in.
  const step = $derived<SetupStepId>(viewer && ['folders', 'recovery-key'].includes(setup.step) ? 'done' : setup.step);
  const rotating = $derived(setup.purpose === 'new-key');

  const info = $derived.by((): { icon: string; title: string; sub: string } => {
    switch (step) {
      case 'signin':
      case 'code':
        if (viewer) return { icon: 'user', title: 'Sign in', sub: 'See the computers on your account.' };
        return setup.purpose === 'add'
          ? { icon: 'plus', title: 'Add a backup', sub: 'Where should Glaze keep it? Your other backups carry on as they are.' }
          : { icon: 'hard-drive', title: 'Set up Glaze', sub: 'Where should Glaze keep your backups?' };
      case 'folders':
        if (setup.purpose === 'edit-folders') return { icon: 'folder', title: 'Choose folders', sub: setup.isBackblaze ? 'Glaze uploads these folders. Changes apply to the next upload.' : 'Glaze backs up these folders. Changes apply to your next backup.' };
        if (setup.purpose === 'finish') return { icon: 'folder', title: 'What should Glaze back up?', sub: 'Your backup is registered, but no folders are chosen yet. Your whole home folder is a good start.' };
        if (setup.purpose === 'add') return { icon: 'folder', title: `What should go in “${setup.name.trim()}”?`, sub: 'A folder can be in more than one backup, so you have a second copy somewhere else.' };
        return { icon: 'folder', title: 'What should Glaze back up?', sub: 'Choose the folders to protect. Your whole home folder is a good start.' };
      case 'recovery-key': return rotating
        ? { icon: 'key', title: 'Your new recovery key', sub: os(newRecoveryKeyExplanation) }
        : { icon: 'key', title: 'Your recovery key', sub: os(recoveryKeyExplanation) };
      case 'new-key-intro': return { icon: 'key', title: newRecoveryKeyTitle, sub: newRecoveryKeyDetail };
      // Only the viewer has a last screen; elsewhere setup just closes.
      case 'done': return { icon: 'check-circle', title: "You're signed in.", sub: 'Your computers appear in the Computers tab.' };
    }
  });

  // The first screen introduces the app, so it shows the app icon (as SetupView.swift does).
  const signingIn = $derived(step === 'signin' || step === 'code');
  const welcome = $derived(setup.purpose === 'setup' && signingIn);
  /** The details can't change while a sign-in is under way. */
  const locked = $derived(step === 'code' || setup.busy);
  const submit = () => (step === 'code' ? setup.submitCode(viewer) : setup.signIn());
  const duration = matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 200;
  /** Radio group name, so two mocks on one page don't share a selection. */
  const name = `destination-${Math.random().toString(36).slice(2)}`;
  const destinations = $derived([
    {
      id: 'backblaze' as const, title: 'Backblaze',
      detail: `Upload to your Backblaze Personal Backup account. Experimental: keep the Backblaze app installed.${setup.purpose === 'add' ? ' Each backup counts as a separate computer, which may need its own license.' : ''}`,
      link: 'About Backblaze', href: 'https://www.backblaze.com/',
    },
    {
      id: 'glaze' as const, title: glazeChoiceTitle,
      detail: 'Back up to a server you or someone you trust runs. Only you hold the key to your files.',
      link: 'How to set one up', href: 'https://github.com/kasparsd/glaze/blob/main/docs/apps/server.md',
    },
  ]);

  let copied = $state(false);
  async function copy() {
    try { await navigator.clipboard?.writeText(setup.recoveryKey); } catch { /* the mock still says Copied */ }
    copied = true;
  }

  let saved = $state(false);
  function saveText() { saved = true; /* the app opens a save panel; the mock can only say so */ }

  function done() {
    if (setup.purpose === 'setup') store.completeSetup(setup.isBackblaze ? 'backblaze' : 'glaze');
    if (setup.purpose === 'add') backupsView.selected = setup.name.trim();
    setup.reset();
    onclose?.();
  }

  $effect(() => { if (step === 'done' && !viewer) untrack(done); });

  /** The backup is being started from the folders page. */
  const starting = $derived(step === 'folders' && setup.busy);
  const startLabel = $derived(setup.purpose === 'edit-folders' ? 'Save' : setup.isBackblaze ? 'Start Upload' : 'Start Backup');

  const enter = (fn: () => void) => (e: KeyboardEvent) => { if (e.key === 'Enter') fn(); };
</script>

<!-- HIG, Writing: an error sits next to what it is about, as plain text (no box), with a
     symbol so colour isn't the only signal. Errors are red; a caution is ordinary text. -->
{#snippet problem(text: string, caution = false)}
  <p class="problem" class:caution role="alert"><Icon name={caution ? 'alert-triangle' : 'alert-circle'} size={13} />{text}</p>
{/snippet}

{#snippet credentials()}
  {#if setup.error && step === 'signin'}{@render problem(setup.error)}{/if}
  {#if setup.nameTaken && step === 'signin'}{@render problem('You already have a backup with this name.')}{/if}
  <div class="lines">
    {#if !viewer && !setup.isBackblaze}
      <label class="line"><span>Server</span><input placeholder={serverPlaceholder} bind:value={setup.serverURL} disabled={locked} onkeydown={enter(submit)} /></label>
    {/if}
    <label class="line"><span>Email</span><input type="email" autocomplete="username" placeholder="you@example.com" bind:value={setup.email} disabled={locked} onkeydown={enter(submit)} /></label>
    <label class="line"><span>Password</span><input type="password" autocomplete="current-password" placeholder="Required" bind:value={setup.password} disabled={locked} onkeydown={enter(submit)} /></label>
    {#if setup.purpose === 'add'}
      <label class="line"><span>Name</span><input placeholder={setup.defaultName} aria-label="Backup name" bind:value={setup.name} disabled={locked} onkeydown={enter(submit)} /></label>
    {/if}
  </div>
  {#if step === 'code'}
    <!-- Shown once the server asks: whether there is a code, and what kind, isn't known before. -->
    <div class="twofactor" transition:slide={{ duration }}>
      {#if setup.error}{@render problem(setup.error)}{/if}
      <p class="note">
        {challengePrompt(setup.codeType)}.
        {#if setup.codeType === 'sms'}
          {#if setup.codeResent}Sent a new one.{:else}<button class="link" onclick={() => setup.resendCode()}>Send a new code</button>{/if}
        {/if}
      </p>
      <div class="lines">
        <!-- svelte-ignore a11y_autofocus -->
        <label class="line"><span>Code</span><input inputmode="numeric" autocomplete="one-time-code" placeholder="6 digits" aria-label="Code" autofocus bind:value={setup.answer} onkeydown={enter(submit)} /></label>
      </div>
    </div>
  {/if}
  {#if setup.busy}<p class="busy"><Icon name="refresh" size={14} />{step === 'code' ? 'Checking…' : 'Signing in…'}</p>{/if}
{/snippet}

<div class="setup">
  <header>
    {#if welcome}
      <AppIcon size={p === 'macos' ? 56 : 48} />
    {:else}
      <Icon name={info.icon} size={34} class={step === 'done' ? 'done' : ''} />
    {/if}
    <div>
      <h2>{info.title}</h2>
      <p>{info.sub}</p>
    </div>
  </header>

  <div class="content">
    {#if setup.error && !signingIn}{@render problem(setup.error)}{/if}
    {#if signingIn && viewer}
      {@render credentials()}
    {:else if signingIn}
      <div class="options" role="radiogroup" aria-label="Where to back up">
        {#each destinations as d (d.id)}
          <!-- Once a code is asked for, only the chosen one stays, to make room. -->
          {#if step === 'signin' || setup.choice === d.id}
            <div class="option" class:selected={setup.choice === d.id} transition:slide={{ duration }}>
              <label class="pick">
                <input type="radio" {name} value={d.id} bind:group={setup.choice} disabled={locked} />
                <span>
                  <strong>{d.title}</strong>
                  <small>{d.detail} <a href={d.href} target="_blank" rel="noreferrer">{d.link}</a></small>
                </span>
              </label>
              {#if setup.choice === d.id}
                <div class="creds" transition:slide={{ duration }}>{@render credentials()}</div>
              {/if}
            </div>
          {/if}
        {/each}
      </div>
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
            <button class="rm" disabled={starting} aria-label="Remove {folderLabel(p, path)}" onclick={() => setup.removeFolder(path)}><Icon name="minus" size={14} /></button>
          </li>
        {/each}
        {#if !setup.folders.length}<li class="none">No folders chosen</li>{/if}
      </ul>
      <div class="row2">
        <button class="btn" disabled={starting} onclick={() => setup.addFolder()}>Add Folder…</button>
        {#if setup.purpose === 'add'}
          <select class="btn" disabled={starting} aria-label="Same folders as" value="" onchange={(e) => { setup.addFoldersFrom(e.currentTarget.value); e.currentTarget.value = ''; }}>
            <option value="" disabled>Same Folders As…</option>
            {#each store.report.backups as b (b.name)}<option value={b.name}>{b.name}</option>{/each}
          </select>
        {/if}
      </div>
      {#if starting}
        <p class="busy" role="status"><Icon name="refresh" size={14} />{setup.finishStatus || 'Working…'}</p>
      {:else if setup.purpose !== 'edit-folders'}
        <p class="note">{setup.isBackblaze ? os(setupDoneDetailBackblaze) : `Glaze backs up in the background. Find it in the ${terms[p].tray}.`}</p>
      {/if}
    {:else if step === 'recovery-key'}
      {#if setup.recoveryWarning}{@render problem(setup.recoveryWarning, true)}{/if}
      <div class="key" aria-label="Recovery key: {setup.recoveryKey.replaceAll('-', ' ')}">
        {#each recoveryKeyRows(setup.recoveryKey) as row, i (i)}
          <div>{#each row as g (g)}<span>{g}</span>{/each}</div>
        {/each}
      </div>
      <div class="center row2">
        <button class="btn" onclick={copy}>{copied ? 'Copied' : 'Copy'}</button>
        <button class="btn" onclick={saveText}>{saved ? 'Saved' : 'Save as Text…'}</button>
      </div>
      <label class="confirm">
        <Checkbox checked={setup.recoveryConfirmed} onchange={(v) => (setup.recoveryConfirmed = v)} label="I've saved my recovery key" />
        I've saved my recovery key
      </label>
    {:else if step === 'new-key-intro'}
      {#if setup.busy}<p class="busy"><Icon name="refresh" size={14} />Creating your new recovery key…</p>{/if}
    {/if}
  </div>

  <footer>
    <!-- A sheet has no close button, so Cancel is on the left of every step before the end. -->
    <div>
      {#if oncancel && !starting && step !== 'done'}
        <button class="btn" disabled={step === 'new-key-intro' && setup.busy} onclick={oncancel}>Cancel</button>
      {:else if !oncancel && ((signingIn && setup.purpose === 'add') || (step === 'folders' && setup.purpose === 'edit-folders') || step === 'new-key-intro')}
        <button class="btn" disabled={setup.busy} onclick={done}>Cancel</button>
      {/if}
    </div>
    <div class="row2">
      {#if step === 'code'}
        <button class="btn" onclick={() => setup.back()}>Back</button>
      {/if}
      {#if step === 'signin'}
        <button class="btn primary" disabled={!setup.canSignIn} onclick={submit}>Sign In</button>
      {:else if step === 'code'}
        <button class="btn primary" disabled={!setup.canSubmitAnswer} onclick={submit}>Continue</button>
      {:else if step === 'folders'}
        <button class="btn primary" disabled={!setup.folders.length || starting} onclick={() => setup.continueFromFolders()}>{starting ? 'Starting…' : startLabel}</button>
      {:else if step === 'new-key-intro'}
        <button class="btn primary" disabled={setup.busy} onclick={() => setup.createNewKey()}>Create New Key</button>
      {:else if step === 'recovery-key'}
        <button class="btn primary" disabled={!setup.canContinueRecovery} onclick={() => setup.continueFromRecoveryKey()}>Continue</button>
      {:else if step === 'done' && viewer}
        <button class="btn primary" onclick={done}>Done</button>
      {/if}
    </div>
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

  .options { display: flex; flex-direction: column; gap: 8px; }
  .option { flex: none; border-radius: var(--r-md); background: var(--bg-group); box-shadow: inset 0 0 0 1px var(--border); }
  .option.selected { box-shadow: inset 0 0 0 1.5px var(--accent); }
  .pick { display: flex; align-items: flex-start; gap: 10px; padding: 10px 12px; }
  .pick input { margin: 2px 0 0; accent-color: var(--accent); }
  .pick span { display: flex; flex-direction: column; gap: 2px; font-size: 13px; }
  .pick small { font-size: 12px; color: var(--text-2); }
  .pick a { color: var(--accent); white-space: nowrap; }
  .creds { display: flex; flex-direction: column; gap: 6px; padding: 0 12px 10px 35px; }
  .twofactor { display: flex; flex-direction: column; gap: 6px; }
  .lines { flex: none; border-radius: var(--r-md); background: var(--control-bg); box-shadow: inset 0 0 0 1px var(--border); padding: 0 10px; }
  .line { display: flex; align-items: center; justify-content: space-between; gap: 12px; min-height: 32px; font-size: 13px; }
  .line + .line { border-top: 1px solid var(--separator); }
  .line > span { flex: none; }
  .line input { flex: 1; min-width: 0; border: 0; background: none; padding: 4px 0; font: inherit; text-align: right; color: var(--text); outline: none; }
  .line:focus-within { box-shadow: 0 1px 0 var(--accent); }
  .line input::placeholder { color: var(--text-3); }
  .line input:disabled { opacity: .55; }
  .note { margin: 0; padding: 0 10px; font-size: 12px; color: var(--text-2); }
  .link { border: 0; background: none; padding: 0; font: inherit; color: var(--accent); cursor: default; }
  .problem { display: flex; align-items: flex-start; gap: 5px; margin: 0; padding: 0 10px; font-size: 12px; color: var(--error); }
  .problem :global(.g-icon) { flex: none; margin-top: 1px; }
  .problem.caution { color: var(--text-2); }
  .problem.caution :global(.g-icon) { color: var(--warn); }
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
  .confirm { display: flex; align-items: center; gap: 8px; font-size: 13px; margin-top: 6px; }

  footer { display: flex; justify-content: space-between; align-items: center; padding-top: 14px; }
  .btn {
    font-size: 13px; padding: 5px 16px; border: 0; border-radius: 6px; cursor: default;
    background: var(--bg-selected); color: var(--text);
  }
  .btn.primary { background: var(--accent); color: var(--accent-text); font-weight: 500; }
  .btn:disabled { opacity: .4; pointer-events: none; }
  .content > .row2 { align-self: flex-start; }
  .content > .center { align-self: center; }

  /* macOS 26 (SetupView.swift): a tinted SF Symbol (no drawn disc), a grouped Form with a Picker
     for the destination, LabeledContent rows, standard bordered buttons;
     the primary is the default action. */
  :global(.p-macos) header > :global(.g-icon) { width: 40px; height: 40px; flex: none; color: var(--accent); }
  :global(.p-macos) header > :global(.g-icon.done) { color: var(--ok); }
  :global(.p-macos) h2 { font-size: 22px; }
  :global(.p-macos) header p { font-size: 13px; }
  :global(.p-macos) .folders, :global(.p-macos) .key { border-radius: var(--r-md); }
  :global(.p-macos) .btn { border-radius: 999px; padding: 6px 18px; background: var(--control-bg); box-shadow: 0 0 0 .5px var(--control-border), 0 1px 2px rgba(0,0,0,.1); }
  :global(.p-macos) .btn.primary { background: var(--accent); box-shadow: none; }

  :global(.p-ios) .btn { border-radius: 999px; padding: 10px 20px; }
  :global(.p-ios) .setup { padding: 0; background: transparent; }
  :global(.p-linux) .btn { border-radius: 8px; font-weight: 700; }
  :global(.p-windows) .btn { border-radius: 4px; }
</style>
