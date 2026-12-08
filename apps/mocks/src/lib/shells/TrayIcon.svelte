<script lang="ts">
  /**
   * The status item itself. Template-style (monochrome) like real menu bar /
   * tray icons, with a small state badge so health reads without a click.
   */
  import { Icon, Logo } from '../ui';
  import type { Status } from '../model/status';
  // `symbol`: the macOS app's menu bar icon is the state's own shape (an SF Symbol), nothing else.
  // The other platforms keep the mono logo with a small badge (design only).
  let { status, size = 16, symbol = false }: { status: Status; size?: number; symbol?: boolean } = $props();
  const badge = $derived(
    status.health === 'needs-attention' || status.health === 'needs-full-disk-access' || status.health === 'moved' || status.health === 'needs-setup-finish' ? 'alert'
      : status.health === 'paused' ? 'pause'
      : status.health === 'offline' || status.health === 'not-set-up' || status.health === 'daemon-stopped' ? 'off'
      : status.health === 'backing-up' || status.health === 'first-backup' || status.health === 'seeding' ? 'busy' : null,
  );
</script>

{#if symbol}
  <span class="tray" aria-label="Glaze, {status.headline}"><Icon name={status.icon} {size} /></span>
{:else}
<span class="tray" class:dim={badge === 'off'}>
  <Logo mono {size} />
  {#if badge === 'alert'}<span class="b alert"></span>{/if}
  {#if badge === 'pause'}<span class="b pause"><Icon name="pause" size={7} /></span>{/if}
  {#if badge === 'busy'}<span class="b busy"></span>{/if}
</span>
{/if}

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
