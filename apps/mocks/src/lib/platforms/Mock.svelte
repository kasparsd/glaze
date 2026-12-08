<script lang="ts" module>
  import type { Platform } from '../model/types';
  export type Surface = 'menubar' | 'settings';

  /** Natural pixel size of each mock, before the gallery scales it to fit. */
  export const mockSize = (p: Platform) => (p === 'ios' ? { w: 417, h: 876 } : { w: 1180, h: 760 });

  export const surfaceLabel: Record<Platform, Record<Surface, string>> = {
    macos: { menubar: 'Menu bar extra', settings: 'Settings window' },
    windows: { menubar: 'Tray flyout', settings: 'Settings window' },
    linux: { menubar: 'Top bar indicator', settings: 'Preferences window' },
    ios: { menubar: 'Home screen widget', settings: 'Companion app' },
  };
</script>

<script lang="ts">
  /**
   * One app, one platform, one surface. Composes a platform shell around the
   * shared screens; the screens never know which shell they are in.
   */
  import { providePlatform } from '../model/platform';
  import { status } from '../model/status';
  import type { PaneId } from '../screens/settings/panes';
  import StatusMenu from '../screens/StatusMenu.svelte';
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

  let { platform, surface, dark = false, pane, onpane, onsurface }: {
    platform: Platform; surface: Surface; dark?: boolean; pane: PaneId;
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

  function open(p: string) {
    onpane(p as PaneId);
    onsurface?.('settings');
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
    {:else}
      <Desktop status={s} open={false} ontray={() => onsurface?.('menubar')}>
        <Win {pane} {onpane}><SettingsContent {pane} onopen={(p) => onpane(p as PaneId)} /></Win>
      </Desktop>
    {/if}
  {/if}
</div>

<style>
  .mock { width: 100%; height: 100%; }
</style>
