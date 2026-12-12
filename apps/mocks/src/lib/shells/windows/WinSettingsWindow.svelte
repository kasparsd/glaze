<script lang="ts">
  /**
   * A Windows 11 settings window as the WinUI scaffold builds it (apps/glaze-windows, Settings/SettingsWindow.xaml): a title bar
   * with the pane-toggle button, then a NavigationView: app-wide pages first, then a "Backups" section header with one
   * single-line item per backup and “Add backup” under it, as Accounts apps list accounts. Warnings and counts are InfoBadges.
   * Updates and License are footer items, pinned at the bottom of the pane below the backups (NavigationView.FooterMenuItems);
   * a dot on Updates says an update is waiting.
   */
  import type { Snippet } from 'svelte';
  import { Icon, InfoBadge, Logo } from '../../ui';
  import { panes, type PaneId } from '../../screens/settings/panes';
  import { store } from '../../model/store.svelte';
  import { backupsView } from '../../model/backups.svelte';
  import { backupProblems } from '../../model/contract';
  import { winUpdates } from '../../model/updates.svelte';

  let { current, title, onpane, onbackup, onadd, flush = false, children }: {
    current: PaneId; title?: string; onpane: (p: PaneId) => void; onbackup: (name: string) => void; onadd: () => void;
    /** The page lays itself out and scrolls on its own. */
    flush?: boolean; children: Snippet;
  } = $props();

  /** Segoe Fluent Icons for the pages: a gear, a pulse, a clock with history arrow, a restore arrow. */
  const glyph = { general: 'settings', performance: 'pulse', activity: 'history', restore: 'rotate-ccw' } as const;
  const appPanes = panes.filter((p) => p.id === 'general' || p.id === 'performance' || p.id === 'activity' || p.id === 'restore');
  const backups = $derived(store.report.backups.filter((b) => b.registered));
  const selected = $derived(backups.find((x) => x.name === backupsView.selected) ?? backups[0]);
  const issueCount = $derived(store.issuesOn('windows').length);
</script>

<div class="win">
  <header class="titlebar">
    <button class="toggle" aria-label="Toggle navigation pane"><Icon name="menu" size={16} /></button>
    <Logo size={16} />
    <span class="title">Glaze settings</span>
    <div class="caption">
      <span><Icon name="minus" size={14} /></span><span><svg width="10" height="10"><rect x=".5" y=".5" width="9" height="9" fill="none" stroke="currentColor" /></svg></span><span class="close"><Icon name="x" size={14} /></span>
    </div>
  </header>
  <div class="body">
    <aside>
      <nav aria-label="Settings">
        <div class="items">
        {#each appPanes as p (p.id)}
          <button class:active={p.id === current} aria-current={p.id === current ? 'page' : undefined} onclick={() => onpane(p.id)}>
            <Icon name={glyph[p.id as keyof typeof glyph]} size={16} />{p.label}
            {#if p.id === 'activity' && issueCount}<span class="badge"><InfoBadge value={issueCount} /></span>{/if}
          </button>
        {/each}

        <hr />
        <h2>Backups</h2>
        {#each backups as b (b.name)}
          <button class="backup" class:active={current === 'backups' && b === selected} aria-current={current === 'backups' && b === selected ? 'page' : undefined} onclick={() => onbackup(b.name)}>
            <Icon name={b.destination === 'backblaze' ? 'cloud' : 'drive'} size={16} />
            <span class="name">{b.name}</span>
            {#if backupProblems(b).length}<span class="badge"><InfoBadge caution label="Needs attention" /></span>{/if}
          </button>
        {/each}
        <button onclick={onadd}><Icon name="plus" size={16} />{backups.length ? 'Add backup' : 'Set up a backup'}</button>
        </div>
        <div class="footer-items">
          <button class:active={current === 'updates'} aria-current={current === 'updates' ? 'page' : undefined} onclick={() => onpane('updates')}>
            <Icon name="refresh" size={16} />Updates
            {#if winUpdates.badge !== 'none'}<span class="badge"><InfoBadge dot caution={winUpdates.badge === 'important'} label={winUpdates.badge === 'important' ? 'Important update available' : 'Update available'} /></span>{/if}
          </button>
          <button class:active={current === 'license'} aria-current={current === 'license' ? 'page' : undefined} onclick={() => onpane('license')}>
            <Icon name="heart" size={16} />License
          </button>
        </div>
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
  .titlebar { height: 44px; display: flex; align-items: center; gap: 12px; padding-left: 16px; flex: none; }
  .toggle { display: grid; place-items: center; width: 40px; height: 36px; margin-left: -6px; border: 0; border-radius: 4px; background: none; color: var(--text); cursor: default; }
  .toggle:hover { background: var(--bg-hover); }
  .title { font-size: 12px; margin-left: -4px; }
  .caption { margin-left: auto; display: flex; align-self: stretch; }
  .caption span { width: 46px; display: grid; place-items: center; color: var(--text); }
  .caption span:hover { background: var(--bg-hover); }
  .caption .close:hover { background: #c42b1c; color: #fff; }
  .body { flex: 1; display: flex; min-height: 0; }
  aside { width: 280px; flex: none; padding: 4px 4px 12px 4px; display: flex; flex-direction: column; min-height: 0; }
  nav { flex: 1; min-height: 0; display: flex; flex-direction: column; gap: 4px; padding: 0 4px; }
  .items { flex: 1; min-height: 0; overflow: auto; display: flex; flex-direction: column; gap: 4px; }
  .footer-items { flex: none; display: flex; flex-direction: column; gap: 4px; }
  nav hr { flex: none; width: 100%; margin: 4px 0; border: 0; border-top: 1px solid var(--separator-strong); }
  nav h2 { margin: 6px 12px 2px; font-size: 14px; font-weight: 400; color: var(--text-2); }
  nav button { position: relative; flex: none; display: flex; align-items: center; gap: 14px; min-height: 36px; padding: 0 12px; border: 0; background: none; border-radius: 4px; text-align: left; cursor: default; font: inherit; color: var(--text); }
    nav button:hover { background: var(--bg-hover); }
  nav button.active { background: var(--bg-selected); }
  nav button.active::before { content: ''; position: absolute; left: 0; top: 10px; bottom: 10px; width: 3px; border-radius: 3px; background: var(--accent); }
  .name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  nav button :global(.g-icon) { flex: none; }
  .badge { margin-left: auto; display: grid; }
  main { flex: 1; min-width: 0; overflow: auto; background: var(--bg-content); border-top-left-radius: 8px; box-shadow: -1px -1px 0 var(--border); }
  .inner { padding: 28px 36px 36px; display: flex; flex-direction: column; }
  main.flush { display: flex; flex-direction: column; overflow: hidden; }
  main.flush h1 { margin: 0; padding: 24px 36px 8px; font-size: var(--fs-title); font-weight: 600; line-height: 36px; }
  main.flush .inner { flex: 1; min-height: 0; padding: 0; }
</style>
