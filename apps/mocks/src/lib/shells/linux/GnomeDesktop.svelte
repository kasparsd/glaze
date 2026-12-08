<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Icon } from '../../ui';
  import TrayIcon from '../TrayIcon.svelte';
  import type { Status } from '../../model/status';

  /**
   * Stock GNOME shell: top bar with Activities, clock and the system menu. There
   * is no tray; Glaze only appears inside Quick Settings (Background Apps) and
   * in notification banners. `indicator` shows the KDE/Ubuntu-style status icon.
   */
  let { status, open = false, onsystem, indicator = false, quick, banner, children }: {
    status: Status; open?: boolean; onsystem?: () => void; indicator?: boolean;
    quick?: Snippet; banner?: Snippet; children?: Snippet;
  } = $props();
</script>

<div class="gnome-desktop">
  <div class="topbar">
    <span class="activities"><i class="on"></i><i></i><i></i></span>
    <span class="clock">Dec 8  14:02</span>
    <div class="right">
      {#if indicator}<span class="pill"><TrayIcon {status} size={15} /></span>{/if}
      <button class="pill sys" class:open onclick={onsystem} aria-label="System menu"><Icon name="wifi" size={14} /><Icon name="battery" size={16} /><Icon name="power" size={13} /></button>
    </div>
  </div>
  {#if banner}<div class="banner-slot">{@render banner()}</div>{/if}
  {#if quick && open}<div class="quick">{@render quick()}</div>{/if}
  {#if children}<div class="stage">{@render children()}</div>{/if}
</div>

<style>
  .gnome-desktop { position: relative; width: 100%; height: 100%; overflow: hidden; background: linear-gradient(160deg, #5e81c7 0%, #3d5a99 45%, #26385f 100%); }
  :global(.p-linux.dark) .gnome-desktop { background: linear-gradient(160deg, #2b3d66 0%, #1b2643 50%, #0d121f 100%); }
  .topbar {
    position: absolute; inset: 0 0 auto; height: 32px; display: flex; align-items: center; justify-content: space-between;
    padding: 0 6px; background: #000; color: #fff; font-size: 14px; font-weight: 700; z-index: 4;
  }
  .activities { display: flex; gap: 5px; align-items: center; padding: 0 10px; height: 24px; }
  .activities i { width: 7px; height: 7px; border-radius: 4px; background: rgba(255,255,255,.5); }
  .activities i.on { width: 28px; background: #fff; }
  .clock { position: absolute; left: 50%; transform: translateX(-50%); }
  .right { display: flex; gap: 2px; }
  .pill { display: flex; align-items: center; gap: 8px; height: 24px; padding: 0 10px; border-radius: 99px; border: 0; background: none; color: inherit; }
  button.pill:hover, .pill.open { background: rgba(255,255,255,.18); }
  .quick { position: absolute; top: 38px; right: 8px; width: 380px; z-index: 5; }
  .banner-slot { position: absolute; top: 40px; left: 50%; transform: translateX(-50%); z-index: 3; }
  .stage { position: absolute; inset: 32px 0 0; display: grid; place-items: center; }
</style>
