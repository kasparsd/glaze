<script lang="ts">
  /**
   * The status item itself. Template-style (monochrome) like real menu bar /
   * tray icons, with a small state badge so health reads without a click.
   */
  import { Icon, Logo } from '../ui';
  import type { Status } from '../model/status';
  let { status, size = 16 }: { status: Status; size?: number } = $props();
  const badge = $derived(
    status.health === 'attention' ? 'alert' : status.health === 'paused' ? 'pause' : status.health === 'offline' || status.health === 'signed-out' ? 'off' : status.progress !== null ? 'busy' : null,
  );
</script>

<span class="tray" class:dim={badge === 'off'}>
  <Logo mono {size} />
  {#if badge === 'alert'}<span class="b alert"></span>{/if}
  {#if badge === 'pause'}<span class="b pause"><Icon name="pause" size={7} /></span>{/if}
  {#if badge === 'busy'}<span class="b busy"></span>{/if}
</span>

<style>
  .tray { position: relative; display: inline-grid; place-items: center; }
  .dim { opacity: .5; }
  .b { position: absolute; right: -3px; bottom: -1px; width: 7px; height: 7px; border-radius: 50%; display: grid; place-items: center; }
  .alert { background: #ff9f0a; box-shadow: 0 0 0 1.5px var(--bar-bg, #000); }
  .pause { width: 9px; height: 9px; background: currentColor; color: inherit; }
  .pause :global(.g-icon) { color: var(--bar-bg, #000); --icon-stroke: 4; }
  .busy { border: 1.5px solid currentColor; border-right-color: transparent; background: none; animation: spin 1s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
</style>
