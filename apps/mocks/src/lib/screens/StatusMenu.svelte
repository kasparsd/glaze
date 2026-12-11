<script lang="ts">
  /**
   * The menu bar / tray panel. It mirrors the implemented macOS menu
   * (apps/glaze-macos/Sources/GlazeUI/MenuView.swift) section by section:
   *
   *   status header (shape, headline, one-line detail)
   *   one row per backup (name, last upload, files waiting, problems, Backblaze note)
   *   hint (Full Disk Access only)
   *   the one primary action the state calls for
   *   Back Up Now (Full Disk Access only), Pause Backups (a switch on macOS)
   *   Restore Files…, Open Logs…
   *   Quit
   *
   * Windows and Linux reuse it with their own button wording; the set never differs.
   * The CPU sparkline, progress bar, Settings… and Open Glaze that earlier mocks had
   * are not in the app: they are Future and live in the Settings mock only.
   */
  import { Icon, Toggle } from '../ui';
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
  const quitKey = p === 'macos' ? '⌘Q' : p === 'linux' ? 'Ctrl+Q' : '';

  function privacy() {
    // The app opens System Settings; the mock can only say so.
    store.message = { text: 'Opens System Settings › Privacy & Security › Full Disk Access', isError: false };
    onprivacy?.();
  }
</script>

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
            <strong>{several ? b.name : name(b.name)}</strong>
            {#if several}<span class="dest">{destinationName(b)}</span>
              <button class="info" aria-label="Show {b.name}" onclick={() => onbackups?.(b.name)}><Icon name="chevron-right" size={12} /></button>
            {:else if b.destination === 'backblaze'}<span class="cap">Backblaze</span>{/if}
          </div>
          <span class="line">{backupDetailLine(b, nowMs)}</span>
          {#each backupProblems(b, working) as t (t)}
            <span class="note"><Icon name="alert-triangle" size={11} class="warn" />{t}</span>
          {/each}
          {#each absentDriveTexts(b) as t (t)}
            <span class="note quiet"><Icon name="hard-drive" size={11} />{t}</span>
          {/each}
          {#if b.destination === 'backblaze' && !several}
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
    {#if p === 'macos'}
      {#if !['not-set-up', 'daemon-stopped', 'needs-setup-finish', 'moved'].includes(kind)}
        <!-- A standard Toggle (switch style): on while paused. -->
        <div class="row switch"><Icon name="pause-circle" size={15} />{L.pause}<span class="grow"></span>
          <Toggle checked={store.isPaused} label={L.pause} onchange={() => store.canAct && store.togglePause()} /></div>
      {/if}
    {:else if !store.isPaused}
      <button class="row" disabled={!store.canAct} onclick={() => store.togglePause()}><Icon name="pause-circle" size={15} />{L.pause}</button>
    {/if}
    <button class="row" disabled={!store.report.backups.some((b) => b.registered && b.destination === 'glaze')} onclick={() => (onrestore ? onrestore() : store.restoreFile())}><Icon name="rotate-ccw" size={15} />{L.restore}</button>
    <button class="row" onclick={() => store.openLogs()}><Icon name="file" size={15} />{L.logs}</button>
    {#if several}
      <hr />
      {#if store.pendingKey}<button class="row" onclick={() => onsetup?.('new-key')}><Icon name="key" size={15} />{L.showKey}</button>{/if}
      <button class="row" onclick={() => onadd?.()}><Icon name="plus" size={15} />Add Backup…</button>
      <button class="row" onclick={() => onbackups?.()}><Icon name="sliders" size={15} />Manage Backups…</button>
    {:else if store.pendingKey || canEdit}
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
  .info { margin-left: auto; padding: 0; color: var(--text-2); display: flex; }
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

  /* macOS 26 (MenuView.swift): a MenuBarExtra in .window style, so the system draws the glass panel.
     Inside: a tinted SF Symbol (no drawn badge), a standard borderedProminent button, borderless Button rows
     (no custom hover highlight: no standard style provides one in a window panel), a Toggle for Pause. */
  :global(.p-macos) header > :global(.g-icon) { width: 40px; height: 40px; flex: none; color: var(--tone); }
  :global(.p-macos) header.tone-muted > :global(.g-icon) { color: var(--text-2); }
  :global(.p-macos) .backups { gap: 12px; }
  :global(.p-macos) .primary { border-radius: 999px; padding: 9px 0; }
  :global(.p-macos) .actions { gap: 0; padding: 8px 8px 8px; }
  :global(.p-macos) .row { padding: 5px 8px; border-radius: 8px; }
  :global(.p-macos) .row:hover { background: none; color: var(--text); }
  :global(.p-macos) .row:hover :global(.g-icon), :global(.p-macos) .row:hover kbd { color: var(--text-2); }
  :global(.p-macos) .row.switch { pointer-events: auto; }
  .grow { flex: 1; }
  :global(.p-macos) .div { margin: 0 16px; }

  :global(.p-windows) .row { padding: 8px 10px; border-radius: 4px; }
  :global(.p-windows) .row:hover { background: var(--bg-hover); color: var(--text); }
  :global(.p-windows) .row:hover :global(.g-icon), :global(.p-windows) .row:hover kbd { color: var(--text-2); }
  :global(.p-windows) .primary { border-radius: 4px; padding: 9px 0; }
  :global(.p-linux) .row { padding: 8px 10px; }
  :global(.p-linux) .row:hover { background: var(--bg-hover); color: var(--text); }
  :global(.p-linux) .row:hover :global(.g-icon), :global(.p-linux) .row:hover kbd { color: var(--text-2); }
  :global(.p-linux) .primary { border-radius: 8px; font-weight: 700; }
</style>
