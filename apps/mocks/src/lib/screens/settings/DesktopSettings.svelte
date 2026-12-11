<script lang="ts">
  /** The Windows and Linux settings windows: the same split as macOS, app-wide pages and one page per backup. */
  import WinSettingsWindow from '../../shells/windows/WinSettingsWindow.svelte';
  import AdwSettingsWindow from '../../shells/linux/AdwSettingsWindow.svelte';
  import { usePlatform } from '../../model/platform';
  import { store } from '../../model/store.svelte';
  import { backupsView } from '../../model/backups.svelte';
  import { setup, type Purpose } from '../../model/setup.svelte';
  import SetupSheet from '../SetupSheet.svelte';
  import BackupsTab from './BackupsTab.svelte';
  import SettingsContent from './SettingsContent.svelte';
  import type { PaneId } from './panes';

  let { pane, onpane, sheet = false, onsheet, onsheetclose }: {
    pane: PaneId; onpane: (p: PaneId) => void;
    /** Setup is up over the window. */
    sheet?: boolean; onsheet: () => void; onsheetclose: () => void;
  } = $props();

  const Window = usePlatform() === 'linux' ? AdwSettingsWindow : WinSettingsWindow;

  const backups = $derived(store.report.backups.filter((b) => b.registered));
  const selected = $derived(backups.find((x) => x.name === backupsView.selected) ?? backups[0]);
  const current = $derived<PaneId>(pane === 'account' || pane === 'folders' || pane === 'exclusions' ? 'backups' : pane);

  const go = (p: PaneId) => { backupsView.removing = false; onpane(p); };
  const openBackup = (name: string) => { backupsView.selected = name; go('backups'); };
  const add = (copyFrom?: string) => {
    if (backups.length) setup.startAdd(copyFrom);
    else setup.openFor(null);
    onsheet();
  };
  const change = (mode: Purpose | null) => { setup.openFor(mode); onsheet(); };
  const onBackup = $derived(current === 'backups');
</script>

<div class="host">
  <Window {current} title={onBackup ? selected?.name : undefined}
    flush={onBackup} onpane={go} onbackup={openBackup} onadd={() => add()}>
    {#if onBackup}
      <BackupsTab onadd={add} onsetup={change} />
    {:else}
      <SettingsContent pane={current} onopen={(p) => go(p as PaneId)} />
    {/if}
  </Window>
  {#if sheet}<div class="over"><SetupSheet onclose={onsheetclose} onrestore={() => go('restore')} /></div>{/if}
</div>

<style>
  .host { position: relative; width: fit-content; }
  .over { position: absolute; inset: 0; border-radius: var(--r-lg); overflow: hidden; }
</style>
