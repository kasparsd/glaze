<script lang="ts">
  /**
   * The tray icon's right-click menu (apps/glaze-windows/src/Glaze.App/Flyout/ContextMenuHost.cs): a WinUI MenuFlyout.
   * The state's primary command (when it has one), Pause backups, Restore files…, a separator, Settings and Exit Glaze,
   * each with a Segoe Fluent glyph. Same commands and wording as the flyout.
   */
  import { Icon } from '../ui';
  import { store } from '../model/store.svelte';
  import { status } from '../model/status';
  import { menuLabels } from '../model/platform';
  import type { Purpose } from '../model/setup.svelte';

  let { onsetup, onrestore, onsettings }: { onsetup?: (mode?: Purpose) => void; onrestore?: () => void; onsettings?: () => void } = $props();

  const L = menuLabels('windows');
  const kind = $derived(status('windows').health);
  const canRestore = $derived(store.report.backups.some((b) => b.registered && b.destination === 'glaze'));
  const noPause = $derived(['not-set-up', 'daemon-stopped', 'needs-setup-finish', 'moved'].includes(kind));

  const primary = $derived.by((): { icon: string; label: string; run: () => void; disabled?: boolean } => {
    if (kind === 'not-set-up') return { icon: 'user-plus', label: L.setUp, run: () => onsetup?.() };
    if (kind === 'needs-setup-finish') return { icon: 'list', label: L.finishSetup, run: () => onsetup?.('finish') };
    if (kind === 'moved') return { icon: 'refresh', label: L.takeOver, run: () => store.takeOver() };
    if (kind === 'daemon-stopped') return { icon: 'play', label: L.start, run: () => (store.incomplete ? onsetup?.('finish') : store.startService()), disabled: store.working };
    if (kind === 'needs-full-disk-access') return { icon: 'shield', label: L.openPrivacy, run: () => {} };
    if (store.isPaused) return { icon: 'play', label: L.resume, run: () => store.togglePause(), disabled: !store.canAct };
    return { icon: 'upload-bar', label: store.working ? L.working : L.backUpNow, run: () => store.backUpNow(), disabled: !store.canAct };
  });
</script>

<div class="menu" role="menu">
  <button role="menuitem" disabled={primary.disabled} onclick={primary.run}><Icon name={primary.icon} size={16} />{primary.label}</button>
  {#if !noPause && !store.isPaused}
    <button role="menuitem" disabled={!store.canAct} onclick={() => store.togglePause()}><Icon name="pause-bars" size={16} />{L.pause}</button>
  {/if}
  <button role="menuitem" disabled={!canRestore} onclick={() => (onrestore ? onrestore() : store.restoreFile())}><Icon name="rotate-ccw" size={16} />{L.restore}</button>
  <hr />
  <button role="menuitem" onclick={onsettings}><Icon name="settings" size={16} />Settings</button>
  <button role="menuitem"><Icon name="power" size={16} />{L.quit}</button>
</div>

<style>
  /* MenuFlyout: 8px corners, 4px padding, items with a 12px gap between glyph and text. */
  .menu { display: flex; flex-direction: column; min-width: 148px; padding: 4px; box-sizing: border-box; font-size: 14px; }
  button { display: flex; align-items: center; gap: 12px; min-height: 36px; padding: 0 12px; margin: 2px 0; border: 0; border-radius: 4px; background: none; color: var(--text); font: inherit; text-align: left; white-space: nowrap; cursor: default; }
  button:hover:not(:disabled) { background: var(--bg-hover); }
  button:disabled { opacity: .4; }
  button :global(.g-icon) { flex: none; }
  hr { border: 0; border-top: 1px solid var(--separator-strong); margin: 2px -4px; }
</style>
