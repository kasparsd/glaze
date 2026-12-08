<script lang="ts">
  /** AdwNavigationSplitView: sidebar of pages, content with a header bar and primary menu. */
  import { Icon } from '../../ui';
  import { pages, type PageId, type Target } from '../../screens/settings/panes';
  import AppContent from '../../screens/app/AppContent.svelte';

  let { page, onpage, onopen, dim = false }: {
    page: PageId; onpage: (p: PageId) => void; onopen?: (t: Target) => void; dim?: boolean;
  } = $props();
  let menu = $state(false);
  const label = $derived(pages.find((p) => p.id === page)!.label);
</script>

<div class="win" class:dim>
  <aside>
    <header class="hb"><span class="side-title">Glaze</span></header>
    <nav>
      {#each pages as p (p.id)}
        <button class:active={p.id === page} onclick={() => onpage(p.id)}>
          <Icon name={p.icon} size={16} />{p.label}
        </button>
      {/each}
    </nav>
  </aside>
  <main>
    <header class="hb">
      <strong>{label}</strong>
      <span class="end">
        <span class="menu-wrap">
          <button class="icon" class:on={menu} aria-label="Main menu" aria-haspopup="menu" onclick={() => (menu = !menu)}>
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M2 3.5h12M2 8h12M2 12.5h12" /></svg>
          </button>
          {#if menu}
            <div class="pop" role="menu">
              <button role="menuitem" onclick={() => { menu = false; onopen?.('general'); }}>Preferences</button>
              <button role="menuitem" onclick={() => (menu = false)}><span>Keyboard shortcuts</span><kbd>Ctrl+?</kbd></button>
              <button role="menuitem" onclick={() => (menu = false)}>About Glaze</button>
            </div>
          {/if}
        </span>
        <span class="close"><Icon name="x" size={12} /></span>
      </span>
    </header>
    <div class="scroll"><div class="clamp"><AppContent {page} {onopen} /></div></div>
  </main>
  {#if dim}<div class="scrim"></div>{/if}
</div>

<style>
  .win { position: relative; width: 940px; height: 620px; max-width: 100%; max-height: 100%; display: flex; border-radius: var(--r-lg); overflow: hidden; box-shadow: var(--shadow-window); background: var(--bg-content); color: var(--text); }
  aside { width: 240px; flex: none; background: var(--bg-sidebar); display: flex; flex-direction: column; border-right: 1px solid var(--border); }
  .hb { height: 47px; flex: none; display: flex; align-items: center; justify-content: center; padding: 0 6px; position: relative; }
  main .hb { justify-content: center; }
  .hb strong, .side-title { font-weight: 700; }
  .end { position: absolute; right: 6px; display: flex; align-items: center; gap: 6px; }
  .icon { width: 34px; height: 34px; display: grid; place-items: center; border: 0; border-radius: 8px; background: none; color: inherit; cursor: default; }
  .icon:hover, .icon.on { background: var(--bg-selected); }
  .close { width: 24px; height: 24px; border-radius: 50%; background: var(--control-bg); display: grid; place-items: center; margin: 0 4px 0 2px; }
  .menu-wrap { position: relative; }
  .pop { position: absolute; right: 0; top: 40px; z-index: 5; min-width: 220px; padding: 6px; border-radius: 12px; background: var(--popover-bg); box-shadow: var(--shadow-pop); display: flex; flex-direction: column; }
  .pop button { display: flex; justify-content: space-between; gap: 16px; align-items: center; height: 34px; padding: 0 12px; border: 0; border-radius: 6px; background: none; color: inherit; text-align: left; cursor: default; }
  .pop button:hover { background: var(--bg-hover); }
  kbd { font: inherit; font-size: 12.5px; color: var(--text-3); }
  nav { display: flex; flex-direction: column; gap: 2px; padding: 6px; }
  nav button { display: flex; align-items: center; gap: 12px; height: 40px; padding: 0 12px; border: 0; background: none; color: inherit; border-radius: 8px; text-align: left; cursor: default; }
  nav button:hover { background: var(--bg-hover); }
  nav button.active { background: var(--bg-selected); }
  main { flex: 1; display: flex; flex-direction: column; min-width: 0; }
  .scroll { flex: 1; overflow: auto; }
  .clamp { max-width: 640px; margin: 0 auto; padding: 18px 16px 32px; }
  .scrim { position: absolute; inset: 0; background: rgba(0,0,0,.4); }
</style>
