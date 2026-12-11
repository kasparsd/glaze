<script lang="ts">
  /**
   * A Windows 11 settings window with a NavigationView: app-wide pages first, then a Backups
   * group with one item per backup and “Add backup” under it, as Accounts apps list accounts.
   */
  import type { Snippet } from 'svelte';
  import { Icon, Logo, TextField } from '../../ui';
  import { panes, type PaneId } from '../../screens/settings/panes';
  import { store } from '../../model/store.svelte';
  import { backupsView } from '../../model/backups.svelte';
  import { backupProblems, destinationName } from '../../model/contract';

  let { current, title, onpane, onbackup, onadd, flush = false, children }: {
    current: PaneId; title?: string; onpane: (p: PaneId) => void; onbackup: (name: string) => void; onadd: () => void;
    /** The page lays itself out and scrolls on its own. */
    flush?: boolean; children: Snippet;
  } = $props();

  const appPanes = panes.filter((p) => p.id === 'general' || p.id === 'performance' || p.id === 'activity' || p.id === 'restore');
  const backups = $derived(store.report.backups.filter((b) => b.registered));
  const selected = $derived(backups.find((x) => x.name === backupsView.selected) ?? backups[0]);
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
      <TextField icon="search" placeholder="Find a setting" />
      <nav aria-label="Settings">
        {#each appPanes as p (p.id)}
          <button class:active={p.id === current} aria-current={p.id === current ? 'page' : undefined} onclick={() => onpane(p.id)}>
            <Icon name={p.icon} size={16} />{p.label}
            {#if p.id === 'activity' && issueCount}<span class="count">{issueCount}</span>{/if}
          </button>
        {/each}

        <h2>Backups</h2>
        {#each backups as b (b.name)}
          <button class="backup" class:active={current === 'backups' && b === selected} aria-current={current === 'backups' && b === selected ? 'page' : undefined} onclick={() => onbackup(b.name)}>
            <Icon name={b.destination === 'backblaze' ? 'cloud' : 'server'} size={16} />
            <span class="name"><span>{b.name}</span><small>{backupsView.paused[b.name] ? 'Paused' : destinationName(b)}</small></span>
            {#if backupProblems(b).length}<Icon name="alert-triangle" size={14} class="warn" />{/if}
          </button>
        {/each}
        <button onclick={onadd}><span class="plus">+</span>{backups.length ? 'Add backup' : 'Set up a backup'}</button>
      </nav>
    </aside>
    <main class:flush>
      {#if title}<h1>{title}</h1>{/if}
      <div class="inner">{@render children()}</div>
    </main>
  </div>
</div>

<style>
  .win { position: relative; width: 960px; height: 640px; display: flex; flex-direction: column; border-radius: var(--r-lg); overflow: hidden; box-shadow: var(--shadow-window); background: var(--bg-window); }
  .titlebar { height: 44px; display: flex; align-items: center; gap: 12px; padding-left: 14px; flex: none; }
  .back { color: var(--text-3); display: grid; }
  .title { font-size: 12px; }
  .caption { margin-left: auto; display: flex; align-self: stretch; }
  .caption span { width: 46px; display: grid; place-items: center; color: var(--text); }
  .caption span:hover { background: var(--bg-hover); }
  .caption .close:hover { background: #c42b1c; color: #fff; }
  .body { flex: 1; display: flex; min-height: 0; }
  aside { width: 280px; flex: none; padding: 4px 12px 12px 16px; display: flex; flex-direction: column; gap: 14px; min-height: 0; }
  nav { flex: 1; min-height: 0; overflow: auto; display: flex; flex-direction: column; gap: 3px; }
  nav h2 { margin: 14px 12px 4px; font-size: 14px; font-weight: 600; }
  nav button { position: relative; flex: none; display: flex; align-items: center; gap: 14px; min-height: 36px; padding: 0 12px; border: 0; background: none; border-radius: 4px; text-align: left; cursor: default; }
  nav button.backup { min-height: 48px; }
  nav button:hover { background: var(--bg-hover); }
  nav button.active { background: var(--bg-selected); }
  nav button.active::before { content: ''; position: absolute; left: 0; top: 9px; bottom: 9px; width: 3px; border-radius: 3px; background: var(--accent); }
  .name { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .name > span, small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  small { font-size: 12px; color: var(--text-2); }
  .plus { width: 16px; text-align: center; font-size: 18px; line-height: 1; }
  nav button :global(.g-icon) { flex: none; }
  nav button :global(.g-icon.warn) { color: var(--warn); }
  .count { margin-left: auto; min-width: 18px; height: 18px; border-radius: 9px; background: var(--accent); color: var(--accent-text); font-size: 11px; display: grid; place-items: center; }
  main { flex: 1; min-width: 0; overflow: auto; background: var(--bg-content); border-top-left-radius: 8px; box-shadow: -1px -1px 0 var(--border); }
  .inner { padding: 28px 36px 36px; display: flex; flex-direction: column; }
  main.flush { display: flex; flex-direction: column; overflow: hidden; }
  main.flush h1 { margin: 0; padding: 24px 36px 12px; font-size: var(--fs-title); font-weight: 600; }
  main.flush .inner { flex: 1; min-height: 0; padding: 0; }
</style>
