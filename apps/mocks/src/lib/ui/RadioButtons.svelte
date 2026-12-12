<script lang="ts" generics="T extends string">
  /** WinUI RadioButtons (Windows only): a column of circular radios; the selected one has an accent dot. An option can carry a line of detail under its label. */
  let { value, options, onchange, label, disabled = false }: {
    value: T; options: { value: T; label: string; detail?: string }[]; onchange?: (v: T) => void; label?: string; disabled?: boolean;
  } = $props();
</script>

<div class="g-radios" role="radiogroup" aria-label={label}>
  {#each options as o (o.value)}
    <button role="radio" aria-checked={o.value === value} class:detailed={!!o.detail} {disabled} onclick={() => onchange?.(o.value)}>
      <span class="ring" class:on={o.value === value}></span>
      {#if o.detail}<span class="words"><span>{o.label}</span><small>{o.detail}</small></span>{:else}{o.label}{/if}
    </button>
  {/each}
</div>

<style>
  .g-radios { display: flex; flex-direction: column; }
  button { display: flex; align-items: center; gap: 8px; min-height: 40px; padding: 0; border: 0; background: none; color: var(--text); font: inherit; text-align: left; cursor: default; }
  button:disabled { opacity: .5; }
  .ring { flex: none; width: 20px; height: 20px; box-sizing: border-box; border-radius: 50%; border: 1px solid var(--text-2); background: var(--control-bg); }
  .ring.on { border-color: var(--accent); background: radial-gradient(circle, var(--accent) 0 5px, var(--bg-content) 5.5px 6.5px, var(--accent) 7px); }
  /* A radio with a detail line: the circle stays level with the label, the detail is caption text under it. */
  .detailed { align-items: flex-start; min-height: 0; padding: 6px 0; }
  .detailed .ring { margin-top: 0; }
  .words { display: flex; flex-direction: column; gap: 0; }
  .words span { line-height: 20px; }
  .words small { font-size: var(--fs-small); line-height: 16px; color: var(--text-2); }
</style>
