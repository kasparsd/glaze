<script lang="ts">
  /** A macOS Settings window with toolbar tabs, like Mail's (SwiftUI `Settings` + `TabView`). */
  import type { Snippet } from 'svelte';
  import { Icon } from '../../ui';
  import { macPane, macPanes, type PaneId } from '../../screens/settings/panes';

  let { pane, onpane, onclose, children }: { pane: PaneId; onpane: (p: PaneId) => void; onclose?: () => void; children: Snippet } = $props();
  const current = $derived(macPane(pane));
  const label = $derived(macPanes.find((p) => p.id === current)!.label);
</script>

<div class="win" role="dialog" aria-label="Settings">
  <header>
    <div class="lights"><button class="r" aria-label="Close" onclick={() => onclose?.()}></button><span></span><span></span></div>
    <strong>{label}</strong>
    <nav>
      {#each macPanes as p (p.id)}
        <button class:active={p.id === current} aria-pressed={p.id === current} onclick={() => onpane(p.id)}>
          <Icon name={p.icon} size={18} />{p.label}
        </button>
      {/each}
    </nav>
  </header>
  <main>{@render children()}</main>
</div>

<style>
  .win { position: relative; width: 700px; height: 580px; display: flex; flex-direction: column; border-radius: var(--r-lg); overflow: hidden; box-shadow: var(--shadow-window); background: var(--bg-window); color: var(--text); }
  header { flex: none; display: flex; flex-direction: column; align-items: center; gap: 6px; padding: 10px 12px 8px; margin-bottom: 14px; border-bottom: .5px solid var(--separator); }
  .lights { position: absolute; top: 14px; left: 14px; display: flex; gap: 8px; }
  .lights button, .lights span { width: 12px; height: 12px; border-radius: 50%; border: 0; padding: 0; background: var(--text-3); opacity: .5; }
  .lights .r { background: #ff5f57; opacity: 1; }
  header strong { font-size: 13px; font-weight: 600; }
  nav { display: flex; gap: 4px; }
  nav button { display: flex; flex-direction: column; align-items: center; gap: 2px; min-width: 76px; padding: 5px 8px; border: 0; border-radius: 8px; background: none; font: inherit; font-size: 11px; color: var(--text-2); cursor: default; }
  nav button.active { background: var(--bg-selected); color: var(--accent); }
  main { flex: 1; min-height: 0; }
</style>
