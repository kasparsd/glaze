<script lang="ts">
  let { title, subtitle }: { title: string; subtitle?: string } = $props();
</script>

<header class="pane-header">
  <h2>{title}</h2>
  {#if subtitle}<p>{subtitle}</p>{/if}
</header>

<style>
  .pane-header { display: flex; flex-direction: column; gap: 4px; }
  h2 { margin: 0; font-size: var(--fs-title); font-weight: 600; letter-spacing: -.01em; }
  p { margin: 0; color: var(--text-2); max-width: 60ch; }
  :global(.p-macos) .pane-header { display: none; }
  :global(.p-ios) .pane-header { display: none; }
  /* libadwaita already shows the pane title in the content headerbar. */
  :global(.p-linux) h2 { display: none; }
</style>
