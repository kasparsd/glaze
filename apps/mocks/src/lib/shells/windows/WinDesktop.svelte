<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Icon, Logo } from '../../ui';
  import TrayIcon from '../TrayIcon.svelte';
  import type { Status } from '../../model/status';

  let { status, open = false, ontray, popover, menu, menuOpen = false, onmenu, children }: {
    status: Status; open?: boolean; ontray?: () => void; popover?: Snippet; children?: Snippet;
    /** The tray icon's right-click menu, and whether it is up. */
    menu?: Snippet; menuOpen?: boolean; onmenu?: () => void;
  } = $props();
</script>

<div class="win-desktop">
  {#if children}<div class="stage">{@render children()}</div>{/if}
  {#if popover && open}<div class="flyout">{@render popover()}</div>{/if}
  {#if menu && menuOpen}<div class="ctx">{@render menu()}</div>{/if}
  <div class="taskbar">
    <div class="center">
      <span class="start"><i></i><i></i><i></i><i></i></span>
      <span class="tb"><Icon name="search" size={18} /></span>
      <span class="tb"><Icon name="folder" size={18} /></span>
      <span class="tb"><Icon name="monitor" size={18} /></span>
      <!-- Glaze is running when its window is open. -->
      {#if children}<span class="tb running"><Logo size={24} /></span>{/if}
    </div>
    <div class="tray">
      <span class="tb small"><Icon name="chevron-down" size={14} class="up" /></span>
      <!-- A new tray icon starts in the overflow (^) on Windows 11 until the user pins it; the mock draws it pinned. Right-click opens the context menu. -->
      <button class="tb small" class:open={open || menuOpen} onclick={ontray} oncontextmenu={(e) => { e.preventDefault(); onmenu?.(); }} aria-label="Glaze"><TrayIcon {status} size={16} /></button>
      <span class="tb sys"><Icon name="wifi" size={15} /><Icon name="battery" size={17} /></span>
      <span class="clock"><span>14:02</span><span>08/12/2026</span></span>
    </div>
  </div>
</div>

<style>
  .win-desktop { position: relative; width: 100%; height: 100%; overflow: hidden; background: radial-gradient(80% 70% at 50% 85%, #8fb6ff 0%, #3c6fd8 35%, #1c3b8f 65%, #0b1c4a 100%); }
  :global(.p-windows.dark) .win-desktop { background: radial-gradient(80% 70% at 50% 85%, #2f5bd1 0%, #1a2f78 40%, #0b1438 75%, #050914 100%); }
  .taskbar {
    --bar-bg: rgba(238,238,238,.86);
    position: absolute; inset: auto 0 0; height: 48px; display: flex; justify-content: center; align-items: center;
    background: var(--bar-bg); backdrop-filter: var(--blur); border-top: 1px solid rgba(0,0,0,.06); color: var(--text);
  }
  :global(.p-windows.dark) .taskbar { --bar-bg: rgba(28,28,28,.86); border-top-color: rgba(255,255,255,.06); }
  .center { display: flex; gap: 4px; }
  .tb { display: grid; place-items: center; height: 40px; min-width: 40px; border-radius: 4px; border: 0; background: none; color: inherit; }
  .tb.running { position: relative; background: rgba(127,127,127,.12); }
  .tb.running::after { content: ''; position: absolute; bottom: 2px; width: 16px; height: 3px; border-radius: 2px; background: var(--accent); }
  .tb.small { min-width: 28px; height: 32px; }
  .tb.sys { display: flex; gap: 8px; padding: 0 8px; height: 32px; }
  button.tb:hover, .tb.open { background: rgba(127,127,127,.15); }
  .tray :global(.up) { transform: rotate(180deg); }
  .start { display: grid; grid-template-columns: 9px 9px; gap: 1.5px; width: 40px; height: 40px; place-content: center; }
  .start i { width: 9px; height: 9px; background: linear-gradient(135deg, #3ccbf4, #1c7fd6); border-radius: 1px; }
  .tray { position: absolute; right: 8px; top: 0; bottom: 0; display: flex; align-items: center; gap: 2px; }
  .clock { display: flex; flex-direction: column; align-items: flex-end; font-size: 12px; line-height: 1.25; padding: 0 8px; }
  .flyout {
    position: absolute; right: 12px; bottom: 60px; width: 360px; border-radius: var(--r-pop);
    background: var(--popover-bg); backdrop-filter: var(--blur); box-shadow: var(--shadow-pop); z-index: 3;
  }
  .ctx {
    position: absolute; right: 78px; bottom: 56px; border-radius: var(--r-pop);
    background: var(--popover-bg); box-shadow: var(--shadow-pop); z-index: 3;
  }
  .stage { position: absolute; inset: 0 0 48px; display: grid; place-items: center; }
</style>
