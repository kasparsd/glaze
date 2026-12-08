<script lang="ts">
  /** NSSplitView-style window: translucent source list, unified toolbar, content. */
  import { Icon } from '../../ui';
  import { pages, type PageId, type Target } from '../../screens/settings/panes';
  import AppContent from '../../screens/app/AppContent.svelte';
  import { store } from '../../model/store.svelte';

  let { page, onpage, onopen }: { page: PageId; onpage: (p: PageId) => void; onopen?: (t: Target) => void } = $props();
  const title = $derived(pages.find((p) => p.id === page)!.label);
  const issues = $derived(store.issuesOn('macos').length);
</script>

<div class="win">
  <aside>
    <div class="lights"><span class="r"></span><span class="y"></span><span class="g"></span></div>
    <nav aria-label="Glaze">
      {#each pages as p (p.id)}
        <button class:active={p.id === page} onclick={() => onpage(p.id)}>
          <Icon name={p.icon} size={15} />
          <span class="name">{p.label}</span>
          {#if p.id === 'overview' && issues}<span class="badge" aria-label="{issues} issues">{issues}</span>{/if}
        </button>
      {/each}
    </nav>
  </aside>
  <main>
    <header class="toolbar"><strong>{title}</strong></header>
    <div class="scroll"><div class="inner"><AppContent {page} {onopen} /></div></div>
  </main>
</div>

<style>
  .win { width: 900px; height: 620px; max-width: 100%; max-height: 100%; display: flex; border-radius: var(--r-lg); overflow: hidden; box-shadow: var(--shadow-window); background: var(--bg-content); color: var(--text); }
  aside { width: 210px; flex: none; padding: 14px 10px; background: var(--bg-sidebar); backdrop-filter: var(--blur); border-right: .5px solid var(--separator); display: flex; flex-direction: column; gap: 14px; }
  .lights { display: flex; gap: 8px; padding: 0 4px; height: 24px; align-items: center; }
  .lights span { width: 12px; height: 12px; border-radius: 50%; box-shadow: inset 0 0 0 .5px rgba(0,0,0,.15); }
  .r { background: #ff5f57; } .y { background: #febc2e; } .g { background: #28c840; }
  nav { display: flex; flex-direction: column; gap: 2px; }
  nav button { display: flex; align-items: center; gap: 8px; padding: 5px 8px; border: 0; border-radius: 6px; background: none; color: inherit; text-align: left; cursor: default; }
  nav button :global(.g-icon) { color: var(--accent); }
  nav button.active { background: var(--bg-selected); }
  .name { flex: 1; }
  .badge { min-width: 18px; padding: 0 5px; border-radius: 9px; background: var(--text-3); color: var(--text); font-size: 11px; line-height: 16px; text-align: center; font-variant-numeric: tabular-nums; }
  main { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .toolbar { height: 52px; flex: none; display: flex; align-items: center; padding: 0 20px; border-bottom: .5px solid var(--separator); }
  .toolbar strong { font-size: 15px; font-weight: 600; }
  .scroll { flex: 1; overflow: auto; }
  .inner { padding: 22px 28px 32px; }
</style>
