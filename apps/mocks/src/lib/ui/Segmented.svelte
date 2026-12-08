<script lang="ts" generics="T extends string">
  let { value, options, onchange }: { value: T; options: { value: T; label: string }[]; onchange?: (v: T) => void } = $props();
</script>

<div class="g-seg" role="radiogroup">
  {#each options as o (o.value)}
    <button role="radio" aria-checked={o.value === value} class:on={o.value === value} onclick={() => onchange?.(o.value)}>{o.label}</button>
  {/each}
</div>

<style>
  .g-seg { display: inline-flex; padding: 2px; gap: 2px; border-radius: calc(var(--r-sm) + 2px); background: var(--control-bg); box-shadow: inset 0 0 0 1px var(--control-border); }
  button { border: 0; background: transparent; padding: 0 12px; min-height: calc(var(--control-h) - 4px); border-radius: var(--r-sm); cursor: default; color: var(--text-2); }
  .on { background: var(--bg-content); color: var(--text); box-shadow: 0 1px 2px rgba(0,0,0,.15); }
  :global(.p-macos) .g-seg { background: rgba(120,120,128,.14); box-shadow: none; }
  :global(.p-macos.dark) .on, :global(.p-ios.dark) .on { background: #636366; }
  :global(.p-windows) .on { background: transparent; color: var(--text); box-shadow: inset 0 -3px 0 var(--accent); border-radius: 0; }
  :global(.p-linux) .g-seg { gap: 0; background: transparent; box-shadow: none; }
  :global(.p-linux) button { background: var(--control-bg); border-radius: 0; font-weight: 700; color: var(--text); }
  :global(.p-linux) button:first-child { border-radius: 8px 0 0 8px; }
  :global(.p-linux) button:last-child { border-radius: 0 8px 8px 0; }
  :global(.p-linux) .on { background: var(--accent); color: var(--accent-text); box-shadow: none; }
  :global(.p-ios) .g-seg { border-radius: 9px; box-shadow: none; width: 100%; }
  :global(.p-ios) button { flex: 1; min-height: 28px; font-size: 13px; font-weight: 500; border-radius: 7px; color: var(--text); }
</style>
