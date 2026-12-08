<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Icon } from '../../ui';
  let { children, light = false }: { children: Snippet; light?: boolean } = $props();
</script>

<div class="phone">
  <div class="screen">
    <div class="statusbar" class:light>
      <span class="time">9:41</span>
      <span class="island"></span>
      <span class="sys"><Icon name="wifi" size={15} /><Icon name="battery" size={20} /></span>
    </div>
    <div class="content">{@render children()}</div>
    <span class="home" class:light></span>
  </div>
</div>

<style>
  .phone { width: 417px; height: 876px; padding: 12px; border-radius: 64px; background: #1b1b1d; box-shadow: inset 0 0 0 2px #3a3a3c, 0 30px 60px rgba(0,0,0,.35); }
  .screen { position: relative; width: 393px; height: 852px; border-radius: 52px; overflow: hidden; background: var(--bg-window); }
  .statusbar { position: absolute; inset: 0 0 auto; height: 54px; display: flex; align-items: center; justify-content: space-between; padding: 6px 30px 0 46px; z-index: 5; color: var(--text); font-weight: 600; font-size: 17px; pointer-events: none; }
  .statusbar.light { color: #fff; }
  .island { position: absolute; left: 50%; top: 11px; transform: translateX(-50%); width: 124px; height: 36px; border-radius: 20px; background: #000; }
  .sys { display: flex; gap: 6px; align-items: center; }
  .content { position: absolute; inset: 0; }
  .home { position: absolute; bottom: 8px; left: 50%; transform: translateX(-50%); width: 140px; height: 5px; border-radius: 3px; background: var(--text); z-index: 5; opacity: .9; }
  .home.light { background: #fff; }
</style>
