<script lang="ts" module>
  /** Natural pixel size of a showcase desktop: room for the menu and two windows side by side. */
  export const showcaseSize = { w: 1600, h: 1000 };
</script>

<script lang="ts">
  /**
   * The most important surfaces of one desktop platform on a single desktop: the menu bar
   * (or tray) menu open, the app window and the Settings window. Built from the same shells
   * and screens as Mock.svelte, only arranged together. macOS shows its Restore Files window
   * as the app window; Windows and Linux have only the Settings window.
   */
  import { providePlatform } from '../model/platform';
  import { status } from '../model/status';
  import type { PaneId } from '../screens/settings/panes';
  import type { Platform } from '../model/types';
  import StatusMenu from '../screens/StatusMenu.svelte';
  import RestoreBrowser from '../screens/RestoreBrowser.svelte';
  import MacDesktop from '../shells/macos/MacDesktop.svelte';
  import MacSettings from '../screens/settings/MacSettings.svelte';
  import { backupsView } from '../model/backups.svelte';
  import { store } from '../model/store.svelte';
  import { isLicenseScenario } from '../model/license.svelte';
  import { setup, type Purpose } from '../model/setup.svelte';
  import MacRestoreWindow from '../shells/macos/MacRestoreWindow.svelte';
  import WinDesktop from '../shells/windows/WinDesktop.svelte';
  import DesktopSettings from '../screens/settings/DesktopSettings.svelte';
  import GnomeDesktop from '../shells/linux/GnomeDesktop.svelte';

  let { platform, dark = false }: { platform: Exclude<Platform, 'ios'>; dark?: boolean } = $props();

  // svelte-ignore state_referenced_locally
  providePlatform(platform);

  // svelte-ignore state_referenced_locally
  let pane = $state<PaneId>(store.scenario === 'multiple' ? 'backups' : platform === 'macos' && isLicenseScenario(store.scenario) ? 'license' : 'general');
  let trayOpen = $state(true);
  const s = $derived(status(platform));
  const desktops = { macos: MacDesktop, windows: WinDesktop, linux: GnomeDesktop };
  const Desktop = $derived(desktops[platform]);
  const onpane = (p: PaneId) => (pane = p);

  const showSheet = () => { setup.sheetOn = platform; onpane('backups'); };
  const closeSheet = () => (setup.sheetOn = null);
  const openSetup = (mode: Purpose | null = null) => { setup.openFor(mode); showSheet(); };
  const addBackup = (copyFrom?: string) => {
    if (store.report.backups.some((b) => b.registered)) setup.startAdd(copyFrom);
    else setup.openFor(null);
    showSheet();
  };
</script>

<div class="p-root p-{platform} mock" class:dark>
  <Desktop status={s} open={trayOpen} ontray={() => (trayOpen = !trayOpen)}>
    {#snippet popover()}<StatusMenu onsetup={(m) => openSetup(m ?? null)} onrestore={() => {}} onadd={() => addBackup()}
      onbackups={(name) => { if (name) backupsView.selected = name; onpane('backups'); }} onupdates={() => onpane('updates')} onlicense={() => onpane('license')} />{/snippet}
    <div class="layout {platform}">
      <div class="settings">
        {#if platform !== 'macos'}
          <DesktopSettings {pane} {onpane} sheet={setup.sheetOn === platform} onsheet={() => (setup.sheetOn = platform)} onsheetclose={closeSheet} />
        {:else}
          <MacSettings {pane} {onpane} onadd={addBackup} onsetup={openSetup} sheet={setup.sheetOn === platform} onsheetclose={closeSheet} />
        {/if}
      </div>
      {#if platform === 'macos'}
        <div class="app">
          <MacRestoreWindow onclose={() => {}}>{#snippet children({ sidebar })}<RestoreBrowser {sidebar} />{/snippet}</MacRestoreWindow>
        </div>
      {/if}
    </div>
  </Desktop>
</div>

<style>
  .mock { width: 100%; height: 100%; }
  .layout { position: relative; width: 100%; height: 100%; }
  .layout > div { position: absolute; }
  /* macOS: Settings behind on the left, Restore Files in front on the right, menu open top right. */
  .macos .settings { left: 60px; top: 40px; }
  .macos .app { left: 500px; top: 400px; }
  /* Windows: flyout bottom right above the tray; Linux: popover top right under the indicator. */
  .windows .settings { left: 110px; top: 110px; }
  .linux .settings { left: 110px; top: 150px; }
</style>
