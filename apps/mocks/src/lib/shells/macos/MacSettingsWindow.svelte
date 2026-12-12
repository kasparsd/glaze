<script lang="ts">
  /**
   * A macOS Settings window with a sidebar (SwiftUI `Settings` + `NavigationSplitView`): app-wide
   * panes first, then a Backups section with one row per backup. Add Backup is in the toolbar
   * (HIG: Sidebars, no key actions at the bottom); Remove is on the backup's page and its row menu.
   */
  import type { Snippet } from 'svelte';
  import { Icon } from '../../ui';
  import { macPane, macPanes, type PaneId } from '../../screens/settings/panes';
  import { store } from '../../model/store.svelte';
  import { backupsView } from '../../model/backups.svelte';
  import { backupProblems, destinationName } from '../../model/contract';
  import type { Purpose } from '../../model/setup.svelte';

  let { pane, onpane, onclose, onadd, onsetup, children }: {
    pane: PaneId; onpane: (p: PaneId) => void; onclose?: () => void;
    onadd?: (copyFrom?: string) => void; onsetup?: (mode: Purpose | null) => void; children: Snippet;
  } = $props();

  const current = $derived(macPane(pane));
  const backups = $derived(store.report.backups.filter((b) => b.registered));
  const selected = $derived(backups.find((x) => x.name === backupsView.selected) ?? backups[0]);
  const title = $derived(current === 'backups' ? (selected?.name ?? 'Backups') : macPanes.find((p) => p.id === current)!.label);
  const issueCount = $derived(store.issuesOn('macos').length);

  const open = (name: string) => { backupsView.selected = name; backupsView.removing = false; onpane('backups'); };
  const add = () => (backups.length ? onadd?.() : onsetup?.(null));
  const remove = (name: string) => { open(name); backupsView.removing = true; };
  let rowMenu = $state<{ name: string; x: number; y: number } | null>(null);
</script>

<svelte:window onclick={() => (rowMenu = null)} />

<div class="win" role="dialog" aria-label="Settings">
  <aside>
    <div class="lights"><button class="r" aria-label="Close" onclick={() => onclose?.()}></button><span></span><span></span></div>
    <nav aria-label="Settings">
      {#each macPanes as p (p.id)}
        <button class="row" class:active={p.id === current} aria-pressed={p.id === current} onclick={() => onpane(p.id)}>
          <span class="ico"><Icon name={p.icon} size={15} /></span>
          {p.label}
          {#if p.id === 'activity' && issueCount}<span class="count">{issueCount}</span>{/if}
        </button>
      {/each}

      <h2>Backups</h2>
      {#each backups as b (b.name)}
        {@const active = current === 'backups' && b === selected}
        <button class="row backup" class:active aria-pressed={active} onclick={() => open(b.name)}
          oncontextmenu={(e) => { e.preventDefault(); const r = e.currentTarget.getBoundingClientRect(); rowMenu = { name: b.name, x: 40, y: e.currentTarget.offsetTop + r.height - 6 }; }}>
          <span class="ico"><Icon name={b.destination === 'backblaze' ? 'cloud' : 'server'} size={15} /></span>
          <span class="name"><span>{b.name}</span><small>{backupsView.paused[b.name] ? 'Paused' : destinationName(b)}</small></span>
          {#if backupProblems(b).length}<Icon name="alert-triangle" size={13} class="warn" />{/if}
        </button>
      {:else}
        <p>No backups yet</p>
      {/each}
    </nav>
    {#if rowMenu}
      <div class="ctx" role="menu" style:left="{rowMenu.x}px" style:top="{rowMenu.y}px">
        <button role="menuitem" onclick={() => remove(rowMenu!.name)}>Remove Backup…</button>
      </div>
    {/if}
  </aside>
  <main>
    <header><strong>{title}</strong>{#if backups.length && current === 'backups'}<button class="add" aria-label="Add Backup" title="Add Backup…" onclick={add}>+</button>{/if}</header>
    <div class="content">{@render children()}</div>
  </main>
</div>

<style>
  .win { position: relative; width: 780px; height: 580px; display: flex; border-radius: var(--r-lg); overflow: hidden; box-shadow: var(--shadow-window); background: var(--bg-content); color: var(--text); }
  button { font: inherit; color: inherit; cursor: default; }
  aside { width: 220px; flex: none; display: flex; flex-direction: column; background: var(--bg-sidebar); backdrop-filter: var(--blur); border-right: .5px solid var(--separator); }
  .lights { display: flex; gap: 8px; padding: 14px 14px 18px; }
  .lights button, .lights span { width: 12px; height: 12px; border-radius: 50%; border: 0; padding: 0; background: var(--text-3); opacity: .5; }
  .lights .r { background: #ff5f57; opacity: 1; }
  nav { flex: 1; min-height: 0; overflow: auto; display: flex; flex-direction: column; gap: 1px; padding: 0 10px; }
  h2 { margin: 16px 7px 4px; font-size: 11px; font-weight: 600; color: var(--text-2); }
  nav p { margin: 2px 7px; font-size: 12px; color: var(--text-2); }
  .row { flex: none; display: flex; align-items: center; gap: 8px; padding: 5px 7px; border: 0; background: none; border-radius: 6px; text-align: left; }
  .row.active { background: var(--bg-selected); }
  .ico { flex: none; width: 20px; height: 20px; display: grid; place-items: center; color: var(--accent); }
  .name { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .name > span, small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  small { font-size: 11px; color: var(--text-2); }
  .row :global(.g-icon.warn) { flex: none; color: var(--warn); }
  .count { margin-left: auto; font-size: 11px; color: var(--text-2); }
  aside { position: relative; }
  .ctx { position: absolute; z-index: 3; padding: 4px; border-radius: 10px; background: var(--bg-window); box-shadow: var(--shadow-window), 0 0 0 .5px var(--border); }
  .ctx button { border: 0; background: none; padding: 4px 12px; border-radius: 6px; font-size: 13px; white-space: nowrap; }
  .ctx button:hover { background: var(--accent); color: var(--accent-text); }
  .add { margin-left: auto; width: 30px; height: 28px; border: 0; border-radius: 999px; background: var(--control-bg); box-shadow: 0 0 0 .5px var(--control-border), 0 1px 2px rgba(0,0,0,.1); font-size: 18px; line-height: 1; }
  main { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  header { flex: none; height: 52px; display: flex; align-items: center; padding: 0 16px 0 24px; }
  header strong { font-size: 15px; font-weight: 600; }
  .content { flex: 1; min-height: 0; }
</style>
