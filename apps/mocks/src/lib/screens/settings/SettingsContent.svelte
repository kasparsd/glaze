<script lang="ts">
  import type { PaneId } from './panes';
  import AccountPane from './AccountPane.svelte';
  import ActivityPane from './ActivityPane.svelte';
  import ExclusionsPane from './ExclusionsPane.svelte';
  import FoldersPane from './FoldersPane.svelte';
  import GeneralPane from './GeneralPane.svelte';
  import PerformancePane from './PerformancePane.svelte';
  import RestorePane from './RestorePane.svelte';
  import LicensePane from './LicensePane.svelte';
  import UpdatesPane from './UpdatesPane.svelte';

  let { pane, onopen }: { pane: PaneId; onopen?: (pane: string) => void } = $props();
</script>

<div class="settings-content">
  {#if pane === 'general'}<GeneralPane />
  {:else if pane === 'account'}<AccountPane />
  {:else if pane === 'folders'}<FoldersPane {onopen} />
  {:else if pane === 'exclusions'}<ExclusionsPane />
  {:else if pane === 'performance'}<PerformancePane />
  {:else if pane === 'activity'}<ActivityPane />
  {:else if pane === 'restore'}<RestorePane />
  {:else if pane === 'updates'}<UpdatesPane />
  {:else if pane === 'license'}<LicensePane />
  {/if}
</div>

<style>
  .settings-content { display: flex; flex-direction: column; gap: 22px; }
  :global(.p-windows) .settings-content { gap: 24px; }
  :global(.p-ios) .settings-content { gap: 28px; }
</style>
