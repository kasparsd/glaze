<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Icon, Logo, TextField } from '../../ui';
  import { panes, type PaneId } from '../../screens/settings/panes';
  import { store } from '../../model/store.svelte';

  let { pane, onpane, children }: { pane: PaneId; onpane: (p: PaneId) => void; children: Snippet } = $props();
  const issueCount = $derived(store.issuesOn('windows').length);
</script>

<div class="win">
  <header class="titlebar">
    <span class="back"><Icon name="chevron-left" size={14} /></span>
    <Logo size={16} />
    <span class="title">Glaze Settings</span>
    <div class="caption">
      <span><Icon name="minus" size={14} /></span><span><svg width="10" height="10"><rect x=".5" y=".5" width="9" height="9" fill="none" stroke="currentColor" /></svg></span><span class="close"><Icon name="x" size={14} /></span>
    </div>
  </header>
  <div class="body">
    <aside>
      <div class="me">
        <span class="avatar"><Icon name="user" size={22} /></span>
        <div><strong>{store.signedIn ? 'Alex' : 'Not signed in'}</strong><span>{store.signedIn ? store.account.email : 'Sign in to back up'}</span></div>
      </div>
      <TextField icon="search" placeholder="Find a setting" />
      <nav>
        {#each panes as p (p.id)}
          <button class:active={p.id === pane} onclick={() => onpane(p.id)}>
            <Icon name={p.icon} size={16} />{p.label}
            {#if p.id === 'activity' && issueCount}<span class="count">{issueCount}</span>{/if}
          </button>
        {/each}
      </nav>
    </aside>
    <main><div class="inner">{@render children()}</div></main>
  </div>
</div>

<style>
  .win { width: 960px; height: 640px; display: flex; flex-direction: column; border-radius: var(--r-lg); overflow: hidden; box-shadow: var(--shadow-window); background: var(--bg-window); }
  .titlebar { height: 44px; display: flex; align-items: center; gap: 12px; padding-left: 14px; flex: none; }
  .back { color: var(--text-3); display: grid; }
  .title { font-size: 12px; }
  .caption { margin-left: auto; display: flex; align-self: stretch; }
  .caption span { width: 46px; display: grid; place-items: center; color: var(--text); }
  .caption span:hover { background: var(--bg-hover); }
  .caption .close:hover { background: #c42b1c; color: #fff; }
  .body { flex: 1; display: flex; min-height: 0; }
  aside { width: 280px; flex: none; padding: 4px 12px 12px 16px; display: flex; flex-direction: column; gap: 14px; }
  .me { display: flex; gap: 12px; align-items: center; padding: 6px 4px 4px; }
  .avatar { width: 52px; height: 52px; border-radius: 50%; background: var(--accent-soft); color: var(--accent); display: grid; place-items: center; }
  .me div { display: flex; flex-direction: column; min-width: 0; }
  .me strong { font-weight: 600; }
  .me span { font-size: 12px; color: var(--text-2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  nav { display: flex; flex-direction: column; gap: 3px; }
  nav button { position: relative; display: flex; align-items: center; gap: 14px; height: 36px; padding: 0 12px; border: 0; background: none; border-radius: 4px; text-align: left; cursor: default; }
  nav button:hover { background: var(--bg-hover); }
  nav button.active { background: var(--bg-selected); }
  nav button.active::before { content: ''; position: absolute; left: 0; top: 9px; bottom: 9px; width: 3px; border-radius: 3px; background: var(--accent); }
  .count { margin-left: auto; min-width: 18px; height: 18px; border-radius: 9px; background: var(--accent); color: var(--accent-text); font-size: 11px; display: grid; place-items: center; }
  main { flex: 1; overflow: auto; background: var(--bg-content); border-top-left-radius: 8px; box-shadow: -1px -1px 0 var(--border); }
  .inner { padding: 28px 36px 36px; display: flex; flex-direction: column; }
</style>
