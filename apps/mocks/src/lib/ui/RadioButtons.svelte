<script lang="ts" generics="T extends string">
  /** WinUI RadioButtons (Windows only): a column of circular radios; the selected one has an accent dot. */
  let { value, options, onchange, label }: { value: T; options: { value: T; label: string }[]; onchange?: (v: T) => void; label?: string } = $props();
</script>

<div class="g-radios" role="radiogroup" aria-label={label}>
  {#each options as o (o.value)}
    <button role="radio" aria-checked={o.value === value} onclick={() => onchange?.(o.value)}>
      <span class="ring" class:on={o.value === value}></span>{o.label}
    </button>
  {/each}
</div>

<style>
  .g-radios { display: flex; flex-direction: column; }
  button { display: flex; align-items: center; gap: 8px; min-height: 40px; padding: 0; border: 0; background: none; color: var(--text); font: inherit; text-align: left; cursor: default; }
  .ring { flex: none; width: 20px; height: 20px; box-sizing: border-box; border-radius: 50%; border: 1px solid var(--text-2); background: var(--control-bg); }
  .ring.on { border-color: var(--accent); background: radial-gradient(circle, var(--accent) 0 5px, var(--bg-content) 5.5px 6.5px, var(--accent) 7px); }
</style>
