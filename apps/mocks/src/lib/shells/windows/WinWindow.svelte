<script lang="ts">
  /**
   * The Glaze window: a WinUI NavigationView. Pages (Overview, Restore, Activity)
   * sit on top; the five Settings panes are listed under a "Settings" section.
   * Pages and panes share one window, so no back arrow is needed.
   */
  import type { Surface } from '../../platforms/Mock.svelte';
  import { Icon, Logo } from '../../ui';
  import { pages, panes, paneLabel, type PageId, type PaneId, type Target } from '../../screens/settings/panes';
  import AppContent from '../../screens/app/AppContent.svelte';
  import SettingsContent from '../../screens/settings/SettingsContent.svelte';

  let { surface, page, onpage, pane, onpane, onsurface, open }: {
    surface: Surface; page: PageId; onpage: (p: PageId) => void; pane: PaneId; onpane: (p: PaneId) => void;
    onsurface?: (s: Surface) => void; open: (t: Target) => void;
  } = $props();

  const inSettings = $derived(surface === 'settings');
  const title = $derived(inSettings ? paneLabel('windows', pane) : pages.find((p) => p.id === page)!.label);

  function goPage(id: PageId) { onpage(id); onsurface?.('app'); }
  function goPane(id: PaneId) { onpane(id); onsurface?.('settings'); }
</script>

<div class="win">
  <header class="titlebar">
    <Logo size={16} />
    <span class="title">Glaze</span>
    <div class="caption">
      <span aria-label="Minimize"><Icon name="minus" size={14} /></span>
      <span aria-label="Maximize"><svg width="10" height="10" aria-hidden="true"><rect x=".5" y=".5" width="9" height="9" fill="none" stroke="currentColor" /></svg></span>
      <span class="close" aria-label="Close"><Icon name="x" size={14} /></span>
    </div>
  </header>
  <div class="body">
    <nav aria-label="Glaze">
      {#each pages as p (p.id)}
        <button class:active={!inSettings && p.id === page} aria-current={!inSettings && p.id === page} onclick={() => goPage(p.id)}>
          <Icon name={p.icon} size={16} /><span>{p.label}</span>
        </button>
      {/each}
      <span class="grow"></span>
      <hr />
      <h4>Settings</h4>
      {#each panes as p (p.id)}
        <button class:active={inSettings && p.id === pane} aria-current={inSettings && p.id === pane} onclick={() => goPane(p.id)}>
          <Icon name={p.icon} size={16} /><span>{paneLabel('windows', p.id)}</span>
        </button>
      {/each}
    </nav>
    <main>
      <!-- Panes and Restore/Activity carry their own PaneHeader; only Overview needs one here. -->
      {#if !inSettings && page === 'overview'}<h1>{title}</h1>{/if}
      <div class="content">
        {#if inSettings}<SettingsContent {pane} onopen={open} />{:else}<AppContent {page} onopen={open} />{/if}
      </div>
    </main>
  </div>
</div>

<style>
  .win { width: 960px; height: 640px; max-width: 100%; max-height: 100%; display: flex; flex-direction: column; border-radius: 8px; overflow: hidden; box-shadow: var(--shadow-window); background: var(--bg-window); color: var(--text); }
  .titlebar { height: 32px; display: flex; align-items: center; gap: 8px; padding-left: 12px; flex: none; }
  .title { font-size: 12px; }
  .caption { margin-left: auto; display: flex; align-self: stretch; }
  .caption span { width: 46px; display: grid; place-items: center; }
  .caption span:hover { background: var(--bg-hover); }
  .caption .close:hover { background: #c42b1c; color: #fff; }
  .body { flex: 1; display: flex; min-height: 0; }
  nav { width: 280px; flex: none; padding: 4px 6px 12px; display: flex; flex-direction: column; gap: 2px; }
  nav button { position: relative; display: flex; align-items: center; gap: 14px; height: 40px; padding: 0 12px; border: 0; background: none; border-radius: 4px; text-align: left; cursor: default; color: inherit; }
  nav button:hover { background: var(--bg-hover); }
  nav button.active { background: var(--bg-selected); }
  nav button.active::before { content: ''; position: absolute; left: 0; top: 11px; bottom: 11px; width: 3px; border-radius: 3px; background: var(--accent); }
  .grow { flex: 1; }
  hr { border: 0; border-top: 1px solid var(--separator); margin: 6px 4px; width: calc(100% - 8px); }
  h4 { margin: 4px 0 2px; padding: 0 12px; font-size: 12px; font-weight: 600; color: var(--text-2); }
  main { flex: 1; overflow: auto; background: var(--bg-content); border-top-left-radius: 8px; box-shadow: -1px -1px 0 var(--border); padding: 24px 36px 36px; }
  h1 { margin: 0 0 20px; font-size: 28px; line-height: 36px; font-weight: 600; }
  .content { display: flex; flex-direction: column; }
</style>
