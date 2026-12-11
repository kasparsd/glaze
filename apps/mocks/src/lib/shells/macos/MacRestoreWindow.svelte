<script lang="ts">
  /**
   * The "Restore Files" window (GlazeApp.swift: `Window("Restore Files", id: "restore")`, 860 × 560).
   * A standard window toolbar (RestoreView.swift): sidebar toggle, back and forward, the folder name
   * as `.navigationTitle`, a backup picker only when there are several backups, refresh, a Details
   * toggle for the inspector, and the system `.searchable` field. macOS 26 draws the toolbar as glass.
   * All chrome colours come from the theme tokens, so it follows light and dark.
   */
  import type { Snippet } from 'svelte';
  import { Icon } from '../../ui';
  import { restore } from '../../model/restore.svelte';
  let { children, onclose }: { children: Snippet<[{ sidebar: boolean }]>; onclose?: () => void } = $props();
  let sidebar = $state<boolean | null>(null);
  /** One backed-up folder needs no sidebar; several open with it. */
  const showSidebar = $derived(sidebar ?? restore.roots.length > 1);
</script>

<div class="win" role="dialog" aria-label="Restore Files" class:with-sidebar={showSidebar}>
  <div class="bar">
    <div class="lights"><button class="r" aria-label="Close" onclick={() => onclose?.()}></button><span class="y dim"></span><span class="g dim"></span></div>
    <button class="tb" aria-label="Show or hide sidebar" onclick={() => (sidebar = !showSidebar)}><Icon name="sidebar-left" size={15} /></button>
    <span class="pair">
      <button class="tb" aria-label="Back" disabled={!restore.canGoBack} onclick={() => restore.goBack()}><Icon name="chevron-left" size={14} /></button>
      <button class="tb" aria-label="Forward" disabled={!restore.canGoForward} onclick={() => restore.goForward()}><Icon name="chevron-right" size={14} /></button>
    </span>
    <strong>{restore.title}</strong>
    <span class="grow"></span>
    {#if restore.backups.length > 1}
      <button class="tb wide" aria-label="Backup">{restore.backups[0].name}<Icon name="chevron-down" size={11} /></button>
    {/if}
    <button class="tb" aria-label="Refresh"><Icon name="refresh" size={14} /></button>
    <button class="tb" aria-label="Details" aria-pressed={restore.showInspector} onclick={() => (restore.showInspector = !restore.showInspector)}><Icon name="sidebar-right" size={15} /></button>
    <label class="search"><Icon name="search" size={13} /><input type="search" placeholder="Search by file name" bind:value={restore.search} /></label>
  </div>
  <div class="body">{@render children({ sidebar: showSidebar })}</div>
</div>

<style>
  .win { width: 860px; height: 560px; display: flex; flex-direction: column; border-radius: var(--r-win); overflow: hidden; background: var(--bg-window); color: var(--text); box-shadow: var(--shadow-window); }
  .bar { height: 52px; flex: none; display: flex; align-items: center; gap: 8px; padding: 0 14px; background: var(--bg-window); border-bottom: 1px solid var(--separator); }
  .lights { display: flex; gap: 8px; margin-right: 6px; }
  .lights button, .lights span { width: 12px; height: 12px; border-radius: 50%; padding: 0; border: 0; box-shadow: inset 0 0 0 .5px rgba(0,0,0,.15); }
  .r { background: #ff5f57; } .y { background: #febc2e; } .g { background: #28c840; }
  .dim { background: var(--text-3); opacity: .5; }
  strong { font-size: 14px; font-weight: 600; margin-left: 4px; white-space: nowrap; }
  .grow { flex: 1; }
  .pair { display: flex; gap: 2px; }
  .tb { height: 28px; min-width: 32px; padding: 0 8px; border: 0; border-radius: 999px; display: inline-flex; align-items: center; justify-content: center; gap: 4px; font: inherit; font-size: 12px; color: var(--text); background: var(--glass-fill); box-shadow: var(--glass-edge), 0 1px 3px rgba(0,0,0,.1); cursor: default; }
  .tb:disabled { opacity: .35; }
  .tb[aria-pressed='true'] { background: var(--accent-soft); }
  .search { display: flex; align-items: center; gap: 6px; width: 180px; height: 28px; padding: 0 10px; border-radius: 999px; background: var(--glass-fill); box-shadow: var(--glass-edge), 0 1px 3px rgba(0,0,0,.1); color: var(--text-2); }
  .search input { flex: 1; min-width: 0; border: 0; outline: 0; background: none; font: inherit; color: var(--text); color-scheme: inherit; }
  .body { flex: 1; min-height: 0; background: var(--bg-window); }
</style>
