<script lang="ts" module>
  import type { Platform } from '../model/types';
  /** `setup` (the setup window) is its own surface on macOS and Windows, and `restore` on macOS only; Linux opens setup as a dialog over Settings. */
  export type Surface = 'menubar' | 'setup' | 'settings' | 'restore' | 'menu';

  /** Natural pixel size of each mock, before the gallery scales it to fit. */
  export const mockSize = (p: Platform) => (p === 'ios' ? { w: 417, h: 876 } : { w: 1180, h: 760 });

  export const surfaceLabel: Record<Platform, Record<Surface, string>> = {
    macos: { menubar: 'Menu bar extra', setup: 'Setup window', settings: 'Settings window', restore: 'Restore Files window', menu: '' },
    windows: { menubar: 'Tray flyout', setup: 'Setup window', settings: 'Settings window', restore: 'Restore', menu: 'Tray context menu' },
    linux: { menubar: 'Top bar indicator', setup: 'Setup', settings: 'Preferences window', restore: 'Restore', menu: '' },
    ios: { menubar: 'Home screen widget', setup: 'Sign-in', settings: 'Companion app', restore: 'Restore', menu: '' },
  };

  /** The surfaces each platform has a mock for. */
  export const surfacesOf = (p: Platform): Surface[] =>
    p === 'macos' ? ['menubar', 'setup', 'settings', 'restore'] : p === 'windows' ? ['menubar', 'menu', 'setup', 'settings'] : ['menubar', 'settings'];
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
  import { restore } from '../model/restore.svelte';
  import type { PaneId } from '../screens/settings/panes';
  import StatusMenu from '../screens/StatusMenu.svelte';
  import IosApp from '../screens/ios/IosApp.svelte';
  import IosWidgetHome from '../screens/ios/IosWidgetHome.svelte';
  import Phone from '../shells/ios/Phone.svelte';
  import MacDesktop from '../shells/macos/MacDesktop.svelte';
  import MacSettings from '../screens/settings/MacSettings.svelte';
  import SetupSheet from '../screens/SetupSheet.svelte';
  import WinSetup from '../screens/WinSetup.svelte';
  import MacRestoreWindow from '../shells/macos/MacRestoreWindow.svelte';
  import RestoreBrowser from '../screens/RestoreBrowser.svelte';
  import WinDesktop from '../shells/windows/WinDesktop.svelte';
  import DesktopSettings from '../screens/settings/DesktopSettings.svelte';
  import WinContextMenu from '../screens/WinContextMenu.svelte';
  import GnomeDesktop from '../shells/linux/GnomeDesktop.svelte';

  let { platform, surface, dark = false, pane, onpane, onsurface }: {
    platform: Platform; surface: Surface; dark?: boolean; pane: PaneId;
    onpane: (p: PaneId) => void; onsurface?: (s: Surface) => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  providePlatform(platform);

  let trayOpen = $state(true);
  /** Windows: the tray icon's right-click menu. The flyout (left click) and the menu close each other. */
  let ctxOpen = $state(false);
  const s = $derived(status(platform));
  const desktops = { macos: MacDesktop, windows: WinDesktop, linux: GnomeDesktop };
  const Desktop = $derived(platform === 'ios' ? null : desktops[platform]);

  function openBackups(name?: string) {
    if (name) backupsView.selected = name;
    open('backups');
  }

  /** Where Windows' setup window returns to when it closes: the surface that opened it. */
  let setupFrom: Surface = 'menubar';

  /** macOS and Windows open setup in a window of its own; Linux opens it as a dialog over Settings. */
  function showSheet() {
    if (platform === 'macos') { onsurface?.('setup'); return; }
    if (platform === 'windows') { if (surface !== 'setup') setupFrom = surface === 'settings' ? 'settings' : 'menubar'; onsurface?.('setup'); return; }
    setup.sheetOn = platform;
    onpane('backups');
    onsurface?.('settings');
  }

  function closeSheet() {
    setup.sheetOn = null;
    if (surface === 'setup') onsurface?.(platform === 'windows' ? setupFrom : 'menubar');
  }

  function addBackup(copyFrom?: string) {
    if (store.report.backups.some((b) => b.registered)) setup.startAdd(copyFrom);
    else setup.openFor(null);
    showSheet();
  }

  function open(p: string) {
    onpane(p as PaneId);
    onsurface?.('settings');
  }

  /** “Restore Files…”: macOS opens its restore window at the top of the backup; the others have no browser yet. */
  function openRestore() {
    restore.borrowed = null;
    if (platform === 'macos') onsurface?.('restore');
    else store.restoreFile();
  }

  /** “Set Up Glaze…” and the other setup tasks. */
  function openSetup(mode: Purpose | null = null) {
    setup.openFor(mode);
    showSheet();
  }
</script>

<div class="p-root p-{platform} mock" class:dark>
  {#if platform === 'ios'}
    <Phone light={surface === 'menubar'}>
      {#if surface === 'menubar'}<IosWidgetHome onopen={() => onsurface?.('settings')} />{:else}<IosApp />{/if}
    </Phone>
  {:else if Desktop}
    {#if platform === 'windows' && (surface === 'menubar' || surface === 'menu')}
      <WinDesktop status={s} open={surface === 'menubar' && trayOpen} menuOpen={surface === 'menu' || ctxOpen}
        ontray={() => { ctxOpen = false; if (surface === 'menu') onsurface?.('menubar'); else trayOpen = !trayOpen; }}
        onmenu={() => { trayOpen = false; if (surface === 'menu') onsurface?.('menubar'); else ctxOpen = !ctxOpen; }}>
        {#snippet popover()}<StatusMenu onsetup={(m) => openSetup(m ?? null)} onrestore={openRestore} onbackups={openBackups} onadd={() => addBackup()} onupdates={() => open('updates')} onlicense={() => open('license')} />{/snippet}
        {#snippet menu()}<WinContextMenu onsetup={(m) => openSetup(m ?? null)} onrestore={openRestore} onsettings={() => { ctxOpen = false; openBackups(); }} />{/snippet}
      </WinDesktop>
    {:else if surface === 'menubar'}
      <Desktop status={s} open={trayOpen} ontray={() => (trayOpen = !trayOpen)}>
        {#snippet popover()}<StatusMenu onsetup={(m) => openSetup(m ?? null)} onrestore={openRestore} onbackups={openBackups} onadd={() => addBackup()} onupdates={() => open('updates')} onlicense={() => open('license')} />{/snippet}
      </Desktop>
    {:else if surface === 'restore'}
      <Desktop status={s} open={false} ontray={() => onsurface?.('menubar')}>
        <MacRestoreWindow onclose={() => onsurface?.('menubar')}>{#snippet children({ sidebar })}<RestoreBrowser {sidebar} />{/snippet}</MacRestoreWindow>
      </Desktop>
    {:else if surface === 'setup'}
      <Desktop status={s} open={false} ontray={() => onsurface?.('menubar')}>
        {#if platform === 'windows'}
          <div class="alone win"><WinSetup onclose={closeSheet} /></div>
        {:else}
          <div class="alone"><SetupSheet onclose={closeSheet} onrestore={() => onsurface?.('restore')} /></div>
        {/if}
      </Desktop>
    {:else}
      <Desktop status={s} open={false} ontray={() => onsurface?.('menubar')}>
        {#if platform !== 'macos'}
          <DesktopSettings {pane} {onpane} sheet={setup.sheetOn === platform} onsheet={() => (platform === 'windows' ? showSheet() : (setup.sheetOn = platform))} onsheetclose={closeSheet} />
        {:else}
          <MacSettings {pane} {onpane} onclose={() => onsurface?.('menubar')} onadd={addBackup} onsetup={openSetup}
            sheet={setup.sheetOn === platform} onsheetclose={closeSheet} onrestore={() => onsurface?.('restore')} />
        {/if}
      </Desktop>
    {/if}
  {/if}
</div>

<style>
  .mock { width: 100%; height: 100%; }
  .alone { position: relative; width: 720px; height: 660px; }
  .alone.win { width: 640px; height: 650px; }
</style>
