<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Icon, Logo } from '../../ui';
  import { panes, type PaneId } from '../../screens/settings/panes';
  import { store } from '../../model/store.svelte';

  let { pane, onpane, children }: { pane: PaneId; onpane: (p: PaneId) => void; children: Snippet } = $props();
  const label = $derived(panes.find((p) => p.id === pane)!.label);
  const issueCount = $derived(store.issuesOn('macos').length);
</script>

<div class="win">
  <aside class="sidebar">
    <div class="lights"><span class="r"></span><span class="y"></span><span class="g"></span></div>
    <div class="me">
      <Logo size={30} />
      <div><strong>Glaze</strong><span>{store.signedIn ? store.account.email : 'Not signed in'}</span></div>
    </div>
    <nav>
      {#each panes as p (p.id)}
        <button class:active={p.id === pane} onclick={() => onpane(p.id)}>
          <span class="ico tone-{p.tone}"><Icon name={p.icon} size={12} /></span>
          {p.label}
          {#if p.id === 'activity' && issueCount}<span class="count">{issueCount}</span>{/if}
        </button>
      {/each}
    </nav>
  </aside>
  <main>
    <header class="toolbar"><Icon name="chevron-left" size={15} /><Icon name="chevron-right" size={15} /><strong>{label}</strong></header>
    <div class="scroll"><div class="inner">{@render children()}</div></div>
  </main>
</div>

<style>
  .win { width: 840px; height: 600px; display: flex; border-radius: var(--r-lg); overflow: hidden; box-shadow: var(--shadow-window); background: var(--bg-content); }
  .sidebar { width: 220px; flex: none; padding: 12px 10px; background: var(--bg-sidebar); backdrop-filter: var(--blur); display: flex; flex-direction: column; gap: 14px; border-right: .5px solid var(--separator); }
  .lights { display: flex; gap: 8px; padding: 2px 4px 6px; }
  .lights span { width: 12px; height: 12px; border-radius: 50%; box-shadow: inset 0 0 0 .5px rgba(0,0,0,.15); }
  .r { background: #ff5f57; } .y { background: #febc2e; } .g { background: #28c840; }
  .me { display: flex; gap: 9px; align-items: center; padding: 4px 6px; }
  .me div { display: flex; flex-direction: column; min-width: 0; }
  .me strong { font-weight: 600; }
  .me span { font-size: 11px; color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  nav { display: flex; flex-direction: column; gap: 1px; }
  nav button { display: flex; align-items: center; gap: 8px; padding: 5px 7px; border: 0; background: none; border-radius: 6px; text-align: left; cursor: default; }
  nav button.active { background: var(--bg-selected); }
  .ico { width: 20px; height: 20px; border-radius: 5px; display: grid; place-items: center; color: #fff; background: var(--tone, #8e8e93); }
  .tone-none { --tone: #8e8e93; }
  .count { margin-left: auto; font-size: 11px; color: var(--text-2); }
  main { flex: 1; display: flex; flex-direction: column; min-width: 0; }
  .toolbar { height: 52px; display: flex; align-items: center; gap: 12px; padding: 0 18px; color: var(--text-2); flex: none; }
  .toolbar strong { color: var(--text); font-size: 15px; font-weight: 600; }
  .scroll { flex: 1; overflow: auto; }
  .inner { padding: 4px 24px 28px; display: flex; flex-direction: column; }
</style>
