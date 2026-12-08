<script lang="ts" module>
  import type { Platform } from '../model/types';
  export type Surface = 'menubar' | 'app' | 'settings' | 'setup';

  /** Surfaces shown per platform, in gallery order. */
  export const surfacesOf = (p: Platform): Surface[] => (p === 'ios' ? ['menubar', 'settings'] : ['menubar', 'app', 'settings']);

  /** Natural pixel size of each mock, before the gallery scales it to fit. */
  export const mockSize = (p: Platform) => (p === 'ios' ? { w: 417, h: 876 } : { w: 1180, h: 760 });

  export const surfaceLabel: Record<Platform, Record<Surface, string>> = {
    macos: { menubar: 'Menu bar extra', app: 'App window', settings: 'Settings window', setup: 'Setup flow' },
    windows: { menubar: 'Tray flyout', app: 'App window', settings: 'Settings window', setup: 'Setup flow' },
    linux: { menubar: 'Top bar indicator', app: 'App window', settings: 'Preferences window', setup: 'Setup flow' },
    ios: { menubar: 'Home screen widget', app: 'Companion app', settings: 'Companion app', setup: 'Setup flow' },
  };
</script>

<script lang="ts">
  /**
   * One app, one platform, one surface. Composes a platform shell around the
   * shared screens; the screens never know which shell they are in.
   */
  import { providePlatform } from '../model/platform';
  import { status } from '../model/status';
  import { isPage, type PageId, type PaneId, type Target } from '../screens/settings/panes';
  import StatusMenu from '../screens/StatusMenu.svelte';
  import AppContent from '../screens/app/AppContent.svelte';
  import AppWindowPlaceholder from '../shells/AppWindowPlaceholder.svelte';
  import SettingsContent from '../screens/settings/SettingsContent.svelte';
  import IosApp from '../screens/ios/IosApp.svelte';
  import IosWidgetHome from '../screens/ios/IosWidgetHome.svelte';
  import Phone from '../shells/ios/Phone.svelte';
  import MacDesktop from '../shells/macos/MacDesktop.svelte';
  import MacSettingsWindow from '../shells/macos/MacSettingsWindow.svelte';
  import WinDesktop from '../shells/windows/WinDesktop.svelte';
  import WinSettingsWindow from '../shells/windows/WinSettingsWindow.svelte';
  import GnomeDesktop from '../shells/linux/GnomeDesktop.svelte';
  import AdwSettingsWindow from '../shells/linux/AdwSettingsWindow.svelte';

  let { platform, surface, dark = false, page, onpage, pane, onpane, onsurface }: {
    platform: Platform; surface: Surface; dark?: boolean; page: PageId; onpage: (p: PageId) => void; pane: PaneId;
    onpane: (p: PaneId) => void; onsurface?: (s: Surface) => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  providePlatform(platform);

  let trayOpen = $state(true);
  const s = $derived(status(platform));
  const desktops = { macos: MacDesktop, windows: WinDesktop, linux: GnomeDesktop };
  const windows = { macos: MacSettingsWindow, windows: WinSettingsWindow, linux: AdwSettingsWindow };
  const Desktop = $derived(platform === 'ios' ? null : desktops[platform]);
  const Win = $derived(platform === 'ios' ? null : windows[platform]);

  /** Pages open the app window, panes open Settings. */
  function open(t: Target) {
    if (isPage(t)) { onpage(t); onsurface?.('app'); }
    else { onpane(t); onsurface?.('settings'); }
  }
</script>

<div class="p-root p-{platform} mock" class:dark>
  {#if platform === 'ios'}
    <Phone light={surface === 'menubar'}>
      {#if surface === 'menubar'}<IosWidgetHome onopen={() => onsurface?.('settings')} />{:else}<IosApp />{/if}
    </Phone>
  {:else if Desktop && Win}
    {#if surface === 'menubar'}
      <Desktop status={s} open={trayOpen} ontray={() => (trayOpen = !trayOpen)}>
        {#snippet popover()}<StatusMenu onopen={open} />{/snippet}
      </Desktop>
    {:else if surface === 'app'}
      <!-- Platform agents: replace AppWindowPlaceholder per platform here. -->
      <Desktop status={s} open={false} ontray={() => onsurface?.('menubar')}>
        <AppWindowPlaceholder {page} {onpage} onopen={open} />
      </Desktop>
    {:else if surface === 'setup'}
      <Desktop status={s} open={false} ontray={() => onsurface?.('menubar')}>
        <div class="setup">Setup flow</div>
      </Desktop>
    {:else}
      <Desktop status={s} open={false} ontray={() => onsurface?.('menubar')}>
        <Win {pane} {onpane}><SettingsContent {pane} onopen={open} /></Win>
      </Desktop>
    {/if}
  {/if}
</div>

<style>
  .mock { width: 100%; height: 100%; }
  .setup { padding: 40px 60px; border-radius: 12px; background: var(--bg-window); color: var(--text); box-shadow: var(--shadow-pop); }
</style>
