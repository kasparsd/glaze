<script lang="ts">
  /**
   * A native menu drawn from shared Actions: NSMenu metrics on macOS, the
   * Windows 11 context menu on Windows, a GNOME popover menu on Linux.
   * Submenus open on hover (to the left, since menu bar / tray menus sit at
   * the screen's right edge).
   */
  import type { Snippet } from 'svelte';
  import type { Action } from '../model/actions';
  import type { Target } from '../screens/settings/panes';
  import Icon from './Icon.svelte';

  let { actions, onopen, header, icons = true }: {
    actions: Action[]; onopen?: (t: Target) => void; header?: Snippet; icons?: boolean;
  } = $props();
  let openSub = $state<string | null>(null);

  function pick(a: Action) {
    if (a.submenu) { openSub = openSub === a.id ? null : a.id; return; }
    a.run?.();
    if (a.open) onopen?.(a.open);
    openSub = null;
  }
</script>

<div class="g-menu" role="menu">
  {#if header}<div class="header">{@render header()}</div><hr />{/if}
  {#each actions as a (a.id)}
    {#if a.separatorBefore}<hr />{/if}
    <div class="item-wrap" role="none" onmouseenter={() => (openSub = a.submenu ? a.id : null)}>
      <button class="item" class:active={openSub === a.id} role="menuitem" aria-haspopup={a.submenu ? 'menu' : undefined} onclick={() => pick(a)}>
        {#if icons}<span class="ico">{#if a.icon}<Icon name={a.icon} size={15} />{/if}</span>{/if}
        <span class="label">{a.label}</span>
        {#if a.shortcut}<span class="kbd">{a.shortcut}</span>{/if}
        {#if a.submenu}<Icon name="chevron-right" size={12} />{/if}
      </button>
      {#if a.submenu && openSub === a.id}
        <div class="g-menu sub" role="menu">
          {#each a.submenu as s (s.id)}
            <button class="item" role="menuitem" onclick={() => pick(s)}><span class="label">{s.label}</span></button>
          {/each}
        </div>
      {/if}
    </div>
  {/each}
</div>

<style>
  .g-menu { display: flex; flex-direction: column; padding: 5px; min-width: 220px; border-radius: var(--r-pop); background: var(--popover-bg); backdrop-filter: var(--blur); box-shadow: var(--shadow-pop); color: var(--text); }
  .header { padding: 6px 8px 4px; }
  hr { border: 0; border-top: 1px solid var(--separator); margin: 5px 8px; }
  .item-wrap { position: relative; }
  .item { display: flex; align-items: center; gap: 8px; width: 100%; padding: 3px 10px; min-height: 24px; border: 0; background: none; border-radius: 5px; text-align: left; cursor: default; color: inherit; }
  .item:hover, .item.active { background: var(--accent); color: var(--accent-text); }
  .ico { width: 16px; display: grid; place-items: center; color: var(--text-2); }
  .item:hover .ico, .item.active .ico { color: inherit; }
  .label { flex: 1; white-space: nowrap; }
  .kbd { color: var(--text-3); font-size: 12px; }
  .item:hover .kbd { color: inherit; opacity: .8; }
  .sub { position: absolute; right: calc(100% + 2px); top: -5px; z-index: 5; }

  :global(.p-macos) .item .ico { display: none; }
  :global(.p-windows) .g-menu { padding: 4px; border-radius: 8px; min-width: 240px; }
  :global(.p-windows) .item { min-height: 32px; padding: 0 12px; border-radius: 4px; gap: 12px; }
  :global(.p-windows) .item:hover, :global(.p-windows) .item.active { background: var(--bg-hover); color: var(--text); }
  :global(.p-windows) .item:hover .ico { color: var(--text-2); }
  :global(.p-windows) hr { margin: 4px 0; }
  :global(.p-linux) .g-menu { padding: 6px; border-radius: 12px; }
  :global(.p-linux) .item { min-height: 32px; padding: 0 12px; border-radius: 6px; }
  :global(.p-linux) .item:hover, :global(.p-linux) .item.active { background: var(--bg-hover); color: var(--text); }
  :global(.p-linux) .ico { display: none; }
</style>
