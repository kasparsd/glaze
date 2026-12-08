<script lang="ts">
  import Icon from './Icon.svelte';
  let { checked = false, onchange, label }: { checked?: boolean; onchange?: (v: boolean) => void; label?: string } = $props();
</script>

<button class="g-check" role="checkbox" aria-checked={checked} aria-label={label} onclick={() => onchange?.(!checked)}>
  <span class="box" class:on={checked}>{#if checked}<Icon name="check" size={12} />{/if}</span>
</button>

<style>
  .g-check { background: none; border: 0; padding: 0; display: inline-flex; cursor: default; --icon-stroke: 3; }
  .box {
    width: 16px; height: 16px; border-radius: 4px; display: grid; place-items: center;
    background: var(--control-bg); box-shadow: inset 0 0 0 1px var(--border); color: var(--accent-text);
  }
  .on { background: var(--accent); box-shadow: none; }
  :global(.p-windows) .box { width: 20px; height: 20px; }
  :global(.p-linux) .box { width: 18px; height: 18px; border-radius: 5px; box-shadow: inset 0 0 0 2px var(--text-3); }
  :global(.p-ios) .box { width: 22px; height: 22px; border-radius: 50%; }
</style>
