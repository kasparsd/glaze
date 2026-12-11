<script lang="ts" module>
  import type { Platform } from '../model/types';
  /** `setup` and `restore` exist on macOS only (the implemented setup window); the others embed the flow in Settings › Account. */
  export type Surface = 'menubar' | 'setup' | 'settings' | 'restore';

  /** Natural pixel size of each mock, before the gallery scales it to fit. */
  export const mockSize = (p: Platform) => (p === 'ios' ? { w: 417, h: 876 } : { w: 1180, h: 760 });

  export const surfaceLabel: Record<Platform, Record<Surface, string>> = {
    macos: { menubar: 'Menu bar extra', setup: 'Setup window', settings: 'Settings window', restore: 'Restore Files window' },
    windows: { menubar: 'Tray flyout', setup: 'Setup', settings: 'Settings window', restore: 'Restore' },
    linux: { menubar: 'Top bar indicator', setup: 'Setup', settings: 'Preferences window', restore: 'Restore' },
    ios: { menubar: 'Home screen widget', setup: 'Sign-in', settings: 'Companion app', restore: 'Restore' },
  };

  /** The surfaces each platform has a mock for. */
  export const surfacesOf = (p: Platform): Surface[] => (p === 'macos' ? ['menubar', 'setup', 'settings', 'restore'] : ['menubar', 'settings']);
</script>

<script lang="ts">
  /**
   * One app, one platform, one surface. Composes a platform shell around the
   * shared screens; the screens never know which shell they are in.
   */
  import { providePlatform } from '../model/platform';
  import { status } from '../model/status';
  import { store } from '../model/store.svelte';
  import { setup, type Purpose } from '../model/setup.svelte';
  import { backupsView } from '../model/backups.svelte';
  import type { PaneId } from '../screens/settings/panes';
  import StatusMenu from '../screens/StatusMenu.svelte';
  import SettingsContent from '../screens/settings/SettingsContent.svelte';
  import IosApp from '../screens/ios/IosApp.svelte';
  import IosWidgetHome from '../screens/ios/IosWidgetHome.svelte';
  import Phone from '../shells/ios/Phone.svelte';
  import MacDesktop from '../shells/macos/MacDesktop.svelte';
  import MacSettings from '../screens/settings/MacSettings.svelte';
  import MacSetupWindow from '../shells/macos/MacSetupWindow.svelte';
  import MacRestoreWindow from '../shells/macos/MacRestoreWindow.svelte';
  import RestoreBrowser from '../screens/RestoreBrowser.svelte';
  import SetupFlow from '../screens/SetupFlow.svelte';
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
  const windows = { windows: WinSettingsWindow, linux: AdwSettingsWindow };
  const Desktop = $derived(platform === 'ios' ? null : desktops[platform]);
  const Win = $derived(platform === 'windows' || platform === 'linux' ? windows[platform] : null);

  function openBackups(name?: string) {
    if (name) { backupsView.selected = name; backupsView.tab = 'destination'; }
    open('backups');
  }

  function addBackup(copyFrom?: string) {
    setup.startAdd(copyFrom);
    onsurface?.('setup');
  }

  function open(p: string) {
    onpane(p as PaneId);
    onsurface?.('settings');
  }

  /** “Restore Files…”: macOS opens its restore window at the top of the backup; the others have no browser yet. */
  function openRestore() {
    if (platform === 'macos') onsurface?.('restore');
    else store.restoreFile();
  }

  /** “Set Up Glaze…”: macOS opens its setup window; the other mocks send you to Settings › Account. */
  function openSetup(mode: Purpose | null = null) {
    if (platform === 'macos') { setup.openFor(mode); onsurface?.('setup'); }
    else open('account');
  }
</script>

<div class="p-root p-{platform} mock" class:dark>
  {#if platform === 'ios'}
    <Phone light={surface === 'menubar'}>
      {#if surface === 'menubar'}<IosWidgetHome onopen={() => onsurface?.('settings')} />{:else}<IosApp />{/if}
    </Phone>
  {:else if Desktop}
    {#if surface === 'menubar'}
      <Desktop status={s} open={trayOpen} ontray={() => (trayOpen = !trayOpen)}>
        {#snippet popover()}<StatusMenu onsetup={(m) => openSetup(m ?? null)} onrestore={openRestore} onbackups={openBackups} onadd={() => addBackup()} />{/snippet}
      </Desktop>
    {:else if surface === 'setup'}
      <Desktop status={s} open={false} ontray={() => onsurface?.('menubar')}>
        <MacSetupWindow onclose={() => onsurface?.('menubar')}><SetupFlow onclose={() => onsurface?.('menubar')} /></MacSetupWindow>
      </Desktop>
    {:else if surface === 'restore'}
      <Desktop status={s} open={false} ontray={() => onsurface?.('menubar')}>
        <MacRestoreWindow onclose={() => onsurface?.('menubar')}>{#snippet children({ sidebar })}<RestoreBrowser {sidebar} />{/snippet}</MacRestoreWindow>
      </Desktop>
    {:else}
      <Desktop status={s} open={false} ontray={() => onsurface?.('menubar')}>
        {#if Win}
          <Win {pane} {onpane}><SettingsContent {pane} onopen={(p) => onpane(p as PaneId)} /></Win>
        {:else}
          <MacSettings {pane} {onpane} onclose={() => onsurface?.('menubar')} onadd={addBackup} onsetup={openSetup} />
        {/if}
      </Desktop>
    {/if}
  {/if}
</div>

<style>
  .mock { width: 100%; height: 100%; }
</style>
