<script lang="ts">
  import { usePlatform } from '../../model/platform';
  let { title, subtitle }: { title: string; subtitle?: string } = $props();
  /** The WinUI pages have a Title and no subtitle. */
  const win = usePlatform() === 'windows';
</script>

<header class="pane-header">
  <h2>{title}</h2>
  {#if subtitle && !win}<p>{subtitle}</p>{/if}
</header>

<style>
  .pane-header { display: flex; flex-direction: column; gap: 4px; }
  h2 { margin: 0; font-size: var(--fs-title); font-weight: 600; letter-spacing: -.01em; }
  p { margin: 0; color: var(--text-2); max-width: 60ch; }
  :global(.p-windows) h2 { letter-spacing: 0; line-height: 36px; }
  :global(.p-macos) .pane-header { display: none; }
  :global(.p-ios) .pane-header { display: none; }
  /* libadwaita already shows the pane title in the content headerbar. */
  :global(.p-linux) h2 { display: none; }
</style>
