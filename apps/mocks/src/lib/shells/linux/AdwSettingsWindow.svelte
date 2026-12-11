<script lang="ts">
  /**
   * A libadwaita split view: app-wide pages first, then a Backups group with one row per backup
   * and “Add Backup…” under it.
   */
  import type { Snippet } from 'svelte';
  import { Icon } from '../../ui';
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
  const label = $derived(title ?? panes.find((p) => p.id === current)?.label ?? 'Backups');
  const issueCount = $derived(store.issuesOn('linux').length);
</script>

<div class="win">
  <aside>
    <header class="hb"><span class="hb-btn"><Icon name="search" size={16} /></span><strong>Glaze</strong><span class="hb-btn"><Icon name="list" size={16} /></span></header>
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
      <button onclick={onadd}><span class="plus">+</span>{backups.length ? 'Add Backup…' : 'Set Up a Backup…'}</button>
    </nav>
  </aside>
  <main class:flush>
    <header class="hb"><span></span><strong>{label}</strong><span class="close"><Icon name="x" size={12} /></span></header>
    <div class="scroll"><div class="clamp">{@render children()}</div></div>
  </main>
</div>

<style>
  .win { position: relative; width: 900px; height: 620px; display: flex; border-radius: var(--r-lg); overflow: hidden; box-shadow: var(--shadow-window); background: var(--bg-content); }
  aside { width: 250px; flex: none; background: var(--bg-sidebar); display: flex; flex-direction: column; }
  .hb { height: 47px; flex: none; display: grid; grid-template-columns: 40px 1fr 40px; align-items: center; padding: 0 6px; text-align: center; }
  .hb strong { font-weight: 700; }
  .hb-btn { display: grid; place-items: center; width: 34px; height: 34px; border-radius: 8px; }
  .close { justify-self: end; margin-right: 6px; width: 22px; height: 22px; border-radius: 50%; background: var(--control-bg); display: grid; place-items: center; }
  nav { flex: 1; min-height: 0; overflow: auto; display: flex; flex-direction: column; gap: 2px; padding: 0 8px 8px; }
  nav h2 { margin: 14px 12px 4px; font-size: 13px; font-weight: 700; color: var(--text-2); }
  nav button { flex: none; display: flex; align-items: center; gap: 12px; min-height: 40px; padding: 0 12px; border: 0; background: none; border-radius: 8px; text-align: left; cursor: default; }
  nav button.backup { min-height: 50px; }
  nav button:hover { background: var(--bg-hover); }
  nav button.active { background: var(--bg-selected); }
  nav button :global(.g-icon) { flex: none; }
  nav button :global(.g-icon.warn) { color: var(--warn); }
  .name { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .name > span, small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  small { font-size: 12px; color: var(--text-2); }
  .plus { width: 16px; text-align: center; font-size: 18px; line-height: 1; }
  .count { margin-left: auto; min-width: 20px; height: 20px; border-radius: 10px; background: var(--accent); color: #fff; font-size: 12px; font-weight: 700; display: grid; place-items: center; }
  main { flex: 1; display: flex; flex-direction: column; min-width: 0; }
  .scroll { flex: 1; overflow: auto; }
  .clamp { max-width: 600px; margin: 0 auto; padding: 12px 12px 32px; display: flex; flex-direction: column; }
  main.flush .scroll { overflow: hidden; display: flex; flex-direction: column; }
  main.flush .clamp { flex: 1; min-height: 0; width: 100%; box-sizing: border-box; padding: 0; }
</style>
