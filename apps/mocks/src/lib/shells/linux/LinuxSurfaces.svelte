<script lang="ts">
  /**
   * Every linux surface of the app. Stock GNOME has no tray, so the glance
   * surface is Quick Settings (Background Apps) plus notification banners.
   */
  import type { Surface } from '../../platforms/Mock.svelte';
  import type { Status } from '../../model/status';
  import type { PageId, PaneId, Target } from '../../screens/settings/panes';
  import SettingsContent from '../../screens/settings/SettingsContent.svelte';
  import GnomeDesktop from './GnomeDesktop.svelte';
  import QuickSettings from './QuickSettings.svelte';
  import Notification from './Notification.svelte';
  import AdwAppWindow from './AdwAppWindow.svelte';
  import AdwPreferencesDialog from './AdwPreferencesDialog.svelte';
  import AdwSetup from './AdwSetup.svelte';

  let { surface, status, page, onpage, pane, onpane, onsurface, open }: {
    surface: Surface; status: Status; page: PageId; onpage: (p: PageId) => void; pane: PaneId;
    onpane: (p: PaneId) => void; onsurface?: (s: Surface) => void; open: (t: Target) => void;
  } = $props();

  let quickOpen = $state(true);
  let dismissed = $state(false);
  const needsAttention = $derived(status.health === 'attention' && !dismissed);
</script>

{#if surface === 'menubar'}
  <GnomeDesktop {status} open={quickOpen} onsystem={() => (quickOpen = !quickOpen)}>
    {#snippet quick()}<QuickSettings {status} onopen={() => open('overview')} />{/snippet}
    {#snippet banner()}
      {#if needsAttention}<Notification {status} onopen={() => open('overview')} ondismiss={() => (dismissed = true)} />{/if}
    {/snippet}
    <span class="chip">On KDE and Ubuntu, Glaze also shows a status icon</span>
  </GnomeDesktop>
{:else if surface === 'app'}
  <GnomeDesktop {status} onsystem={() => onsurface?.('menubar')}>
    <AdwAppWindow {page} {onpage} onopen={open} />
  </GnomeDesktop>
{:else if surface === 'setup'}
  <GnomeDesktop {status} onsystem={() => onsurface?.('menubar')}>
    <AdwSetup {open} />
  </GnomeDesktop>
{:else}
  <GnomeDesktop {status} onsystem={() => onsurface?.('menubar')}>
    <AdwAppWindow {page} {onpage} dim />
    <div class="over">
      <AdwPreferencesDialog {pane} {onpane} onclose={() => onsurface?.('app')}>
        <SettingsContent {pane} onopen={open} />
      </AdwPreferencesDialog>
    </div>
  </GnomeDesktop>
{/if}

<style>
  .chip { position: absolute; left: 14px; bottom: 14px; padding: 4px 10px; border-radius: 99px; background: rgba(0,0,0,.35); color: rgba(255,255,255,.8); font-size: 12px; }
  .over { position: absolute; inset: 0; display: grid; place-items: center; }
</style>
