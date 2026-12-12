<script lang="ts" generics="T extends string">
  /** WinUI SelectorBar (Windows only): text tabs with an accent indicator under the selected one. */
  let { value, options, onchange }: { value: T; options: { value: T; label: string }[]; onchange?: (v: T) => void } = $props();
</script>

<div class="g-selector" role="tablist">
  {#each options as o (o.value)}
    <button role="tab" aria-selected={o.value === value} class:on={o.value === value} onclick={() => onchange?.(o.value)}>{o.label}</button>
  {/each}
</div>

<style>
  .g-selector { display: inline-flex; gap: 4px; }
  button { position: relative; min-height: 32px; padding: 0 12px 4px; border: 0; border-radius: 4px; background: none; color: var(--text-2); font: inherit; cursor: default; }
  button:hover { background: var(--bg-hover); }
  .on { color: var(--text); }
  .on::after { content: ''; position: absolute; left: 50%; bottom: 3px; width: 16px; height: 3px; margin-left: -8px; border-radius: 2px; background: var(--accent); }
</style>
