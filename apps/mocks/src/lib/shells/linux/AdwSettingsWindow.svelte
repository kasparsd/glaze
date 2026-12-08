<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Icon } from '../../ui';
  import { panes, type PaneId } from '../../screens/settings/panes';
  import { store } from '../../model/store.svelte';

  let { pane, onpane, children }: { pane: PaneId; onpane: (p: PaneId) => void; children: Snippet } = $props();
  const label = $derived(panes.find((p) => p.id === pane)!.label);
  const issueCount = $derived(store.issuesOn('linux').length);
</script>

<div class="win">
  <aside>
    <header class="hb"><span class="hb-btn"><Icon name="search" size={16} /></span><strong>Glaze</strong><span class="hb-btn"><Icon name="list" size={16} /></span></header>
    <nav>
      {#each panes as p (p.id)}
        <button class:active={p.id === pane} onclick={() => onpane(p.id)}>
          <Icon name={p.icon} size={16} />{p.label}
          {#if p.id === 'activity' && issueCount}<span class="count">{issueCount}</span>{/if}
        </button>
      {/each}
    </nav>
  </aside>
  <main>
    <header class="hb"><span></span><strong>{label}</strong><span class="close"><Icon name="x" size={12} /></span></header>
    <div class="scroll"><div class="clamp">{@render children()}</div></div>
  </main>
</div>

<style>
  .win { width: 900px; height: 620px; display: flex; border-radius: var(--r-lg); overflow: hidden; box-shadow: var(--shadow-window); background: var(--bg-content); }
  aside { width: 250px; flex: none; background: var(--bg-sidebar); display: flex; flex-direction: column; }
  .hb { height: 47px; flex: none; display: grid; grid-template-columns: 40px 1fr 40px; align-items: center; padding: 0 6px; text-align: center; }
  .hb strong { font-weight: 700; }
  .hb-btn { display: grid; place-items: center; width: 34px; height: 34px; border-radius: 8px; }
  .close { justify-self: end; margin-right: 6px; width: 22px; height: 22px; border-radius: 50%; background: var(--control-bg); display: grid; place-items: center; }
  nav { display: flex; flex-direction: column; gap: 2px; padding: 0 8px 8px; }
  nav button { display: flex; align-items: center; gap: 12px; height: 40px; padding: 0 12px; border: 0; background: none; border-radius: 8px; text-align: left; cursor: default; }
  nav button:hover { background: var(--bg-hover); }
  nav button.active { background: var(--bg-selected); }
  .count { margin-left: auto; min-width: 20px; height: 20px; border-radius: 10px; background: var(--accent); color: #fff; font-size: 12px; font-weight: 700; display: grid; place-items: center; }
  main { flex: 1; display: flex; flex-direction: column; min-width: 0; }
  .scroll { flex: 1; overflow: auto; }
  .clamp { max-width: 600px; margin: 0 auto; padding: 12px 12px 32px; display: flex; flex-direction: column; }
</style>
