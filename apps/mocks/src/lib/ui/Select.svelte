<script lang="ts" generics="T extends string">
  import Icon from './Icon.svelte';
  let { value, options, onchange }: { value: T; options: { value: T; label: string }[]; onchange?: (v: T) => void } = $props();
</script>

<label class="g-select">
  <select {value} onchange={(e) => onchange?.((e.currentTarget as HTMLSelectElement).value as T)}>
    {#each options as o (o.value)}<option value={o.value}>{o.label}</option>{/each}
  </select>
  <Icon name="chevron-down" size={12} />
</label>

<style>
  .g-select { position: relative; display: inline-flex; align-items: center; }
  select {
    appearance: none; min-height: var(--control-h); padding: 0 28px 0 10px; border-radius: var(--r-sm);
    border: 1px solid var(--control-border); background: var(--control-bg); cursor: default; min-width: 120px;
  }
  .g-select :global(.g-icon) { position: absolute; right: 9px; pointer-events: none; color: var(--text-2); }
  :global(.p-macos) select { box-shadow: 0 .5px 1px rgba(0,0,0,.12); }
  :global(.p-linux) select { border: 0; font-weight: 600; }
  /* WinUI ComboBox: 160 px, 1px border darker at the bottom, chevron at the right. */
  :global(.p-windows) select { min-width: 160px; font: inherit; color: var(--text); border-bottom-color: var(--control-border-bottom); }
  :global(.p-ios) select { background: transparent; border: 0; color: var(--text-2); text-align: right; padding-right: 22px; min-width: 0; }
</style>
