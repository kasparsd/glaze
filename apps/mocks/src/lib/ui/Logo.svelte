<script lang="ts">
  // The Glaze mark: a muffin that is mostly glaze, dripping over a wide, low cup. Colour variant
  // for app icons and windows; `mono` is the template glyph for status items,
  // with a big solid glaze over a wide cup and the shine cut out of it.
  // Colours come from model/palettes.json: the picked one, or `colour` to show a specific one.
  import { iconColor, palette } from '../model/iconColor.svelte';

  let { size = 32, mono = false, colour }: { size?: number; mono?: boolean; colour?: string } = $props();
  const c = $derived(palette(colour ?? iconColor.id));
  const id = `lg${Math.random().toString(36).slice(2, 7)}`;

  const glaze = 'M6 33C6 18 18 8 32 8S58 18 58 33C58 38 55 40.5 51.5 40.5C48 40.5 47.5 36.5 44 36.5C40 36.5 41.5 47 36.5 47C31.5 47 33 36.5 29 36.5C25 36.5 24.5 42.5 20 42.5C16 42.5 16.5 37.5 12.5 37.5C9 37.5 6 36.5 6 33Z';
  const cup = 'M12.5 35L16.8 50Q17.8 53.5 21.8 53.5H42.2Q46.2 53.5 47.2 50L51.5 35Z';
  const shine = 'M14.5 27C16 20.5 20.5 16 26.5 14.5';
</script>

<svg width={size} height={size} viewBox={mono ? '3.5 2.25 57 57' : '0 0 64 64'} aria-label="Glaze">
  {#if mono}
    <defs>
      <!-- Keeps a clear gap between the glaze and the cup. -->
      <mask id="{id}c" maskUnits="userSpaceOnUse" x="0" y="0" width="64" height="64">
        <rect width="64" height="64" fill="#fff"/>
        <path d={glaze} fill="#000" stroke="#000" stroke-width="5.5"/>
      </mask>
      <!-- The shine is bold so it survives at 16 px. -->
      <mask id="{id}s" maskUnits="userSpaceOnUse" x="0" y="0" width="64" height="64">
        <rect width="64" height="64" fill="#fff"/>
        <path d={shine} fill="none" stroke="#000" stroke-width="4.5" stroke-linecap="round"/>
      </mask>
    </defs>
    <path mask="url(#{id}c)" d={cup} fill="currentColor"/>
    <path mask="url(#{id}s)" d={glaze} fill="currentColor"/>
  {:else}
    <defs>
      <linearGradient id="{id}b" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color={c.bg[0]}/><stop offset="1" stop-color={c.bg[1]}/></linearGradient>
      <linearGradient id="{id}d" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color={c.cup[0]}/><stop offset="1" stop-color={c.cup[1]}/></linearGradient>
      <linearGradient id="{id}g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color={c.glaze[0]}/><stop offset="1" stop-color={c.glaze[1]}/></linearGradient>
    </defs>
    <rect width="64" height="64" rx="15" fill="url(#{id}b)"/>
    <g transform="translate(32 32) scale(.84) translate(-32 -30.75)">
      <path d={cup} fill="url(#{id}d)"/>
      <path d={glaze} fill="url(#{id}g)"/>
      <path d={shine} fill="none" stroke={c.shine} stroke-width="4.2" stroke-linecap="round"/>
    </g>
  {/if}
</svg>
