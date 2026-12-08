<script lang="ts">
  /**
   * Every macos surface of the app. Mock.svelte hands over the surface and the
   * page/pane state; this file decides which native shell shows it.
   */
  import type { Surface } from '../../platforms/Mock.svelte';
  import type { Status } from '../../model/status';
  import type { PageId, PaneId, Target } from '../../screens/settings/panes';
  import { Menu, ProgressBar, StatusMark } from '../../ui';
  import { glanceActions } from '../../model/actions';
  import { store } from '../../model/store.svelte';
  import SettingsContent from '../../screens/settings/SettingsContent.svelte';
  import MacDesktop from './MacDesktop.svelte';
  import MacAppWindow from './MacAppWindow.svelte';
  import MacSettingsWindow from './MacSettingsWindow.svelte';
  import MacSetup from './MacSetup.svelte';

  let { surface, status, page, onpage, pane, onpane, onsurface, open }: {
    surface: Surface; status: Status; page: PageId; onpage: (p: PageId) => void; pane: PaneId;
    onpane: (p: PaneId) => void; onsurface?: (s: Surface) => void; open: (t: Target) => void;
  } = $props();

  let trayOpen = $state(true);
  const actions = $derived(glanceActions('macos'));
</script>

{#if surface === 'menubar'}
  <MacDesktop {status} open={trayOpen} ontray={() => (trayOpen = !trayOpen)}>
    {#snippet popover()}
      <Menu {actions} onopen={(t) => { trayOpen = false; open(t); }}>
        {#snippet header()}
          <div class="status tone-{status.tone}">
            <StatusMark {status} size={32} />
            <div class="txt"><strong>{status.headline}</strong><span>{status.detail}</span></div>
          </div>
          {#if status.progress !== null && store.engine.phase === 'uploading'}
            <div class="bar"><ProgressBar value={status.progress} /></div>
          {/if}
        {/snippet}
      </Menu>
    {/snippet}
  </MacDesktop>
{:else if surface === 'app'}
  <MacDesktop {status} open={false} ontray={() => onsurface?.('menubar')}>
    <MacAppWindow {page} {onpage} onopen={open} />
  </MacDesktop>
{:else if surface === 'setup'}
  <MacDesktop {status} open={false} ontray={() => onsurface?.('menubar')}>
    <MacSetup {open} />
  </MacDesktop>
{:else}
  <MacDesktop {status} open={false} ontray={() => onsurface?.('menubar')}>
    <MacSettingsWindow {pane} {onpane}><SettingsContent {pane} onopen={open} /></MacSettingsWindow>
  </MacDesktop>
{/if}

<style>
  .status { display: flex; align-items: center; gap: 10px; padding: 2px 4px; }
  .txt { display: flex; flex-direction: column; min-width: 0; gap: 1px; }
  .txt strong { font-weight: 600; }
  .txt span { font-size: var(--fs-small); color: var(--text-2); }
  .bar { padding: 6px 4px 2px; }
</style>
