<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Icon } from '../../ui';
  import TrayIcon from '../TrayIcon.svelte';
  import type { Status } from '../../model/status';

  let { status, open = false, ontray, popover, children }: {
    status: Status; open?: boolean; ontray?: () => void; popover?: Snippet; children?: Snippet;
  } = $props();
</script>

<div class="gnome-desktop">
  <div class="topbar">
    <span class="activities"><i class="on"></i><i></i><i></i></span>
    <span class="clock">Dec 8  14:02</span>
    <div class="right">
      <button class="pill" class:open onclick={ontray} aria-label="Glaze"><TrayIcon {status} size={15} /></button>
      <span class="pill sys"><Icon name="wifi" size={14} /><Icon name="battery" size={16} /><Icon name="power" size={13} /></span>
    </div>
  </div>
  {#if popover && open}
    <div class="popover"><span class="arrow"></span>{@render popover()}</div>
  {/if}
  {#if children}<div class="stage">{@render children()}</div>{/if}
</div>

<style>
  .gnome-desktop { position: relative; width: 100%; height: 100%; overflow: hidden; background: linear-gradient(160deg, #5e81c7 0%, #3d5a99 45%, #26385f 100%); }
  :global(.p-linux.dark) .gnome-desktop { background: linear-gradient(160deg, #2b3d66 0%, #1b2643 50%, #0d121f 100%); }
  .topbar {
    --bar-bg: #000;
    position: absolute; inset: 0 0 auto; height: 32px; display: flex; align-items: center; justify-content: space-between;
    padding: 0 6px; background: var(--bar-bg); color: #fff; font-size: 14px; font-weight: 700; z-index: 2;
  }
  .activities { display: flex; gap: 5px; align-items: center; padding: 0 10px; height: 24px; }
  .activities i { width: 7px; height: 7px; border-radius: 4px; background: rgba(255,255,255,.5); }
  .activities i.on { width: 28px; background: #fff; }
  .clock { position: absolute; left: 50%; transform: translateX(-50%); }
  .right { display: flex; gap: 2px; }
  .pill { display: flex; align-items: center; gap: 8px; height: 24px; padding: 0 10px; border-radius: 99px; border: 0; background: none; color: inherit; }
  button.pill:hover, .pill.open { background: rgba(255,255,255,.18); }
  .popover {
    position: absolute; top: 40px; right: 92px; width: 340px; border-radius: var(--r-pop);
    background: var(--popover-bg); box-shadow: var(--shadow-pop); z-index: 3;
  }
  .arrow { position: absolute; top: -6px; right: 22px; width: 12px; height: 12px; background: var(--popover-bg); transform: rotate(45deg); border-radius: 2px; }
  .stage { position: absolute; inset: 32px 0 0; display: grid; place-items: center; }
</style>
