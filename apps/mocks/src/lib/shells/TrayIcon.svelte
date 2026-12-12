<script lang="ts">
  /**
   * The status item itself. Template-style (monochrome) like real menu bar /
   * tray icons, with a small state badge so health reads without a click.
   * While uploading, the muffin turns; with Reduce Motion it gets a ring instead.
   * Paused and attention sit in an outline circle that overlaps the muffin.
   */
  import { Icon, Logo } from '../ui';
  import type { Status } from '../model/status';
  // Every platform shows the mono muffin with a small badge; the macOS app draws the same
  // (Implemented: apps/glaze-macos/Sources/GlazeUI/MenuBarIcon.swift). `symbol` shows the state's
  // SF Symbol instead, as the macOS menu's first line does.
  let { status, size = 16, symbol = false }: { status: Status; size?: number; symbol?: boolean } = $props();
  const badge = $derived(
    status.health === 'needs-attention' || status.health === 'needs-full-disk-access' || status.health === 'moved' || status.health === 'needs-setup-finish' ? 'alert'
      : status.health === 'paused' ? 'pause'
      : status.health === 'offline' || status.health === 'not-set-up' || status.health === 'daemon-stopped' ? 'off'
      : status.health === 'backing-up' || status.health === 'first-backup' || status.health === 'seeding' ? 'busy' : null,
  );
  const circled = $derived(badge === 'alert' || badge === 'pause');
</script>

{#if symbol}
  <span class="tray" aria-label="Glaze, {status.headline}"><Icon name={status.icon} {size} /></span>
{:else}
<span class="tray" class:dim={badge === 'off'} style:--s="{size}px">
  <span class="mark" class:cut={circled}><Logo mono {size} spin={badge === 'busy'} /></span>
  {#if circled}
    <svg class="circle" class:alert={badge === 'alert'} viewBox="0 0 20 20" aria-hidden="true">
      <circle cx="10" cy="10" r="8.75" fill="none" stroke="currentColor" stroke-width="2"/>
      {#if badge === 'pause'}
        <path d="M7.75 6.5v7M12.25 6.5v7" stroke="currentColor" stroke-width="2.25" stroke-linecap="round"/>
      {:else}
        <path d="M10 5.75v5M10 14v.1" stroke="currentColor" stroke-width="2.5" stroke-linecap="round"/>
      {/if}
    </svg>
  {/if}
  {#if badge === 'busy'}<span class="busy"></span>{/if}
</span>
{/if}

<style>
  .tray { position: relative; display: inline-grid; place-items: center; }
  .dim { opacity: .5; }
  .mark { display: grid; }
  /* A gap in the muffin so the circle reads on any bar colour. */
  .cut { mask-image: radial-gradient(circle at 78% 76%, transparent calc(var(--s) * .41), #000 calc(var(--s) * .41 + .5px)); }
  .circle { position: absolute; width: calc(var(--s) * .68); height: calc(var(--s) * .68); left: calc(var(--s) * .44); top: calc(var(--s) * .42); }
  .alert { color: #ff9f0a; }
  .busy { display: none; position: absolute; right: -3px; bottom: -1px; width: 7px; height: 7px; border-radius: 50%; border: 1.5px solid currentColor; border-right-color: transparent; }
  @media (prefers-reduced-motion: reduce) { .busy { display: block; } }
</style>
