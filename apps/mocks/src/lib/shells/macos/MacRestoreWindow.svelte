<script lang="ts">
  /**
   * The "Restore Files" window (GlazeApp.swift: `Window("Restore Files", id: "restore")`, 860 × 560).
   * macOS 26 toolbar: glass capsules for back and refresh, the folder name as the title, and the
   * search field in the toolbar. A backup picker joins them only when there is more than one backup.
   */
  import type { Snippet } from 'svelte';
  import { Icon } from '../../ui';
  import { restore } from '../../model/restore.svelte';
  let { children, onclose }: { children: Snippet; onclose?: () => void } = $props();
</script>

<div class="win" role="dialog" aria-label="Restore Files">
  <div class="bar">
    <div class="lights"><button class="r" aria-label="Close" onclick={() => onclose?.()}></button><span class="y dim"></span><span class="g dim"></span></div>
    <button class="cap" aria-label="Back" disabled={!restore.canGoUp} onclick={() => restore.goUp()}><Icon name="chevron-left" size={14} /></button>
    <strong>{restore.title}</strong>
    <span class="grow"></span>
    <button class="cap" aria-label="Refresh"><Icon name="refresh" size={14} /></button>
    <label class="search"><Icon name="search" size={13} /><input type="search" placeholder="Search by file name" bind:value={restore.search} /></label>
  </div>
  <div class="body">{@render children()}</div>
</div>

<style>
  .win { width: 860px; height: 560px; display: flex; flex-direction: column; border-radius: var(--r-win); overflow: hidden; background: var(--bg-window); box-shadow: var(--shadow-window); }
  .bar { height: 52px; flex: none; display: flex; align-items: center; gap: 10px; padding: 0 16px; border-bottom: 1px solid var(--separator); }
  .lights { display: flex; gap: 8px; margin-right: 6px; }
  .lights button, .lights span { width: 12px; height: 12px; border-radius: 50%; padding: 0; border: 0; box-shadow: inset 0 0 0 .5px rgba(0,0,0,.15); }
  .r { background: #ff5f57; } .y { background: #febc2e; } .g { background: #28c840; }
  .dim { background: var(--text-3); opacity: .5; }
  strong { font-size: 14px; font-weight: 600; }
  .grow { flex: 1; }
  .cap { height: 28px; min-width: 34px; border: 0; border-radius: 999px; display: grid; place-items: center; color: var(--text); background: var(--glass-fill); box-shadow: var(--glass-edge), 0 1px 3px rgba(0,0,0,.1); cursor: default; }
  .cap:disabled { opacity: .35; }
  .search { display: flex; align-items: center; gap: 6px; width: 200px; height: 28px; padding: 0 10px; border-radius: 999px; background: var(--glass-fill); box-shadow: var(--glass-edge), 0 1px 3px rgba(0,0,0,.1); color: var(--text-2); }
  .search input { flex: 1; min-width: 0; border: 0; outline: 0; background: none; font: inherit; color: var(--text); }
  .body { flex: 1; min-height: 0; }
</style>
