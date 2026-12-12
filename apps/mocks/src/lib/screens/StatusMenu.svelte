<script lang="ts">
  /**
   * The menu bar / tray menu. On macOS it mirrors the app's system menu
   * (apps/glaze-macos/Sources/GlazeUI/MenuView.swift): a headline, one line per backup, then the
   * state's primary action, Back Up Now, Pause, Restore Files…, Settings… and Quit. Windows and Linux (not built) show a panel with the same
   * information and commands in their own wording.
   */
  import { Icon } from '../ui';
  import type { Purpose } from '../model/setup.svelte';
  import { store } from '../model/store.svelte';
  import { license } from '../model/license.svelte';
  import { status } from '../model/status';
  import { menuLabels, thisComputer, usePlatform } from '../model/platform';
  import {
    absentDriveTexts, backupDetailLine, backupProblems, updateGlazeNote,
  } from '../model/contract';

  let { onsetup, onprivacy, onrestore, onbackups, onadd, onupdates, onlicense }: {
    onsetup?: (mode?: Purpose) => void; onprivacy?: () => void; onrestore?: () => void; onbackups?: (name?: string) => void; onadd?: () => void; onupdates?: () => void; onlicense?: () => void;
  } = $props();

  const p = usePlatform();
  const L = menuLabels(p);
  const s = $derived(status(p));
  const kind = $derived(s.health);
  const backups = $derived(store.report.backups.filter((b) => b.registered));
  const working = $derived(store.report.daemon.state === 'scanning' || store.report.daemon.state === 'uploading');
  const nowMs = $derived(store.now.getTime());
  const name = (n: string) => (p === 'macos' ? n : thisComputer(p === 'ios' ? 'macos' : p).name);
  /** The Windows flyout shows the backup's own name; only the default (this computer's) name is localised to this PC. */
  const winName = (n: string) => (n.startsWith('Mum') ? thisComputer('windows').name : n);
  /** With several backups, each backup's line opens it in Settings › Backups. */
  const several = $derived(p === 'macos' && backups.length > 1);
  const canRestore = $derived(store.report.backups.some((b) => b.registered && b.destination === 'glaze'));
  const quitKey = p === 'linux' ? 'Ctrl+Q' : '';

  /** The macOS menu's detail line: only when it says something the backup lines don't (MenuStatus.swift). */
  const macDetail = $derived.by(() => {
    if (['backed-up', 'uploaded-to-backblaze', 'backed-up-and-uploaded', 'needs-full-disk-access', 'daemon-stopped'].includes(kind)) return null;
    // The file counts are on the backup lines.
    if (kind === 'backing-up' || kind === 'first-backup') return s.detail.endsWith('left') ? null : s.detail;
    // The reason is already under a backup: say it once.
    if (kind === 'needs-attention' && backups.some((b) => backupProblems(b, working).some((t) => s.detail.includes(t)))) return null;
    return s.detail;
  });
  /** "Mum's MacBook · Backed up 5 minutes ago"; progress replaces the waiting count while it runs. */
  const progressLine = (b: (typeof backups)[number]) => {
    const line = backupDetailLine(b, nowMs);
    return working && b.pending > 0 && b.files > 0 ? `${line.split(' · ')[0]} · ${Math.floor(((b.files - b.pending) * 100) / b.files)}% done` : line;
  };
  const macLine = (b: (typeof backups)[number]) => `${b.name} · ${progressLine(b)}`;
  /** Problems the headline doesn't already name. */
  const macProblems = (b: (typeof backups)[number]) => backupProblems(b, working).filter((t) => t !== s.headline);

  function privacy() {
    // The app opens the setup window at its Full Disk Access page (the #/access lab, option D).
    store.message = { text: 'Opens the Full Disk Access page of the setup window', isError: false };
    onprivacy?.();
  }
</script>

{#snippet info(text: string, icon?: string)}
  <p class="info">{#if icon}<Icon name={icon} size={13} />{/if}<span>{text}</span></p>
{/snippet}
{#snippet item(text: string, run?: () => void, disabled = false, key = '', checked = false)}
  <button role="menuitem" class="item" {disabled} onclick={run}>
    <span class="tick">{checked ? '✓' : ''}</span>{text}{#if key}<kbd>{key}</kbd>{/if}
  </button>
{/snippet}

{#if p === 'macos'}
<div class="mac" role="menu">
  <!-- Trimmed menu (MenuView.swift, MenuStatus.swift): the headline, a detail line only when it adds something, one line per backup. -->
  {@render info(s.headline, s.icon)}
  {#if macDetail}{@render info(macDetail)}{/if}

  {#each backups as b (b.name)}
    {#if several}
      {@render item(macLine(b), () => onbackups?.(b.name))}
    {:else}
      {@render info(macLine(b))}
    {/if}
    {#each macProblems(b) as t (t)}{@render info(t, 'alert-triangle')}{/each}
    {#each absentDriveTexts(b) as t (t)}{@render info(t, 'hard-drive')}{/each}
  {/each}

  {#if store.updateNeeded}{@render info('Update Glaze to see everything (Settings › Updates)', 'download')}{/if}
  {#if store.message}{@render info(store.message.text, store.message.isError ? 'x-circle' : 'check-circle')}{/if}

  <hr />
  {#if kind === 'not-set-up'}{@render item(L.setUp, () => onsetup?.())}
  {:else if kind === 'needs-setup-finish'}{@render item(L.finishSetup, () => onsetup?.('finish'))}
  {:else if kind === 'moved'}{@render item(L.takeOver, () => store.takeOver())}
  {:else if kind === 'daemon-stopped'}{@render item(L.start, () => (store.incomplete ? onsetup?.('finish') : store.startService()), store.working)}
  {:else if kind === 'needs-full-disk-access'}{@render item(L.openPrivacy, privacy)}
  {:else if store.isPaused}{@render item(L.resume, () => store.togglePause(), !store.canAct)}
  {:else}{@render item(store.working ? L.working : L.backUpNow, () => store.backUpNow(), !store.canAct)}
  {/if}
  {#if kind === 'needs-full-disk-access'}{@render item(L.backUpNow, () => store.backUpNow(), !store.canAct)}{/if}
  {#if !['not-set-up', 'daemon-stopped', 'needs-setup-finish', 'moved'].includes(kind)}
    {@render item(L.pause, () => store.togglePause(), !store.canAct, '', store.isPaused)}
  {/if}
  {#if store.pendingKey}{@render item(L.showKey, () => onsetup?.('new-key'))}{/if}
  {@render item(L.restore, () => (onrestore ? onrestore() : store.restoreFile()), !canRestore)}
  <!-- Choose Folders…, New Recovery Key…, Open Logs…, Add Backup… and Manage Backups… are in Settings › Backups. Check for Updates… is in Settings › Updates; the menu has an update item only while one is waiting. -->

  <hr />
  <!-- docs/approach/licensing.md: a plain item just before Settings… while there is no supporter license; opens Settings › License. Only in the license scenarios here. -->
  {#if license.showsMenuLine(store.scenario)}{@render item('Unregistered · Support Glaze…', () => onlicense?.())}{/if}
  {@render item('Settings…', () => onbackups?.(), false, '⌘,')}
  {@render item(L.quit, undefined, false, '⌘Q')}
</div>
{:else if p === 'windows'}
<!-- Windows (WinUI scaffold: apps/glaze-windows/src/Glaze.App/Flyout/FlyoutWindow.xaml): a Subtitle headline, one block per
     backup, bordered Fluent buttons (accent for the primary one), and a footer on the layer colour with Settings and Exit Glaze. -->
{#snippet wbtn(icon: string, text: string, run?: () => void, disabled = false, accent = false)}
  <button class="wbtn" class:accent {disabled} onclick={run}><Icon name={icon} size={16} />{text}</button>
{/snippet}
<div class="wmenu">
  <header class="whead tone-{s.tone}">
    <Icon name={s.icon} size={28} />
    <div class="whead-text">
      <strong>{s.headline}</strong>
      <!-- MenuStatus.DetailOf: only what the headline and the backup lines don't already say. -->
      {#if macDetail}<span>{macDetail}</span>{/if}
    </div>
  </header>

  {#if backups.length}
    <hr class="wdiv" />
    <div class="wbackups">
      {#each backups as b (b.name)}
        <div class="wbackup">
          <div class="wname">
            <strong>{winName(b.name)}</strong>
            {#if b.destination === 'backblaze'}<span class="wcap">Backblaze</span>{/if}
          </div>
          <span class="wline">{progressLine(b)}</span>
          {#each macProblems(b) as t (t)}
            <span class="wnote"><Icon name="alert-triangle" size={14} class="warn" />{t}</span>
          {/each}
          {#each absentDriveTexts(b) as t (t)}
            <span class="wnote quiet"><Icon name="hard-drive" size={14} />{t}</span>
          {/each}
        </div>
      {/each}
    </div>
  {/if}

  {#if store.updateNeeded}<p class="wtext"><Icon name="download" size={14} />{updateGlazeNote}</p>{/if}
  {#if store.message}
    <p class="wtext" class:err={store.message.isError}>
      <Icon name={store.message.isError ? 'x-circle' : 'check-circle'} size={14} />{store.message.text}
    </p>
  {/if}

  <div class="wactions">
    {#if kind === 'not-set-up'}{@render wbtn('user-plus', L.setUp, () => onsetup?.(), false, true)}
    {:else if kind === 'needs-setup-finish'}{@render wbtn('list', L.finishSetup, () => onsetup?.('finish'), false, true)}
    {:else if kind === 'moved'}{@render wbtn('refresh', L.takeOver, () => store.takeOver(), false, true)}
    {:else if kind === 'daemon-stopped'}{@render wbtn('play', L.start, () => (store.incomplete ? onsetup?.('finish') : store.startService()), store.working, true)}
    {:else if kind === 'needs-full-disk-access'}{@render wbtn('shield', L.openPrivacy, privacy, false, true)}
    {:else if store.isPaused}{@render wbtn('play', L.resume, () => store.togglePause(), !store.canAct, true)}
    {:else}{@render wbtn('upload-bar', store.working ? L.working : L.backUpNow, () => store.backUpNow(), !store.canAct, true)}
    {/if}
    {#if kind === 'needs-full-disk-access'}{@render wbtn('upload-bar', L.backUpNow, () => store.backUpNow(), !store.canAct)}{/if}
    {#if !store.isPaused && !['not-set-up', 'daemon-stopped', 'needs-setup-finish', 'moved'].includes(kind)}{@render wbtn('pause-bars', L.pause, () => store.togglePause(), !store.canAct)}{/if}
    {@render wbtn('rotate-ccw', L.restore, () => (onrestore ? onrestore() : store.restoreFile()), !canRestore)}
    {#if store.pendingKey}{@render wbtn('key', L.showKey, () => onsetup?.('new-key'))}{/if}
  </div>
  <footer class="wfoot">
    {@render wbtn('settings', 'Settings', () => onbackups?.())}
    {@render wbtn('power', L.quit)}
  </footer>
</div>
{:else}
<div class="menu">
  <header class="tone-{s.tone}">
    <Icon name={s.icon} size={30} />
    <div class="head">
      <strong>{s.headline}</strong>
      <span>{s.detail}</span>
    </div>
  </header>

  {#if backups.length}
    <hr class="div" />
    <div class="backups">
      {#each backups as b (b.name)}
        <div class="backup">
          <div class="name">
            <strong>{name(b.name)}</strong>
            {#if b.destination === 'backblaze'}<span class="cap">Backblaze</span>{/if}
          </div>
          <span class="line">{backupDetailLine(b, nowMs)}</span>
          {#each backupProblems(b, working) as t (t)}
            <span class="note"><Icon name="alert-triangle" size={11} class="warn" />{t}</span>
          {/each}
          {#each absentDriveTexts(b) as t (t)}
            <span class="note quiet"><Icon name="hard-drive" size={11} />{t}</span>
          {/each}
        </div>
      {/each}
    </div>
  {/if}

  {#if store.updateNeeded}<p class="hint"><Icon name="download" size={11} />{updateGlazeNote}</p>{/if}

  {#if store.message}
    <p class="msg" class:err={store.message.isError}>
      <Icon name={store.message.isError ? 'x-circle' : 'check-circle'} size={13} />{store.message.text}
    </p>
  {/if}

  <hr class="div" />
  <div class="actions">
    {#if kind === 'not-set-up'}
      <button class="primary" onclick={() => onsetup?.()}><Icon name="user-plus" size={15} />{L.setUp}</button>
    {:else if kind === 'needs-setup-finish'}
      <button class="primary" onclick={() => onsetup?.('finish')}><Icon name="list" size={15} />{L.finishSetup}</button>
    {:else if kind === 'moved'}
      <button class="primary" onclick={() => store.takeOver()}><Icon name="refresh" size={15} />{L.takeOver}</button>
    {:else if kind === 'daemon-stopped'}
      <button class="primary" disabled={store.working} onclick={() => (store.incomplete ? onsetup?.('finish') : store.startService())}><Icon name="play" size={13} fill />{L.start}</button>
    {:else if kind === 'needs-full-disk-access'}
      <button class="primary" onclick={privacy}><Icon name="shield" size={15} />{L.openPrivacy}</button>
    {:else if store.isPaused}
      <button class="primary" disabled={!store.canAct} onclick={() => store.togglePause()}><Icon name="play" size={13} fill />{L.resume}</button>
    {:else}
      <button class="primary" disabled={!store.canAct} onclick={() => store.backUpNow()}><Icon name="upload" size={15} />{store.working ? L.working : L.backUpNow}</button>
    {/if}

    {#if kind === 'needs-full-disk-access'}
      <button class="row" disabled={!store.canAct} onclick={() => store.backUpNow()}><Icon name="upload" size={15} />{L.backUpNow}</button>
    {/if}
    {#if !store.isPaused}
      <button class="row" disabled={!store.canAct} onclick={() => store.togglePause()}><Icon name="pause-circle" size={15} />{L.pause}</button>
    {/if}
    <button class="row" disabled={!canRestore} onclick={() => (onrestore ? onrestore() : store.restoreFile())}><Icon name="rotate-ccw" size={15} />{L.restore}</button>
    {#if store.pendingKey}<button class="row" onclick={() => onsetup?.('new-key')}><Icon name="key" size={15} />{L.showKey}</button>{/if}
    <hr />
    <button class="row"><Icon name="power" size={15} />{L.quit}{#if quitKey}<kbd>{quitKey}</kbd>{/if}</button>
  </div>
</div>
{/if}

<style>
  .menu { display: flex; flex-direction: column; width: 100%; }
  header { display: flex; align-items: center; gap: 12px; padding: 16px 16px 12px; }
  header > :global(.g-icon) { color: var(--tone); width: 34px; height: 30px; }
  .head { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .head strong { font-size: 14px; font-weight: 600; }
  .head span { color: var(--text-2); font-size: 12px; }
  .div { border: 0; border-top: 1px solid var(--separator); margin: 0 12px; }

  .backups { display: flex; flex-direction: column; gap: 10px; padding: 12px 16px; }
  .backup { display: flex; flex-direction: column; gap: 3px; }
  .name { display: flex; align-items: center; gap: 6px; }
  .name strong { font-size: 13px; font-weight: 500; }
  .dest { font-size: 11.5px; color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .cap { font-size: 10px; font-weight: 500; color: var(--text-2); padding: 1px 5px; border-radius: 99px; background: var(--bg-selected); }
  .line, .note { font-size: 11.5px; color: var(--text-2); }
  .note { display: flex; align-items: baseline; gap: 5px; color: var(--text); }
  .note :global(.g-icon) { flex: none; transform: translateY(1px); }
  .note :global(.warn) { color: var(--warn); }
  .note.quiet { color: var(--text-2); }

  .hint { margin: 0; padding: 0 16px 12px; font-size: 11.5px; color: var(--text-2); }
  .warnline { display: flex; gap: 5px; align-items: baseline; }
  .warnline :global(.warn) { color: var(--warn); }
  .msg { display: flex; align-items: flex-start; gap: 6px; margin: 0; padding: 0 16px 10px; font-size: 11.5px; }
  .msg :global(.g-icon) { color: var(--ok); margin-top: 1px; }
  .msg.err :global(.g-icon) { color: var(--error); }

  .actions { display: flex; flex-direction: column; gap: 2px; padding: 8px; }
  button { font: inherit; border: 0; background: none; cursor: default; text-align: left; }
  button:disabled { opacity: .4; pointer-events: none; }
  .primary {
    display: flex; align-items: center; justify-content: center; gap: 6px; margin-bottom: 4px;
    padding: 7px 0; border-radius: 7px; background: var(--accent); color: var(--accent-text); font-weight: 500;
  }
  .row { display: flex; align-items: center; gap: 10px; padding: 5px 8px; border-radius: 5px; color: var(--text); }
  .row :global(.g-icon) { width: 18px; color: var(--text-2); }
  kbd { margin-left: auto; font: inherit; color: var(--text-2); }
  .row:hover { background: var(--accent); color: var(--accent-text); }
  .row:hover :global(.g-icon), .row:hover kbd { color: inherit; }
  hr { border: 0; border-top: 1px solid var(--separator); margin: 4px 0; }

  /* macOS: a system menu. */
  .mac { display: flex; flex-direction: column; width: 100%; padding: 5px; box-sizing: border-box; font-size: 13px; }
  .mac hr { margin: 5px 10px; }
  .mac .info { display: flex; gap: 6px; align-items: flex-start; margin: 0; padding: 3px 10px 3px 22px; color: var(--text-2); }
  .mac .info :global(.g-icon) { flex: none; margin-top: 2px; }
  .item { display: flex; align-items: center; padding: 3px 10px 3px 6px; border-radius: 6px; color: var(--text); }
  .item:hover:not(:disabled) { background: var(--accent); color: var(--accent-text); }
  .item:hover:not(:disabled) kbd { color: inherit; }
  .tick { width: 16px; flex: none; }

  /* Windows: WinUI controls, see the .wmenu block. */
  .wmenu { display: flex; flex-direction: column; width: 100%; border-radius: var(--r-pop); overflow: hidden; font-size: 14px; }
  .whead { display: flex; align-items: flex-start; gap: 12px; padding: 16px 16px 12px; }
  .whead > :global(.g-icon) { color: var(--tone); width: 28px; height: 28px; }
  .whead-text { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .whead-text strong { font-size: 20px; font-weight: 600; line-height: 28px; }
  .whead-text span { color: var(--text-2); line-height: 20px; }
  .wdiv { border: 0; border-top: 1px solid var(--separator-strong); margin: 0 16px; }
  .wbackups { display: flex; flex-direction: column; padding: 4px 0; }
  .wbackup { display: flex; flex-direction: column; gap: 2px; padding: 10px 16px; }
  .wname { display: flex; align-items: baseline; gap: 8px; }
  .wname strong { font-weight: 600; }
  .wcap { font-size: 12px; color: var(--text-2); }
  .wline { color: var(--text-2); line-height: 20px; }
  .wnote { display: flex; align-items: flex-start; gap: 8px; margin-top: 2px; line-height: 20px; }
  .wnote :global(.g-icon) { flex: none; margin-top: 3px; }
  .wnote :global(.warn) { color: var(--warn); }
  .wnote.quiet { color: var(--text-2); }
  .wtext { display: flex; align-items: flex-start; gap: 8px; margin: 0; padding: 4px 16px 8px; line-height: 20px; color: var(--text-2); }
  .wtext :global(.g-icon) { flex: none; margin-top: 3px; color: var(--ok); }
  .wtext.err :global(.g-icon) { color: var(--error); }
  .wactions { display: flex; flex-direction: column; gap: 4px; padding: 8px 12px 12px; }
  /* The layer colour of Windows' own flyouts, with a divider above. */
  .wfoot { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; padding: 12px; background: var(--layer); border-top: 1px solid var(--separator-strong); }
  /* A Fluent Button: subtle fill, 1px border darker at the bottom edge, 4px corners. The accent one is the primary command. */
  .wbtn {
    display: flex; align-items: center; justify-content: flex-start; gap: 12px; width: 100%; min-height: 32px; padding: 0 11px;
    border-radius: 4px; border: 1px solid var(--control-border); border-bottom-color: var(--control-border-bottom);
    background: var(--control-bg); color: var(--text); font-size: 14px; line-height: 20px; text-align: left;
  }
  .wbtn:hover { background: var(--control-bg-hover); }
  .wbtn:disabled { color: var(--text-3); background: var(--control-bg-disabled); border-color: var(--control-border); opacity: 1; }
  .wbtn.accent:disabled { background: var(--accent-disabled); color: var(--accent-text-disabled); border-color: transparent; }
  .wbtn.accent { justify-content: center; padding: 0 11px; background: var(--accent); color: var(--accent-text); border-color: rgba(255,255,255,.08); border-bottom-color: rgba(0,0,0,.4); gap: 8px; }
  .wbtn.accent:hover { filter: brightness(1.08); background: var(--accent); }
  :global(.p-linux) .row { padding: 8px 10px; }
  :global(.p-linux) .row:hover { background: var(--bg-hover); color: var(--text); }
  :global(.p-linux) .row:hover :global(.g-icon), :global(.p-linux) .row:hover kbd { color: var(--text-2); }
  :global(.p-linux) .primary { border-radius: 8px; font-weight: 700; }
</style>
