<script lang="ts">
  /**
   * The macOS Settings window as AppKit draws it for a `Window` with a `NavigationSplitView`: a
   * full-height sidebar with Add Backup beside the window controls, and the pane's name as the
   * window title. Updates and License, then a Backups section with one row per backup.
   */
  import type { Snippet } from 'svelte';
  import { Icon } from '../../ui';
  import { macPane, macPanes, type PaneId } from '../../screens/settings/panes';
  import { store } from '../../model/store.svelte';
  import { backupsView } from '../../model/backups.svelte';
  import { backupProblems, destinationName } from '../../model/contract';

  let { pane, onpane, onclose, onadd, children }: {
    pane: PaneId; onpane: (p: PaneId) => void; onclose?: () => void;
    onadd?: (copyFrom?: string) => void; children: Snippet;
  } = $props();

  const current = $derived(macPane(pane));
  const backups = $derived(store.report.backups.filter((b) => b.registered));
  const selected = $derived(backups.find((x) => x.name === backupsView.selected) ?? backups[0]);
  const title = $derived(current === 'backups' ? (selected?.name ?? 'Glaze Settings') : macPanes.find((p) => p.id === current)!.label);

  const open = (name: string) => { backupsView.selected = name; backupsView.removing = false; onpane('backups'); };
  const remove = (name: string) => { open(name); backupsView.removing = true; };
  let rowMenu = $state<{ name: string; x: number; y: number } | null>(null);
</script>

<svelte:window onclick={() => (rowMenu = null)} />

<div class="win" role="dialog" aria-label="Settings">
  <aside>
    <div class="lights"><button class="r" aria-label="Close" onclick={() => onclose?.()}></button><span></span><span></span>
      <button class="add" aria-label="Add Backup" title="Add Backup…" disabled={!backups.length} onclick={() => onadd?.()}>+</button>
    </div>
    <nav aria-label="Settings">
      {#each macPanes as p (p.id)}
        <button class="row" class:active={p.id === current} aria-pressed={p.id === current} onclick={() => onpane(p.id)}>
          <span class="ico"><Icon name={p.icon} size={15} /></span>
          {p.label}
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
      {/each}
    </nav>
    {#if rowMenu}
      <div class="ctx" role="menu" style:left="{rowMenu.x}px" style:top="{rowMenu.y}px">
        <button role="menuitem" onclick={() => remove(rowMenu!.name)}>Remove Backup…</button>
      </div>
    {/if}
  </aside>
  <main>
    <header><strong>{title}</strong></header>
    <div class="content">{@render children()}</div>
  </main>
</div>

<style>
  .win { position: relative; width: 760px; height: 572px; display: flex; border-radius: var(--r-lg); overflow: hidden; box-shadow: var(--shadow-window); background: var(--bg-content); color: var(--text); }
  button { font: inherit; color: inherit; cursor: default; }
  aside { width: 220px; flex: none; display: flex; flex-direction: column; background: var(--bg-sidebar); backdrop-filter: var(--blur); border-right: .5px solid var(--separator); }
  .lights { flex: none; height: 52px; display: flex; align-items: center; gap: 11px; padding: 0 0 0 19px; }
  .lights > :not(.add) { width: 12px; height: 12px; border-radius: 50%; border: 0; padding: 0; background: var(--text-3); opacity: .5; }
  .lights > .r { background: #ff5f57; opacity: 1; }
  .lights > span:first-of-type { background: #febc2e; opacity: 1; }
  nav { flex: 1; min-height: 0; overflow: auto; display: flex; flex-direction: column; gap: 1px; padding: 0 10px; }
  h2 { margin: 16px 7px 4px; font-size: 11px; font-weight: 600; color: var(--text-2); }
  .row { flex: none; display: flex; align-items: center; gap: 8px; padding: 5px 7px; border: 0; background: none; border-radius: 6px; text-align: left; }
  .row.active { background: var(--accent); color: var(--accent-text); }
  .row.active .ico, .row.active small { color: inherit; }
  .ico { flex: none; width: 20px; height: 20px; display: grid; place-items: center; color: var(--accent); }
  .name { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .name > span, small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  small { font-size: 11px; color: var(--text-2); }
  .row :global(.g-icon.warn) { flex: none; color: var(--warn); }
  aside { position: relative; }
  .ctx { position: absolute; z-index: 3; padding: 4px; border-radius: 10px; background: var(--bg-window); box-shadow: var(--shadow-window), 0 0 0 .5px var(--border); }
  .ctx button { border: 0; background: none; padding: 4px 12px; border-radius: 6px; font-size: 13px; white-space: nowrap; }
  .ctx button:hover { background: var(--accent); color: var(--accent-text); }
  .add { margin-left: 8px; width: 36px; height: 36px; padding: 0; border: 0; border-radius: 999px; background: var(--control-bg); box-shadow: 0 0 0 .5px var(--control-border), 0 1px 3px rgba(0,0,0,.08); font-size: 20px; font-weight: 300; line-height: 1; }
  .add:disabled { opacity: .35; }
  main { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  header { flex: none; height: 52px; display: flex; align-items: center; padding: 0 20px; }
  header strong { font-size: 15px; font-weight: 600; }
  .content { flex: 1; min-height: 0; }
  /* Push buttons in a grouped form: filled, rounded rectangle, no border or shadow. */
  .content :global(.g-btn:not(.primary)) { border-color: transparent; background: var(--bg-selected); box-shadow: none; }
</style>
