<script lang="ts">
  import type { Snippet } from 'svelte';
  /** Renders children at their natural size, scaled down to fit the box. */
  let { width, height, max = 1, children }: { width: number; height: number; max?: number; children: Snippet } = $props();
  let cw = $state(0);
  let ch = $state(0);
  const scale = $derived(cw && ch ? Math.min(cw / width, ch / height, max) : 0);
</script>

<div class="frame" bind:clientWidth={cw} bind:clientHeight={ch}>
  <div class="inner" style:width="{width}px" style:height="{height}px" style:transform="translate(-50%, -50%) scale({scale})">
    {@render children()}
  </div>
</div>

<style>
  .frame { position: relative; width: 100%; height: 100%; overflow: hidden; }
  .inner { position: absolute; left: 50%; top: 50%; transform-origin: center; }
</style>
