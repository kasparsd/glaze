<script lang="ts">
  /**
   * The menu bar / tray menu. On macOS it mirrors the app's system menu
   * (apps/glaze-macos/Sources/GlazeUI/MenuView.swift): dimmed status lines, then commands,
   * ending in Settings… and Quit. Windows and Linux (not built) show a panel with the same
   * information and commands in their own wording.
   */
  import { Icon } from '../ui';
  import type { Purpose } from '../model/setup.svelte';
  import { store } from '../model/store.svelte';
  import { status } from '../model/status';
  import { menuLabels, thisComputer, usePlatform } from '../model/platform';
  import {
    absentDriveTexts, backblazeNote, destinationName, backupDetailLine, backupProblems, fullDiskAccessHint, recoveryKeyNotSavedTitle, updateGlazeNote,
  } from '../model/contract';

  let { onsetup, onprivacy, onrestore, onbackups, onadd }: {
    onsetup?: (mode?: Purpose) => void; onprivacy?: () => void; onrestore?: () => void; onbackups?: (name?: string) => void; onadd?: () => void;
  } = $props();

  const p = usePlatform();
  const L = menuLabels(p);
  const s = $derived(status(p));
  const kind = $derived(s.health);
  const backups = $derived(store.report.backups.filter((b) => b.registered));
  const working = $derived(store.report.daemon.state === 'scanning' || store.report.daemon.state === 'uploading');
  /** Folders and the recovery key can be changed once a backup is fully set up (Glaze destination only). */
  const canEdit = $derived(store.report.backups.some((b) => b.registered && b.destination === 'glaze') && kind !== 'needs-setup-finish' && kind !== 'not-set-up');
  const nowMs = $derived(store.now.getTime());
  const name = (n: string) => (p === 'macos' ? n : thisComputer(p === 'ios' ? 'macos' : p).name);
  /** Design: with several backups, each row says where it goes and opens in Settings › Backups. */
  const several = $derived(p === 'macos' && backups.length > 1);
  const canRestore = $derived(store.report.backups.some((b) => b.registered && b.destination === 'glaze'));
  const quitKey = p === 'linux' ? 'Ctrl+Q' : '';

  function privacy() {
    // The app opens System Settings; the mock can only say so.
    store.message = { text: 'Opens System Settings › Privacy & Security › Full Disk Access', isError: false };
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
  {@render info(s.headline, s.icon)}
  {@render info(s.detail)}

  {#each backups as b (b.name)}
    <hr />
    {#if several}
      {@render item(`${b.name} — ${destinationName(b)}`, () => onbackups?.(b.name))}
    {:else}
      {@render info(b.destination === 'backblaze' ? `${b.name} — Backblaze` : b.name)}
    {/if}
    {@render info(backupDetailLine(b, nowMs))}
    {#if working && b.pending > 0 && b.files > 0}{@render info(`${Math.floor(((b.files - b.pending) * 100) / b.files)}% done`)}{/if}
    {#each backupProblems(b, working) as t (t)}{@render info(t, 'alert-triangle')}{/each}
    {#each absentDriveTexts(b) as t (t)}{@render info(t, 'hard-drive')}{/each}
    {#if b.destination === 'backblaze' && !several}{@render info(backblazeNote, 'info')}{/if}
  {/each}

  {#if kind === 'needs-full-disk-access'}<hr />{@render info(fullDiskAccessHint)}{/if}
  {#if store.pendingKey || store.updateNeeded || store.message}
    <hr />
    {#if store.pendingKey}{@render info(recoveryKeyNotSavedTitle, 'key')}{/if}
    {#if store.updateNeeded}{@render info(updateGlazeNote, 'download')}{/if}
    {#if store.message}{@render info(store.message.text, store.message.isError ? 'x-circle' : 'check-circle')}{/if}
  {/if}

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
  {@render item(L.restore, () => (onrestore ? onrestore() : store.restoreFile()), !canRestore)}
  {@render item(L.logs, () => store.openLogs())}

  {#if store.pendingKey || several || canEdit}
    <hr />
    {#if store.pendingKey}{@render item(L.showKey, () => onsetup?.('new-key'))}{/if}
    {#if several}
      {@render item('Add Backup…', () => onadd?.())}
      {@render item('Manage Backups…', () => onbackups?.())}
    {:else if canEdit}
      {@render item(L.chooseFolders, () => onsetup?.('edit-folders'))}
      {@render item(L.newKey, () => onsetup?.('new-key'))}
    {/if}
  {/if}

  <hr />
  {@render item('Settings…', () => onbackups?.(), false, '⌘,')}
  {@render item(L.quit, undefined, false, '⌘Q')}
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
          {#if b.destination === 'backblaze'}
            <span class="note quiet"><Icon name="info" size={11} />{backblazeNote}</span>
          {/if}
        </div>
      {/each}
    </div>
  {/if}

  {#if kind === 'needs-full-disk-access'}<p class="hint">{fullDiskAccessHint}</p>{/if}

  {#if store.pendingKey}<p class="hint warnline"><Icon name="key" size={11} class="warn" />{recoveryKeyNotSavedTitle}</p>{/if}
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
    <button class="row" onclick={() => store.openLogs()}><Icon name="file" size={15} />{L.logs}</button>
    {#if store.pendingKey || canEdit}
      <hr />
      {#if store.pendingKey}<button class="row" onclick={() => onsetup?.('new-key')}><Icon name="key" size={15} />{L.showKey}</button>{/if}
      {#if canEdit}
        <button class="row" onclick={() => onsetup?.('edit-folders')}><Icon name="folder" size={15} />{L.chooseFolders}</button>
        <button class="row" onclick={() => onsetup?.('new-key')}><Icon name="key" size={15} />{L.newKey}</button>
      {/if}
    {/if}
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

  :global(.p-windows) .row { padding: 8px 10px; border-radius: 4px; }
  :global(.p-windows) .row:hover { background: var(--bg-hover); color: var(--text); }
  :global(.p-windows) .row:hover :global(.g-icon), :global(.p-windows) .row:hover kbd { color: var(--text-2); }
  :global(.p-windows) .primary { border-radius: 4px; padding: 9px 0; }
  :global(.p-linux) .row { padding: 8px 10px; }
  :global(.p-linux) .row:hover { background: var(--bg-hover); color: var(--text); }
  :global(.p-linux) .row:hover :global(.g-icon), :global(.p-linux) .row:hover kbd { color: var(--text-2); }
  :global(.p-linux) .primary { border-radius: 8px; font-weight: 700; }
</style>
