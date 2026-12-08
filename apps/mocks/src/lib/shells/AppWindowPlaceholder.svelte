<script lang="ts">
  /** Generic app window until each platform gets its native shell. */
  import { Icon } from '../ui';
  import { pages, type PageId, type Target } from '../screens/settings/panes';
  import AppContent from '../screens/app/AppContent.svelte';

  let { page, onpage, onopen }: { page: PageId; onpage: (p: PageId) => void; onopen?: (t: Target) => void } = $props();
</script>

<div class="win">
  <aside>
    <strong>Glaze</strong>
    {#each pages as p (p.id)}
      <button class:active={p.id === page} onclick={() => onpage(p.id)}><Icon name={p.icon} size={15} />{p.label}</button>
    {/each}
  </aside>
  <main><AppContent {page} {onopen} /></main>
</div>

<style>
  .win { display: flex; width: 860px; height: 580px; max-width: 100%; max-height: 100%; border-radius: var(--r-lg, 12px); background: var(--bg-window); color: var(--text); box-shadow: var(--shadow-pop); overflow: hidden; }
  aside { width: 200px; padding: 16px 10px; display: flex; flex-direction: column; gap: 2px; border-right: 1px solid var(--separator); }
  aside strong { padding: 0 10px 10px; }
  aside button { display: flex; gap: 8px; align-items: center; padding: 7px 10px; border: 0; border-radius: var(--r-sm); background: none; color: inherit; text-align: left; cursor: default; }
  aside button.active { background: var(--bg-selected); }
  main { flex: 1; overflow: auto; padding: 24px; }
</style>
