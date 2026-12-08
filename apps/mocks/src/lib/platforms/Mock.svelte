<script lang="ts" module>
  import type { Platform } from '../model/types';
  export type Surface = 'menubar' | 'app' | 'settings' | 'setup';

  /** Surfaces shown per platform, in gallery order. */
  export const surfacesOf = (p: Platform): Surface[] => (p === 'ios' ? ['menubar', 'settings'] : ['menubar', 'app', 'settings', 'setup']);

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
  import IosApp from '../screens/ios/IosApp.svelte';
  import IosWidgetHome from '../screens/ios/IosWidgetHome.svelte';
  import Phone from '../shells/ios/Phone.svelte';
  import MacSurfaces from '../shells/macos/MacSurfaces.svelte';
  import WinSurfaces from '../shells/windows/WinSurfaces.svelte';
  import LinuxSurfaces from '../shells/linux/LinuxSurfaces.svelte';

  let { platform, surface, dark = false, page, onpage, pane, onpane, onsurface }: {
    platform: Platform; surface: Surface; dark?: boolean; page: PageId; onpage: (p: PageId) => void; pane: PaneId;
    onpane: (p: PaneId) => void; onsurface?: (s: Surface) => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  providePlatform(platform);

  const s = $derived(status(platform));
  const surfaces = { macos: MacSurfaces, windows: WinSurfaces, linux: LinuxSurfaces };
  const Surfaces = $derived(platform === 'ios' ? null : surfaces[platform]);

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
  {:else if Surfaces}
    <Surfaces {surface} status={s} {page} {onpage} {pane} {onpane} {onsurface} {open} />
  {/if}
</div>

<style>
  .mock { width: 100%; height: 100%; }
</style>
