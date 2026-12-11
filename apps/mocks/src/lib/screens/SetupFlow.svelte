<script lang="ts">
  /**
   * First-run setup, one step per screen. Mirrors the implemented flow
   * (apps/glaze-macos/Sources/GlazeUI/SetupView.swift); destination, email,
   * password and code are one sign-in page, then recovery key (right after sign-in) and folders, which starts the backup and closes; plus resuming, changing folders and a new recovery key. Wording is Strings.swift via contract.ts.
   *
   * The desktops show it over Settings (SetupSheet: a window on macOS), which passes `oncancel`; the iOS
   * companion embeds it. The radio buttons lead their labels and the sign-in fields sit under the
   * selected one (HIG: Radio buttons; Layout, indentation).
   *
   * First run opens with “What would you like to do?” (HIG: Onboarding), then the destination and
   * sign-in page is headed by that answer. The screen shows the full design; in the app only a new
   * backup is built, and continuing with takeover, restore or replace says it isn't built yet.
   */
  import { tick, untrack } from 'svelte';
  import { AppIcon, Checkbox, Icon } from '../ui';
  import { setup, type Intent, type SetupStepId } from '../model/setup.svelte';
  import { restore } from '../model/restore.svelte';
  import { store } from '../model/store.svelte';
  import { backupsView } from '../model/backups.svelte';
  import { buttonLabel, folderLabel, osText, terms, usePlatform } from '../model/platform';
  import {
    alsoIn, challengePrompt, glazeChoiceTitle, newRecoveryKeyDetail, newRecoveryKeyExplanation, newRecoveryKeyTitle,
    recoveryKeyExplanation, recoveryKeyRows, serverPlaceholder, setupDoneDetailBackblaze,
  } from '../model/contract';

  let { viewer = false, onclose, oncancel, onrestore }: {
    viewer?: boolean; onclose?: () => void; oncancel?: () => void;
    /** Show the files of the backup just unlocked. */
    onrestore?: () => void;
  } = $props();

  // The wording is the macOS app's; the other platforms only swap the OS words (Mac, menu bar).
  const p = usePlatform();
  const label = (text: string) => buttonLabel(p, text);
  const os = (text: string) => osText(p, text);
  /** Onboarding says “computer” everywhere, macOS included. */
  const machine = 'computer';
  /** The desktops put the sign-in fields under the selected radio button; iOS puts them after the group. */
  const nested = p !== 'ios';

  // The iOS viewer has no folders or recovery key: it ends after sign-in.
  const step = $derived<SetupStepId>(!viewer ? setup.step : ['folders', 'recovery-key'].includes(setup.step) ? 'done' : setup.step === 'welcome' ? 'signin' : setup.step);
  const rotating = $derived(setup.purpose === 'new-key');
  const restoring = $derived(setup.purpose === 'restore');
  const replacing = $derived(restoring && setup.intent === 'replace');
  /** First run, where the welcome screen came before this one. */
  const firstRun = $derived(!viewer && (setup.purpose === 'setup' || restoring));
  const mac = p === 'macos';
  const intentTitle: Record<Intent, string> = {
    backup: mac ? 'Back Up This Computer' : 'Back up this computer',
    takeover: mac ? 'Take Over from the Backblaze App' : 'Take over from the Backblaze app',
    restore: mac ? 'Restore Files' : 'Restore files',
    replace: mac ? 'Replace a Computer' : 'Replace a computer',
  };
  const intents = $derived<{ id: Intent; title: string; detail: string }[]>([
    ...(setup.backblazeApp
      ? [{ id: 'takeover' as const, title: 'Take over from the Backblaze app', detail: `Carry on this ${machine}’s backup without uploading everything again.` }]
      : []),
    // Always offered. Beside an existing backup it says what a second one costs.
    { id: 'backup', title: setup.backblazeApp ? 'Start a new backup' : `Back up this ${machine}`, detail: setup.backblazeApp ? 'Upload everything again as a separate computer, which may need its own license.' : 'Start a new backup.' },
    { id: 'restore', title: 'Restore files', detail: `Get files from any computer on your account. This ${machine} isn’t backed up.` },
    { id: 'replace', title: 'Replace a computer', detail: `Bring your old computer’s files here and carry on its backup.` },
  ]);

  const takeoverSteps = [
    { title: 'Check the existing backup', detail: 'Glaze only reads it. Nothing changes yet.' },
    { title: 'Stop the Backblaze app', detail: 'Quit it and turn off its login item. Only one app can run this backup.' },
    { title: 'Take over', detail: 'Files already uploaded aren’t sent again.' },
  ];

  const info = $derived.by((): { icon: string; title: string; sub: string } => {
    switch (step) {
      case 'welcome': return { icon: 'hard-drive', title: 'Welcome to Glaze', sub: mac ? 'Glaze keeps a copy of your files in your Backblaze account or on your own server. You can also get files back from a backup you already have.' : 'What would you like to do?' };
      case 'takeover': return { icon: 'refresh', title: intentTitle.takeover, sub: `No sign-in needed. Glaze reads the backup already on this ${mac ? 'Mac' : machine} and carries it on.` };
      case 'signin':
      case 'code':
        if (viewer) return { icon: 'user', title: 'Sign in', sub: 'See the computers on your account.' };
        if (restoring) return { icon: 'history', title: intentTitle[setup.intent], sub: replacing ? 'Where is your old computer’s backup?' : 'Where is your backup?' };
        if (setup.purpose === 'add') return { icon: 'plus', title: 'Add a backup', sub: 'Where should Glaze keep it? Your other backups carry on as they are.' };
        return { icon: 'hard-drive', title: intentTitle.backup, sub: 'Where should Glaze keep your backup?' };
      case 'pick': return setup.isBackblaze
        ? { icon: 'hard-drive', title: 'Which computer?', sub: 'These are the computers on your Backblaze account.' }
        : { icon: 'hard-drive', title: 'Which backup?', sub: 'These are the backups on your account.' };
      case 'unlock': return { icon: 'key', title: 'Enter the recovery key', sub: `The key you saved when “${setup.remote}” was set up. Without it the files can’t be read.` };
      case 'folders':
        if (setup.takeoverChecked) return { icon: 'folder', title: 'What should Glaze upload?', sub: 'Files Backblaze already has aren’t sent again. Your whole home folder is a good start.' };
        if (restoring) return { icon: 'folder', title: `Where should the files go?`, sub: `These folders were backed up from “${setup.remote}”. Choose where they live on this ${machine}.` };
        if (setup.purpose === 'edit-folders') return { icon: 'folder', title: 'Choose folders', sub: setup.isBackblaze ? 'Glaze uploads these folders. Changes apply to the next upload.' : 'Glaze backs up these folders. Changes apply to your next backup.' };
        if (setup.purpose === 'finish') return { icon: 'folder', title: setup.isBackblaze ? 'What should Glaze upload?' : 'What should Glaze back up?', sub: 'Your backup is registered, but no folders are chosen yet. Your whole home folder is a good start.' };
        if (setup.purpose === 'add') return { icon: 'folder', title: `What should go in “${setup.name.trim()}”?`, sub: 'A folder can be in more than one backup, so you have a second copy somewhere else.' };
        return { icon: 'folder', title: setup.isBackblaze ? 'What should Glaze upload?' : 'What should Glaze back up?', sub: 'Choose the folders to protect. Your whole home folder is a good start.' };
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
  const welcome = $derived(step === 'welcome');
  /** The details can't change while a sign-in is under way. */
  const locked = $derived(step === 'code' || setup.busy);
  const submit = () => (step === 'code' ? setup.submitCode(viewer) : setup.signIn());
  /** Radio group name, so two mocks on one page don't share a selection. */
  const name = `destination-${Math.random().toString(36).slice(2)}`;
  const destinations = $derived([
    {
      id: 'backblaze' as const, title: 'Backblaze',
      detail: viewer ? 'See the computers on your Backblaze account.' : restoring ? 'Get files back from a computer on your Backblaze account.' : `Upload to your Backblaze Personal Backup account. Experimental: keep the Backblaze app installed.${setup.purpose === 'add' || setup.backblazeApp ? ' Each backup counts as a separate computer, which may need its own license.' : ''}`,
      link: 'About Backblaze', href: 'https://www.backblaze.com/',
    },
    {
      id: 'glaze' as const, title: glazeChoiceTitle,
      detail: viewer ? 'See the computers on a server you or someone you trust runs.' : restoring ? 'Get files back from your own server. You’ll need your recovery key.' : 'Back up to a server you or someone you trust runs. Only you hold the key to your files.',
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
    if (setup.purpose === 'restore') {
      const files = setup.intent === 'restore';
      if (files) restore.borrowed = { name: setup.remote, sources: setup.chosen.sources };
      else if (!store.report.backups.some((b) => b.registered)) store.completeSetup(setup.choice);
      else backupsView.selected = setup.remote;
      setup.reset();
      onclose?.();
      if (files) onrestore?.();
      return;
    }
    if (setup.purpose === 'setup') store.completeSetup(setup.choice);
    if (setup.purpose === 'add') backupsView.selected = setup.name.trim();
    setup.reset();
    onclose?.();
  }

  $effect(() => { if (step === 'done' && !viewer) untrack(done); });

  /** The backup is being started from the folders page. */
  const starting = $derived(step === 'folders' && setup.busy);
  const startLabel = $derived(label(setup.purpose === 'edit-folders' ? 'Save' : setup.isBackblaze ? 'Start Upload' : 'Start Backup'));

  /**
   * In the sheet, each new step or error puts focus where the next keystroke goes: the first
   * empty field, else the primary button, else the first control. Return then does the obvious thing.
   */
  let root: HTMLElement | undefined = $state();
  $effect(() => {
    void [step, setup.error, setup.busy];
    if (!oncancel) return;
    tick().then(() => {
      const active = document.activeElement as HTMLElement | null;
      if (!root || (active && root.contains(active) && !(active as HTMLInputElement).disabled && !active.closest('footer'))) return;
      const empty = [...root.querySelectorAll<HTMLInputElement>('.content input:not([type=radio]):not(:disabled)')].find((i) => !i.value);
      const next = empty ?? root.querySelector<HTMLElement>('footer .primary:not(:disabled)')
        ?? root.querySelector<HTMLElement>('.content button:not(:disabled), .content input:not(:disabled)');
      next?.focus({ preventScroll: true });
    });
  });

  const enter = (fn: () => void) => (e: KeyboardEvent) => { if (e.key === 'Enter') fn(); };
</script>

<!-- HIG, Writing: an error sits next to what it is about, as plain text (no box), with a
     symbol so colour isn't the only signal. Errors are red; a caution is ordinary text. -->
{#snippet problem(text: string, caution = false)}
  <p class="problem" class:caution role="alert"><Icon name={caution ? 'alert-triangle' : 'alert-circle'} size={13} />{text}</p>
{/snippet}

{#snippet credentials()}
  <div class="lines">
    {#if setup.error && step === 'signin'}{@render problem(setup.error)}{/if}
    {#if setup.nameTaken && step === 'signin'}{@render problem('You already have a backup with this name.')}{/if}
    {#if !setup.isBackblaze}
      <label class="line"><span>Server</span><input placeholder={serverPlaceholder} bind:value={setup.serverURL} disabled={locked} onkeydown={enter(submit)} /></label>
    {/if}
    <label class="line"><span>Email</span><input type="email" autocomplete="username" placeholder="name@example.com" bind:value={setup.email} disabled={locked} onkeydown={enter(submit)} /></label>
    <label class="line"><span>Password</span><input type="password" autocomplete="current-password" placeholder="Required" bind:value={setup.password} disabled={locked} onkeydown={enter(submit)} /></label>
    {#if setup.purpose === 'add' && !viewer}
      <label class="line"><span>Name</span><input placeholder={setup.defaultName} aria-label="Backup name" bind:value={setup.name} disabled={locked} onkeydown={enter(submit)} /></label>
    {/if}
    <!-- Shown once the server asks: whether there is a code, and what kind, isn't known before. -->
    {#if step === 'code'}
      {#if setup.error}{@render problem(setup.error)}{/if}
      <p class="ask">
        <span>{challengePrompt(setup.codeType)}.</span>
        {#if setup.codeType === 'sms'}
          {#if setup.codeResent}<span>Sent a new one.</span>{:else}<button class="link" onclick={() => setup.resendCode()}>{label('Send a New Code')}</button>{/if}
        {/if}
      </p>
      <!-- svelte-ignore a11y_autofocus -->
      <label class="line"><span>Code</span><input inputmode="numeric" autocomplete="one-time-code" placeholder="6 digits" aria-label="Code" autofocus bind:value={setup.answer} onkeydown={enter(submit)} /></label>
    {/if}
    {#if setup.busy}<p class="busy" role="status"><Icon name="refresh" size={14} />{step === 'code' ? 'Checking…' : 'Signing in…'}</p>{/if}
  </div>
{/snippet}

<div class="setup" class:steady={firstRun && (welcome || signingIn || step === 'takeover')} bind:this={root}>
  <header>
    {#if welcome}
      <AppIcon size={mac ? 52 : 56} />
    {:else}
      <Icon name={info.icon} size={34} class={step === 'done' ? 'done' : ''} />
    {/if}
    <div>
      <h2>{info.title}</h2>
      <p>{info.sub}</p>
    </div>
  </header>

  <div class="content">
    {#if setup.error && !signingIn && step !== 'unlock'}{@render problem(setup.error)}{/if}
    {#if welcome && mac}
      <p class="question">What would you like to do?</p>
      <div class="plain" role="radiogroup" aria-label="What would you like to do?">
        {#each intents as i (i.id)}
          <label><input type="radio" name="{name}-intent" value={i.id} bind:group={setup.intent} />{i.title}</label>
        {/each}
      </div>
    {:else if welcome}
      <div class="choices" role="radiogroup" aria-label="What would you like to do?">
        {#each intents as i (i.id)}
          <label class="pick">
            <input type="radio" name="{name}-intent" value={i.id} bind:group={setup.intent} />
            <span><strong>{i.title}</strong><small>{i.detail}</small></span>
          </label>
        {/each}
      </div>
    {:else if step === 'takeover'}
      <ol class="lines takeover">
        {#each takeoverSteps as t, n (t.title)}
          {@const done = n === 0 && setup.takeoverChecked}
          <li>
            <span class="num" class:done aria-hidden="true">{done ? '✓' : n + 1}</span>
            <span><strong>{t.title}</strong><small>{t.detail}</small></span>
          </li>
        {/each}
      </ol>
      {#if setup.takeoverChecked}
        <p class="section">Found on This {mac ? 'Mac' : 'Computer'}</p>
        <div class="lines">
          <div class="line"><span>Already uploaded</span><span class="value">120,102 files, 412 GB</span></div>
          <div class="line"><span>Changed since</span><span class="value">243 files, 1.3 GB</span></div>
        </div>
      {/if}
      {#if setup.busy}<p class="busy" role="status"><Icon name="refresh" size={14} />{setup.takeoverChecked ? 'Taking over…' : 'Reading the backup…'}</p>{/if}
    {:else if signingIn}
      <div class="choices" role="radiogroup" aria-label={restoring ? 'Where your backup is' : 'Where to back up'}>
        {#each destinations as d (d.id)}
          <label class="pick">
            <input type="radio" {name} value={d.id} bind:group={setup.choice} disabled={locked} />
            <span><strong>{d.title}</strong><small>{d.detail}</small></span>
          </label>
          {#if nested && setup.choice === d.id}
            <div class="under">
              <a class="more" href={d.href} target="_blank" rel="noreferrer">{d.link}</a>
              {@render credentials()}
            </div>
          {/if}
        {/each}
      </div>
      {#if !nested}
        {#each destinations.filter((d) => d.id === setup.choice) as d (d.id)}
          <a class="more" href={d.href} target="_blank" rel="noreferrer">{d.link}</a>
        {/each}
        {@render credentials()}
      {/if}
    {:else if step === 'pick'}
      <div class="choices" role="radiogroup" aria-label="Backup to restore">
        {#each setup.remotes as b (b.name)}
          <label class="pick" class:off={!b.recoverable}>
            <input type="radio" name="{name}-remote" value={b.name} bind:group={setup.remote} disabled={!b.recoverable} />
            <span><strong>{b.name}</strong><small>{b.last}{b.recoverable ? '' : setup.isBackblaze ? '. It uses a private encryption key, which Glaze can’t restore yet.' : '. No recovery key was set up, so it can’t be restored.'}</small></span>
          </label>
        {/each}
      </div>
    {:else if step === 'unlock'}
      <div class="lines">
        {#if setup.error}{@render problem(setup.error)}{/if}
        <label class="line mono"><span>Recovery key</span><input placeholder="XXXX-XXXX-XXXX-…" spellcheck="false" autocapitalize="characters" autocomplete="off" bind:value={setup.typedKey} disabled={setup.busy} onkeydown={enter(() => setup.unlock())} /></label>
        {#if setup.busy}<p class="busy" role="status"><Icon name="refresh" size={14} />Reading the list of files…</p>{/if}
      </div>
    {:else if step === 'folders'}
      {#if mac}<p class="section">Folders</p>{/if}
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
            <button class="rm" disabled={starting} aria-label="Remove {folderLabel(p, path)}" onclick={() => setup.removeFolder(path)}>{#if mac}Remove{:else}<Icon name="minus" size={14} />{/if}</button>
          </li>
        {/each}
        {#if !setup.folders.length}<li class="none">No folders chosen</li>{/if}
        <li class="row2">
        <button class="btn" disabled={starting} onclick={() => setup.addFolder()}>{p === 'windows' ? 'Add folder' : 'Add Folder…'}</button>
        {#if setup.purpose === 'add'}
          <select class="btn" disabled={starting} aria-label="Same folders as" value="" onchange={(e) => { setup.addFoldersFrom(e.currentTarget.value); e.currentTarget.value = ''; }}>
            <option value="" disabled>{label('Same Folders As…')}</option>
            {#each store.report.backups as b (b.name)}<option value={b.name}>{b.name}</option>{/each}
          </select>
        {/if}
        </li>
      </ul>
      {#if starting}
        <p class="busy" role="status"><Icon name="refresh" size={14} />{setup.finishStatus || 'Working…'}</p>
      {:else if restoring}
        <p class="note">Glaze copies the files from “{setup.remote}” into these folders, then carries on its backup. Only do this if the old computer no longer backs up.</p>
      {:else if setup.purpose !== 'edit-folders'}
        <p class="note">{setup.takeoverChecked ? 'Glaze has taken over from the Backblaze app. Don’t start that app again: two apps would damage the backup.' : setup.isBackblaze ? os(setupDoneDetailBackblaze) : `Glaze backs up in the background. Find it in the ${terms[p].tray}.`}</p>
      {/if}
    {:else if step === 'recovery-key'}
      {#if setup.recoveryWarning}{@render problem(setup.recoveryWarning, true)}{/if}
      <div class="key" role="group" aria-label="Recovery key: {setup.recoveryKey.replaceAll('-', ' ')}">
        {#each recoveryKeyRows(setup.recoveryKey) as row, i (i)}
          <div>{#each row as g (g)}<span>{g}</span>{/each}</div>
        {/each}
      </div>
      <div class="center row2">
        <button class="btn" onclick={copy}>{copied ? 'Copied' : 'Copy'}</button>
        <button class="btn" onclick={saveText}>{saved ? 'Saved' : label('Save as Text…')}</button>
      </div>
      <label class="confirm">
        <Checkbox checked={setup.recoveryConfirmed} onchange={(v) => (setup.recoveryConfirmed = v)} label="I've saved my recovery key" />
        I've saved my recovery key
      </label>
    {:else if step === 'new-key-intro'}
      {#if setup.busy}<p class="busy" role="status"><Icon name="refresh" size={14} />Creating your new recovery key…</p>{/if}
    {/if}
  </div>

  <footer>
    <!-- A sheet has no close button, so Cancel is on the left of every step before the end. -->
    <div>
      {#if oncancel && !starting && step !== 'done'}
        <button class="btn" disabled={step === 'new-key-intro' && setup.busy} onclick={oncancel}>Cancel</button>
      {:else if !oncancel && !viewer && ((signingIn && setup.purpose === 'add') || (step === 'folders' && setup.purpose === 'edit-folders') || step === 'new-key-intro')}
        <button class="btn" disabled={setup.busy} onclick={done}>Cancel</button>
      {/if}
    </div>
    <div class="row2">
      {#if step === 'code'}
        <button class="btn" onclick={() => setup.back()}>Back</button>
      {:else if (step === 'signin' && firstRun) || step === 'takeover'}
        <button class="btn" disabled={setup.busy} onclick={() => setup.backToWelcome()}>Back</button>
      {:else if step === 'unlock'}
        <button class="btn" disabled={setup.busy} onclick={() => { setup.error = null; setup.step = 'pick'; }}>Back</button>
      {:else if step === 'folders' && restoring && !starting}
        <button class="btn" onclick={() => (setup.step = setup.isBackblaze ? 'pick' : 'unlock')}>Back</button>
      {/if}
      {#if step === 'welcome'}
        <button class="btn primary" onclick={() => setup.continueFromWelcome()}>Continue</button>
      {:else if step === 'takeover'}
        <button class="btn primary" disabled={setup.busy} onclick={() => setup.advanceTakeover()}>{label(setup.takeoverChecked ? 'Take Over' : 'Check Backup')}</button>
      {:else if step === 'signin'}
        <button class="btn primary" disabled={!setup.canSignIn} onclick={submit}>{label('Sign In')}</button>
      {:else if step === 'code'}
        <button class="btn primary" disabled={!setup.canSubmitAnswer} onclick={submit}>Continue</button>
      {:else if step === 'pick'}
        <!-- Backblaze needs no recovery key. -->
        {#if setup.isBackblaze}
          <button class="btn primary" onclick={() => setup.openRemote()}>{replacing ? 'Continue' : label('Browse Files')}</button>
        {:else}
          <button class="btn primary" onclick={() => { setup.error = null; setup.step = 'unlock'; }}>Continue</button>
        {/if}
      {:else if step === 'unlock'}
        <button class="btn primary" disabled={!setup.canUnlock} onclick={() => setup.unlock()}>Continue</button>
      {:else if step === 'folders'}
        <button class="btn primary" disabled={!setup.folders.length || starting} onclick={() => setup.continueFromFolders()}>{starting ? 'Starting…' : startLabel}</button>
      {:else if step === 'new-key-intro'}
        <!-- HIG, Buttons: a destructive button is never the default. -->
        <button class="btn danger" disabled={setup.busy} onclick={() => setup.createNewKey()}>{label('Create New Key')}</button>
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

  .choices, .lines { flex: none; border-radius: var(--r-md); background: var(--bg-group); box-shadow: inset 0 0 0 1px var(--border); padding: 0 10px; }
  .pick { display: flex; align-items: flex-start; gap: 10px; padding: 8px 0; }
  .pick + .pick { border-top: 1px solid var(--separator); }
  .pick input { margin: 2px 0 0; accent-color: var(--accent); color-scheme: light; }
  :global(.dark) .pick input { color-scheme: dark; }
  .pick span { flex: 1; display: flex; flex-direction: column; gap: 2px; font-size: 13px; }
  .pick strong { font-weight: 400; }
  .pick small { font-size: 12px; color: var(--text-2); }
  .more { align-self: flex-start; padding: 0 10px; margin-bottom: 6px; font-size: 12px; color: var(--accent); }
  .lines > :global(* + *) { border-top: 1px solid var(--separator); }
  .line { display: flex; align-items: center; justify-content: space-between; gap: 12px; min-height: 32px; font-size: 13px; }
  .line > span { flex: none; }
  .line input { flex: 1; min-width: 0; border: 0; background: none; padding: 4px 0; font: inherit; text-align: right; color: var(--text); outline: none; }
  .line:focus-within { box-shadow: 0 1px 0 var(--accent); }
  .line input::placeholder { color: var(--text-3); }
  .line input:disabled { opacity: .55; }
  .lines > .problem, .lines > .busy, .ask { min-height: 32px; margin: 0; padding: 0; align-items: center; }
  .ask { display: flex; justify-content: space-between; gap: 12px; font-size: 12px; color: var(--text-2); }
  .note { margin: 0; padding: 0 10px; font-size: 12px; color: var(--text-2); }
  /* One height for the first-run screens, so the buttons stay put. */
  :global(.sheet) > .setup.steady { min-height: 500px; }
  .pick.off { opacity: .55; }
  .takeover { list-style: none; margin: 0; }
  .takeover li { display: flex; gap: 10px; padding: 8px 0; font-size: 13px; }
  .takeover strong { display: block; font-weight: 400; }
  .takeover small { font-size: 12px; color: var(--text-2); }
  .takeover .num { flex: none; width: 15px; height: 15px; border-radius: 50%; box-shadow: inset 0 0 0 1px var(--text-3); display: grid; place-items: center; font-size: 10px; color: var(--text-2); }
  .takeover .num.done { background: var(--ok); box-shadow: none; color: #fff; }
  .value { color: var(--text-2); }
  .question { margin: 8px 0 0; font-size: 13px; }
  .plain label { display: flex; align-items: center; gap: 8px; padding: 3px 0; font-size: 13px; }
  .plain input { width: 14px; height: 14px; margin: 0; accent-color: var(--accent); }
  .mono input { font: 12px ui-monospace, "SF Mono", Menlo, monospace; text-transform: uppercase; }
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

  .section { margin: 8px 0 0; padding: 0 10px; font-size: 13px; font-weight: 600; }
  :global(.p-macos) .rm { border: 0; width: auto; height: auto; border-radius: 0; font: inherit; }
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
  .btn.danger { color: var(--error); }
  /* macOS draws a destructive bordered button like any other; the point is that it isn't the default. */
  :global(.p-macos) .btn.danger { color: var(--text); }
  .content > .row2 { align-self: flex-start; }
  .content > .center { align-self: center; }

  /* macOS 26: a tinted SF Symbol (no drawn disc), a plain radio group, the fields in a grouped form's
     inset box, standard bordered buttons; the primary is the default action. */
  /* Every page is headed the same way (icon, title, help text). One 40px margin for the whole
     window, so heading, content and buttons share both edges; the window is as tall as its page. */
  :global(.p-macos) .setup, :global(.p-macos .sheet) > .setup, :global(.p-macos .sheet) > .setup.steady { padding: 24px 40px 32px; min-height: 0; }
  :global(.p-macos) header { flex-direction: column; gap: 8px; }
  :global(.p-macos) header > :global(:first-child) { margin-bottom: 8px; }
  :global(.p-macos) header > :global(:not(.g-icon):first-child) { margin-top: 12px; }
  :global(.p-macos) .content { margin-top: 24px; }
  :global(.p-macos) .question { margin: 0 0 4px; }
  :global(.p-macos) footer { padding-top: 32px; }
  :global(.p-macos) .choices { background: none; box-shadow: none; padding: 0; }
  :global(.p-macos) .pick { gap: 8px; padding: 6px 0; }
  :global(.p-macos) .pick + .pick { border: 0; }
  :global(.p-macos) .pick input { width: 14px; height: 14px; }
  :global(.p-macos) .under { display: flex; flex-direction: column; gap: 8px; padding: 0 0 8px 22px; }
  :global(.p-macos) .under .more { padding: 0; margin: -4px 0 0; }
  :global(.p-macos) .note { padding: 0; }
  :global(.p-macos) header > :global(.g-icon) { width: 44px; height: 64px; flex: none; color: var(--accent); }
  :global(.p-macos) header > :global(.g-icon.done) { color: var(--ok); }
  :global(.p-macos) h2 { margin: 0; font-size: 22px; }
  :global(.p-macos) header p { font-size: 13px; }
  :global(.p-macos) .folders, :global(.p-macos) .key { border-radius: var(--r-md); }
  :global(.p-macos) .btn { border-radius: 999px; padding: 6px 18px; background: var(--control-bg); box-shadow: 0 0 0 .5px var(--control-border), 0 1px 2px rgba(0,0,0,.1); }
  :global(.p-macos) .btn.primary { background: var(--accent); box-shadow: none; }

  /* Windows (Fluent): boxed text fields with a stronger bottom edge, tight corners, and dialog
     buttons together at the right with the primary one first. */
  :global(.p-windows) .choices, :global(.p-windows) .folders, :global(.p-windows) .key { border-radius: 4px; }
  :global(.p-windows) .choices { background: none; box-shadow: none; padding: 0; }
  :global(.p-windows) .pick { padding: 5px 0; }
  :global(.p-windows) .pick + .pick { border: 0; }
  :global(.p-windows) .under { display: flex; flex-direction: column; gap: 8px; padding: 2px 0 8px 26px; }
  :global(.p-windows) .lines > :global(* + *) { border: 0; }
  :global(.p-windows) .lines { background: none; box-shadow: none; padding: 0; display: flex; flex-direction: column; gap: 8px; }
  :global(.p-windows) .line { flex-direction: column; align-items: stretch; gap: 3px; border: 0; box-shadow: none; }
  :global(.p-windows) .line input { flex: none; text-align: left; padding: 4px 8px; border-radius: 4px; background: var(--control-bg); border: 1px solid var(--control-border); border-bottom-color: var(--text-3); }
  :global(.p-windows) .line input:focus { border-bottom: 2px solid var(--accent); }
  :global(.p-windows) .note, :global(.p-windows) .more { padding: 0; }
  :global(.p-windows) footer { flex-direction: row-reverse; justify-content: flex-start; gap: 8px; }
  :global(.p-windows) footer .row2 { flex-direction: row-reverse; gap: 8px; }

  /* Linux (libadwaita): entry rows in a boxed list, the label small above the text. */
  :global(.p-linux) .choices, :global(.p-linux) .lines, :global(.p-linux) .folders, :global(.p-linux) .key { border-radius: 12px; }
  :global(.p-linux) .line { flex-direction: column; align-items: stretch; justify-content: center; gap: 0; padding: 3px 0; }
  :global(.p-linux) .line > span { font-size: 11px; color: var(--text-2); }
  :global(.p-linux) .line input { text-align: left; padding: 0; }
  /* The fields open inside the boxed list, under the selected row. */
  :global(.p-linux) .under { padding: 0 0 4px 24px; }
  :global(.p-linux) .under + .pick { border-top: 1px solid var(--separator); }
  :global(.p-linux) .under .more { display: inline-block; padding: 0; margin: -4px 0 4px; }
  :global(.p-linux) .under .lines { background: none; box-shadow: none; border-radius: 0; padding: 0; border-top: 1px solid var(--separator); }

  :global(.p-ios) .choices, :global(.p-ios) .lines { border-radius: 12px; }
  /* iOS has no radio buttons: the chosen row gets a checkmark. */
  :global(.p-ios) .pick input { appearance: none; order: 1; width: 18px; height: 18px; }
  :global(.p-ios) .pick input:checked::after { content: '✓'; color: var(--accent); font-size: 17px; font-weight: 600; line-height: 18px; }
  :global(.p-ios) .line { min-height: 40px; }
  :global(.p-ios) .btn { border-radius: 999px; padding: 10px 20px; }
  :global(.p-ios) .setup { padding: 0; background: transparent; }
  :global(.p-linux) .btn { border-radius: 8px; font-weight: 700; }
  :global(.p-windows) .btn { border-radius: 4px; }
</style>
