<script lang="ts">
  /**
   * Every macos surface of the app. Mock.svelte hands over the surface and the
   * page/pane state; this file decides which native shell shows it.
   */
  import type { Surface } from '../../platforms/Mock.svelte';
  import type { Status } from '../../model/status';
  import type { PageId, PaneId, Target } from '../../screens/settings/panes';
  import StatusMenu from '../../screens/StatusMenu.svelte';
  import SettingsContent from '../../screens/settings/SettingsContent.svelte';
  import AppWindowPlaceholder from '../AppWindowPlaceholder.svelte';
  import MacDesktop from './MacDesktop.svelte';
  import MacSettingsWindow from './MacSettingsWindow.svelte';

  let { surface, status, page, onpage, pane, onpane, onsurface, open }: {
    surface: Surface; status: Status; page: PageId; onpage: (p: PageId) => void; pane: PaneId;
    onpane: (p: PaneId) => void; onsurface?: (s: Surface) => void; open: (t: Target) => void;
  } = $props();

  let trayOpen = $state(true);
</script>

{#if surface === 'menubar'}
  <MacDesktop {status} open={trayOpen} ontray={() => (trayOpen = !trayOpen)}>
    {#snippet popover()}<StatusMenu onopen={open} />{/snippet}
  </MacDesktop>
{:else if surface === 'app'}
  <MacDesktop {status} open={false} ontray={() => onsurface?.('menubar')}>
    <AppWindowPlaceholder {page} {onpage} onopen={open} />
  </MacDesktop>
{:else if surface === 'setup'}
  <MacDesktop {status} open={false} ontray={() => onsurface?.('menubar')}>
    <div class="setup">Setup flow</div>
  </MacDesktop>
{:else}
  <MacDesktop {status} open={false} ontray={() => onsurface?.('menubar')}>
    <MacSettingsWindow {pane} {onpane}><SettingsContent {pane} onopen={open} /></MacSettingsWindow>
  </MacDesktop>
{/if}

<style>
  .setup { padding: 40px 60px; border-radius: 12px; background: var(--bg-window); color: var(--text); box-shadow: var(--shadow-pop); }
</style>
