<script lang="ts">
  /** WinUI InfoBadge (Windows only): a small round badge on a navigation item, with a number or a caution glyph. */
  let { value, caution = false, dot = false, label }: { value?: number; caution?: boolean; dot?: boolean; label?: string } = $props();
</script>

<span class="g-badge" class:caution class:dot={dot || (!caution && value === undefined)} role="img" aria-label={label ?? (caution ? 'Needs attention' : String(value ?? ''))}>
  {#if caution && !dot}!{:else if value !== undefined}{value}{/if}
</span>

<style>
  .g-badge {
    display: inline-grid; place-items: center; box-sizing: border-box; min-width: 16px; height: 16px; padding: 0 4px; border-radius: 8px;
    background: var(--accent); color: var(--accent-text); font-size: 11px; font-weight: 600; line-height: 1; font-variant-numeric: tabular-nums;
  }
  .caution { width: 16px; padding: 0; background: var(--warn); color: #fff; font-size: 11px; font-weight: 700; }
  :global(.p-windows.dark) .caution { color: #000; }
  .caution.dot { width: 6px; }
  .dot { min-width: 6px; width: 6px; height: 6px; padding: 0; border-radius: 3px; }
</style>
