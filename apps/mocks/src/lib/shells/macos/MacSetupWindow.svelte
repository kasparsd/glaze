<script lang="ts">
  /** The "Set Up Glaze" window (GlazeApp.swift: `Window("Set Up Glaze", id: "setup")`, content size 500 × 440). macOS 26 draws windows with large concentric corners.. */
  import type { Snippet } from 'svelte';
  let { children }: { children: Snippet } = $props();
</script>

<div class="win" role="dialog" aria-label="Set Up Glaze">
  <div class="title">
    <div class="lights"><span class="r"></span><span class="y dim"></span><span class="g dim"></span></div>
    <strong>Set Up Glaze</strong>
  </div>
  <div class="body">{@render children()}</div>
</div>

<style>
  .win { width: 500px; border-radius: var(--r-win); overflow: hidden; background: var(--bg-window); box-shadow: var(--shadow-window); }
  .title { position: relative; height: 44px; display: grid; place-items: center; background: var(--bg-window); }
  .title strong { font-size: 13px; font-weight: 600; }
  .lights { position: absolute; left: 18px; top: 16px; display: flex; gap: 8px; }
  .lights span { width: 12px; height: 12px; border-radius: 50%; box-shadow: inset 0 0 0 .5px rgba(0,0,0,.15); }
  .r { background: #ff5f57; } .y { background: #febc2e; } .g { background: #28c840; }
  .dim { background: var(--text-3); opacity: .5; }
  .body { height: 440px; }
</style>
