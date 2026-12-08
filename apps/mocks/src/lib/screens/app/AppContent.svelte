<script lang="ts">
  import type { PageId, Target } from '../settings/panes';
  import ActivityPane from '../settings/ActivityPane.svelte';
  import RestorePane from '../settings/RestorePane.svelte';
  import OverviewPage from './OverviewPage.svelte';

  let { page, onopen }: { page: PageId; onopen?: (t: Target) => void } = $props();
</script>

<div class="app-content">
  {#if page === 'overview'}<OverviewPage {onopen} />
  {:else if page === 'restore'}<RestorePane {onopen} />
  {:else if page === 'activity'}<ActivityPane />
  {/if}
</div>

<style>
  .app-content { display: flex; flex-direction: column; gap: 22px; }
  :global(.p-windows) .app-content { gap: 24px; }
</style>
