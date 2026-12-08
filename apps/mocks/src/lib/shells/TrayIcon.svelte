<script lang="ts">
  /**
   * The status item: a template (monochrome) icon whose state is carried by
   * shape, not colour, so it survives template rendering, tinted modes and
   * colour blindness. Static glyphs only: an animated status item would repaint
   * forever and contradict the low-CPU promise.
   */
  import { Icon, Logo } from '../ui';
  import type { Status } from '../model/status';
  let { status, size = 16 }: { status: Status; size?: number } = $props();
  const badge = $derived(
    status.health === 'attention' ? 'alert-badge'
      : status.health === 'paused' ? 'pause'
      : status.health === 'offline' ? 'cloud-off'
      : status.health === 'signed-out' ? 'off'
      : status.progress !== null ? 'up' : null,
  );
</script>

<span class="tray" class:dim={badge === 'off' || badge === 'cloud-off'}>
  <Logo mono {size} />
  {#if badge && badge !== 'off'}
    <span class="b"><Icon name={badge === 'up' ? 'upload' : badge === 'alert-badge' ? 'alert-circle' : badge} size={9} /></span>
  {/if}
</span>

<style>
  .tray { position: relative; display: inline-grid; place-items: center; }
  .dim :global(svg:first-child) { opacity: .55; }
  .b { position: absolute; right: -4px; bottom: -3px; display: grid; place-items: center; width: 11px; height: 11px; border-radius: 50%; background: var(--bar-bg, #000); --icon-stroke: 3; }
</style>
