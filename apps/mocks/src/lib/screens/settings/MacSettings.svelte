<script lang="ts">
  /** The macOS Settings window: the app-wide panes, and one per backup, picked in the sidebar. */
  import MacSettingsWindow from '../../shells/macos/MacSettingsWindow.svelte';
  import type { Purpose } from '../../model/setup.svelte';
  import { macPane, type PaneId } from './panes';
  import BackupsTab from './BackupsTab.svelte';
  import SetupSheet from '../SetupSheet.svelte';
  import SettingsContent from './SettingsContent.svelte';

  let { pane, onpane, onclose, onadd, onsetup, sheet = false, onsheetclose, onrestore }: {
    pane: PaneId; onpane: (p: PaneId) => void; onclose?: () => void;
    /** Setup is up over the window. */
    sheet?: boolean; onsheetclose?: () => void; onrestore?: () => void;
    onadd?: (copyFrom?: string) => void; onsetup?: (mode: Purpose | null) => void;
  } = $props();
  const current = $derived(macPane(pane));
</script>

<div class="host">
<MacSettingsWindow {pane} {onpane} {onclose} {onadd} {onsetup}>
  {#if current === 'backups'}
    <BackupsTab {onadd} {onsetup} />
  {:else}
    <div class="scroll"><SettingsContent pane={current} /></div>
  {/if}
</MacSettingsWindow>
{#if sheet}<div class="over"><SetupSheet onclose={() => onsheetclose?.()} {onrestore} /></div>{/if}
</div>

<style>
  .host { position: relative; width: fit-content; }
  .over { position: absolute; inset: 0; border-radius: var(--r-lg); overflow: hidden; }
  .scroll { height: 100%; overflow: auto; padding: 4px 24px 24px; box-sizing: border-box; }
</style>
