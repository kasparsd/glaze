<script lang="ts">
  /** The macOS Settings window: General and Performance apply to the app, Backups to one backup at a time. */
  import MacSettingsWindow from '../../shells/macos/MacSettingsWindow.svelte';
  import type { Purpose } from '../../model/setup.svelte';
  import { macPane, type PaneId } from './panes';
  import BackupsTab from './BackupsTab.svelte';
  import SettingsContent from './SettingsContent.svelte';

  let { pane, onpane, onclose, onadd, onsetup }: {
    pane: PaneId; onpane: (p: PaneId) => void; onclose?: () => void;
    onadd?: (copyFrom?: string) => void; onsetup?: (mode: Purpose | null) => void;
  } = $props();
  const current = $derived(macPane(pane));
</script>

<MacSettingsWindow {pane} {onpane} {onclose}>
  {#if current === 'backups'}
    <BackupsTab {onadd} {onsetup} />
  {:else}
    <div class="scroll"><SettingsContent pane={current} /></div>
  {/if}
</MacSettingsWindow>

<style>
  .scroll { height: 100%; overflow: auto; padding: 0 24px 24px; box-sizing: border-box; }
</style>
