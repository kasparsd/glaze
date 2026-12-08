<script lang="ts">
  /** Classic macOS Settings window: toolbar tabs, title = pane, no zoom, no sidebar. */
  import type { Snippet } from 'svelte';
  import { Icon } from '../../ui';
  import { panes, paneLabel, type PaneId } from '../../screens/settings/panes';

  let { pane, onpane, children }: { pane: PaneId; onpane: (p: PaneId) => void; children: Snippet } = $props();
  const title = $derived(paneLabel('macos', pane));
</script>

<div class="win">
  <header>
    <div class="top">
      <div class="lights"><span class="r"></span><span class="y off" title="Settings windows can’t be minimized"></span><span class="g off" title="Settings windows can’t be zoomed"></span></div>
      <strong>{title}</strong>
    </div>
    <div class="tabs" role="tablist">
      {#each panes as p (p.id)}
        <button role="tab" aria-selected={p.id === pane} class:active={p.id === pane} onclick={() => onpane(p.id)}>
          <Icon name={p.icon} size={22} />
          <span>{paneLabel('macos', p.id)}</span>
        </button>
      {/each}
    </div>
  </header>
  <div class="scroll"><div class="inner">{@render children()}</div></div>
</div>

<style>
  .win { width: 720px; height: 600px; max-height: 100%; display: flex; flex-direction: column; border-radius: var(--r-lg); overflow: hidden; box-shadow: var(--shadow-window); background: var(--bg-content); color: var(--text); }
  header { flex: none; background: var(--bg-window); border-bottom: .5px solid var(--separator); padding-bottom: 6px; }
  .top { position: relative; height: 28px; display: flex; align-items: center; justify-content: center; }
  .top strong { font-size: 13px; font-weight: 600; }
  .lights { position: absolute; left: 14px; display: flex; gap: 8px; }
  .lights span { width: 12px; height: 12px; border-radius: 50%; box-shadow: inset 0 0 0 .5px rgba(0,0,0,.15); }
  .r { background: #ff5f57; } .y { background: #febc2e; } .g { background: #28c840; }
  .lights .off { background: var(--text-3); opacity: .5; box-shadow: none; }
  .tabs { display: flex; justify-content: center; gap: 2px; padding-top: 2px; }
  .tabs button { display: flex; flex-direction: column; align-items: center; gap: 2px; min-width: 76px; padding: 5px 8px 3px; border: 0; border-radius: 6px; background: none; color: var(--text-2); font-size: 11px; cursor: default; }
  .tabs button.active { background: var(--bg-selected); color: var(--accent); }
  .scroll { flex: 1; overflow: auto; }
  .inner { padding: 20px 28px 28px; display: flex; flex-direction: column; }
</style>
