<script lang="ts">
  /**
   * Every windows surface of the app. Mock.svelte hands over the surface and the
   * page/pane state; this file decides which native shell shows it.
   */
  import type { Surface } from '../../platforms/Mock.svelte';
  import type { Status } from '../../model/status';
  import type { PageId, PaneId, Target } from '../../screens/settings/panes';
  import StatusMenu from '../../screens/StatusMenu.svelte';
  import SettingsContent from '../../screens/settings/SettingsContent.svelte';
  import AppWindowPlaceholder from '../AppWindowPlaceholder.svelte';
  import WinDesktop from './WinDesktop.svelte';
  import WinSettingsWindow from './WinSettingsWindow.svelte';

  let { surface, status, page, onpage, pane, onpane, onsurface, open }: {
    surface: Surface; status: Status; page: PageId; onpage: (p: PageId) => void; pane: PaneId;
    onpane: (p: PaneId) => void; onsurface?: (s: Surface) => void; open: (t: Target) => void;
  } = $props();

  let trayOpen = $state(true);
</script>

{#if surface === 'menubar'}
  <WinDesktop {status} open={trayOpen} ontray={() => (trayOpen = !trayOpen)}>
    {#snippet popover()}<StatusMenu onopen={open} />{/snippet}
  </WinDesktop>
{:else if surface === 'app'}
  <WinDesktop {status} open={false} ontray={() => onsurface?.('menubar')}>
    <AppWindowPlaceholder {page} {onpage} onopen={open} />
  </WinDesktop>
{:else if surface === 'setup'}
  <WinDesktop {status} open={false} ontray={() => onsurface?.('menubar')}>
    <div class="setup">Setup flow</div>
  </WinDesktop>
{:else}
  <WinDesktop {status} open={false} ontray={() => onsurface?.('menubar')}>
    <WinSettingsWindow {pane} {onpane}><SettingsContent {pane} onopen={open} /></WinSettingsWindow>
  </WinDesktop>
{/if}

<style>
  .setup { padding: 40px 60px; border-radius: 12px; background: var(--bg-window); color: var(--text); box-shadow: var(--shadow-pop); }
</style>
