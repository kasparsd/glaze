<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Icon } from '../../ui';
  import TrayIcon from '../TrayIcon.svelte';
  import type { Status } from '../../model/status';

  let { status, open = false, ontray, popover, children }: {
    status: Status; open?: boolean; ontray?: () => void; popover?: Snippet; children?: Snippet;
  } = $props();
</script>

<div class="mac-desktop">
  <div class="menubar">
    <div class="left">
      <!-- Stand-in for the Apple menu: a plain dot, not Apple's logo, and not a cloud that could read as a backup brand. -->
      <span class="apple" aria-hidden="true"><svg width="12" height="12" viewBox="0 0 12 12"><circle cx="6" cy="6" r="5.5" fill="currentColor" /></svg></span>
      <strong>Finder</strong><span>File</span><span>Edit</span><span>View</span><span>Go</span><span>Window</span><span>Help</span>
    </div>
    <div class="right">
      <button class="item" class:open onclick={ontray} aria-label="Glaze"><TrayIcon {status} size={16} symbol /></button>
      <span class="item"><Icon name="battery" size={17} /></span>
      <span class="item"><Icon name="wifi" size={15} /></span>
      <span class="item"><Icon name="search" size={14} /></span>
      <span class="item">Tue 8 Dec  14:02</span>
    </div>
  </div>
  {#if popover && open}
    <div class="popover">{@render popover()}</div>
  {/if}
  {#if children}<div class="stage">{@render children()}</div>{/if}
</div>

<style>
  .mac-desktop {
    position: relative; width: 100%; height: 100%; overflow: hidden;
    background: radial-gradient(120% 90% at 20% 10%, #f6c7a8 0%, #c98bb9 35%, #5b6bbf 70%, #263a7a 100%);
  }
  :global(.p-macos.dark) .mac-desktop { background: radial-gradient(120% 90% at 20% 10%, #6a3d5c 0%, #33306b 40%, #121a3d 75%, #070a18 100%); }
  .menubar {
    --bar-bg: rgba(240,240,245,.6);
    position: absolute; inset: 0 0 auto; height: 28px; display: flex; justify-content: space-between; align-items: center;
    padding: 0 10px; background: var(--bar-bg); backdrop-filter: var(--blur); color: #000; font-size: 13px; z-index: 2;
  }
  :global(.p-macos.dark) .menubar { --bar-bg: rgba(30,30,34,.55); color: #fff; }
  .left, .right { display: flex; align-items: center; gap: 16px; }
  .right { gap: 4px; }
  .apple { display: grid; margin-right: 2px; }
  .item { display: grid; place-items: center; height: 22px; padding: 0 7px; border-radius: 5px; border: 0; background: none; color: inherit; font: inherit; }
  button.item:hover, .item.open { background: rgba(0,0,0,.12); }
  :global(.p-macos.dark) button.item:hover, :global(.p-macos.dark) .item.open { background: rgba(255,255,255,.18); }
  .popover {
    position: absolute; top: 34px; right: 148px; width: 330px; border-radius: var(--r-pop); z-index: 3;
    background: var(--popover-bg); backdrop-filter: var(--blur); box-shadow: var(--shadow-pop);
  }
  .stage { position: absolute; inset: 28px 0 0; display: grid; place-items: center; }
</style>
