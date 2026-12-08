<script lang="ts">
  import Icon from './Icon.svelte';
  import type { Status } from '../model/status';
  let { status, size = 40 }: { status: Status; size?: number } = $props();
  const r = 18;
  const c = 2 * Math.PI * r;
</script>

<span class="g-mark tone-{status.tone}" style:width="{size}px" style:height="{size}px">
  {#if status.progress !== null}
    <svg viewBox="0 0 40 40" class="ring">
      <circle cx="20" cy="20" r={r} class="bg" />
      <circle cx="20" cy="20" r={r} class="fg" stroke-dasharray={c} stroke-dashoffset={c * (1 - status.progress / 100)} />
    </svg>
    <Icon name={status.icon} size={size * 0.42} />
  {:else}
    <span class="disc"><Icon name={status.icon} size={size * 0.55} /></span>
  {/if}
</span>

<style>
  .g-mark { position: relative; display: grid; place-items: center; color: var(--tone); flex: none; }
  .disc { display: grid; place-items: center; width: 100%; height: 100%; border-radius: 50%; background: color-mix(in srgb, var(--tone) 14%, transparent); }
  .ring { position: absolute; inset: 0; transform: rotate(-90deg); }
  circle { fill: none; stroke-width: 3.5; }
  .bg { stroke: color-mix(in srgb, var(--tone) 18%, transparent); }
  .fg { stroke: var(--tone); stroke-linecap: round; transition: stroke-dashoffset .6s; }
</style>
