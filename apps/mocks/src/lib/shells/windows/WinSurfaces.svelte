<script lang="ts">
  /**
   * Every windows surface of the app. Mock.svelte hands over the surface and the
   * page/pane state; this file decides which native shell shows it.
   */
  import type { Surface } from '../../platforms/Mock.svelte';
  import type { Status } from '../../model/status';
  import type { PageId, PaneId, Target } from '../../screens/settings/panes';
  import { Icon, Logo, Menu } from '../../ui';
  import { glanceActions } from '../../model/actions';
  import StatusMenu from '../../screens/StatusMenu.svelte';
  import WinDesktop from './WinDesktop.svelte';
  import WinWindow from './WinWindow.svelte';
  import WinSetup from './WinSetup.svelte';
  import WinToast from './WinToast.svelte';

  let { surface, status, page, onpage, pane, onpane, onsurface, open }: {
    surface: Surface; status: Status; page: PageId; onpage: (p: PageId) => void; pane: PaneId;
    onpane: (p: PaneId) => void; onsurface?: (s: Surface) => void; open: (t: Target) => void;
  } = $props();

  /** The tray shows either the flyout (left click) or the context menu (right click). */
  let tray = $state<'flyout' | 'menu' | null>('flyout');
  let toastDismissed = $state(false);
  const toast = $derived(status.health === 'attention' && !toastDismissed);

  function fromTray(t: Target) { tray = null; open(t); }
</script>

{#if surface === 'menubar'}
  <WinDesktop
    {status}
    open={tray === 'flyout'}
    ontray={() => (tray = tray === 'flyout' ? null : 'flyout')}
    onmenu={() => (tray = tray === 'menu' ? null : 'menu')}
  >
    {#snippet popover()}
      <div class="fly-head">
        <Logo size={18} /><strong>Glaze</strong>
        <span class="sp"></span>
        <button aria-label="Settings" title="Settings" onclick={() => fromTray('general')}><Icon name="settings" size={16} /></button>
        <button aria-label="More" title="More" onclick={() => (tray = 'menu')}><Icon name="more" size={16} /></button>
      </div>
      <StatusMenu onopen={fromTray} />
    {/snippet}
    {#snippet overlay()}
      {#if tray === 'menu'}
        <button class="scrim" aria-label="Close menu" onclick={() => (tray = null)}></button>
        <div class="ctx"><Menu actions={glanceActions('windows')} onopen={fromTray} /></div>
      {/if}
      {#if toast}
        <WinToast {status} shifted={tray === 'flyout'} onopen={() => { toastDismissed = true; open('overview'); }} ondismiss={() => (toastDismissed = true)} />
      {/if}
    {/snippet}
  </WinDesktop>
{:else if surface === 'setup'}
  <WinDesktop {status} open={false} ontray={() => onsurface?.('menubar')}>
    <WinSetup {open} />
  </WinDesktop>
{:else}
  <WinDesktop {status} open={false} ontray={() => onsurface?.('menubar')}>
    <WinWindow {surface} {page} {onpage} {pane} {onpane} {onsurface} {open} />
  </WinDesktop>
{/if}

<style>
  .fly-head { display: flex; align-items: center; gap: 8px; padding: 10px 10px 0 16px; }
  .fly-head strong { font-weight: 600; }
  .sp { flex: 1; }
  .fly-head button { display: grid; place-items: center; width: 32px; height: 32px; border: 0; border-radius: 4px; background: none; color: var(--text-2); cursor: default; }
  .fly-head button:hover { background: var(--bg-hover); color: var(--text); }
  .scrim { position: absolute; inset: 0 0 48px; border: 0; background: none; z-index: 4; cursor: default; }
  .ctx { position: absolute; right: 12px; bottom: 60px; z-index: 5; }
</style>
