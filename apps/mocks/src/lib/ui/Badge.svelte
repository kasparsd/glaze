<script lang="ts">
  import type { Snippet } from 'svelte';
  let { tone = 'muted', children }: { tone?: string; children: Snippet } = $props();
</script>

<span class="g-badge tone-{tone}">{@render children()}</span>

<style>
  .g-badge {
    display: inline-flex; align-items: center; padding: 1px 7px; border-radius: 99px; font-size: var(--fs-small);
    font-weight: 600; color: var(--tone); background: color-mix(in srgb, var(--tone) 14%, transparent); white-space: nowrap;
  }
</style>
