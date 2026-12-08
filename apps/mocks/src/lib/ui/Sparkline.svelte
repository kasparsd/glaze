<script lang="ts">
  let { values, max = 100, width = 120, height = 28 }: { values: number[]; max?: number; width?: number; height?: number } = $props();
  const d = $derived(
    values.map((v, i) => `${i === 0 ? 'M' : 'L'}${((i / (values.length - 1)) * width).toFixed(1)},${(height - (Math.min(v, max) / max) * (height - 2) - 1).toFixed(1)}`).join(' '),
  );
</script>

<svg class="g-spark" {width} {height} viewBox="0 0 {width} {height}" aria-hidden="true">
  <path d="{d} L{width},{height} L0,{height} Z" class="area" />
  <path {d} class="line" />
</svg>

<style>
  .g-spark { display: block; overflow: visible; }
  .line { fill: none; stroke: var(--accent); stroke-width: 1.5; stroke-linejoin: round; }
  .area { fill: var(--accent-soft); }
</style>
