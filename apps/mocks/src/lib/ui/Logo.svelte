<script lang="ts">
  // The Glaze mark: a muffin with glaze dripping over its cup. Colour variant
  // for app icons and windows; `mono` is the template glyph for status items,
  // with a solid glaze over an outlined cup and the shine cut out of it.
  // Colours come from model/palettes.json: the picked one, or `colour` to show a specific one.
  import { iconColor, palette } from '../model/iconColor.svelte';

  let { size = 32, mono = false, colour }: { size?: number; mono?: boolean; colour?: string } = $props();
  const c = $derived(palette(colour ?? iconColor.id));
  const id = `lg${Math.random().toString(36).slice(2, 7)}`;

  const glaze = 'M10 31C10 19 20 10 32 10S54 19 54 31C54 35 51.5 37 48.5 37C45.5 37 45 34 42 34C38.5 34 40 44 35.5 44C31 44 32.5 34 29 34C25.5 34 25.5 39 21.5 39C18 39 18 35.5 14.5 35.5C12 35.5 10 34 10 31Z';
</script>

<svg width={size} height={size} viewBox={mono ? '6 8.5 52 52' : '0 0 64 64'} aria-label="Glaze">
  {#if mono}
    <defs>
      <!-- Keeps a clear gap between the glaze and the cup. -->
      <mask id="{id}c" maskUnits="userSpaceOnUse" x="0" y="0" width="64" height="64">
        <rect width="64" height="64" fill="#fff"/>
        <path d={glaze} fill="#000" stroke="#000" stroke-width="6"/>
      </mask>
      <!-- The shine is bold so it survives at 16 px. -->
      <mask id="{id}s" maskUnits="userSpaceOnUse" x="0" y="0" width="64" height="64">
        <rect width="64" height="64" fill="#fff"/>
        <path d="M18 26.5C19.5 21.5 23 18 28 16.5" fill="none" stroke="#000" stroke-width="4.5" stroke-linecap="round"/>
      </mask>
    </defs>
    <path mask="url(#{id}c)" d="M16.5 43L19.2 53.5Q20 56.5 23 56.5H41Q44 56.5 44.8 53.5L47.5 43" fill="none" stroke="currentColor" stroke-width="5" stroke-linecap="round" stroke-linejoin="round"/>
    <path mask="url(#{id}s)" d={glaze} fill="currentColor"/>
  {:else}
    <defs>
      <linearGradient id="{id}b" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color={c.bg[0]}/><stop offset="1" stop-color={c.bg[1]}/></linearGradient>
      <linearGradient id="{id}d" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color={c.cup[0]}/><stop offset="1" stop-color={c.cup[1]}/></linearGradient>
      <linearGradient id="{id}g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color={c.glaze[0]}/><stop offset="1" stop-color={c.glaze[1]}/></linearGradient>
    </defs>
    <rect width="64" height="64" rx="15" fill="url(#{id}b)"/>
    <path d="M15 34L19.2 53.5Q20 56.5 23 56.5H41Q44 56.5 44.8 53.5L49 34Z" fill="url(#{id}d)"/>
    <path d="M25.5 40L27 54M32 46V54M38.5 40L37 54" fill="none" stroke={c.pleat} stroke-width="3" stroke-linecap="round"/>
    <path d={glaze} fill="url(#{id}g)"/>
    <path d="M18 26.5C19.5 21.5 23 18 28 16.5" fill="none" stroke={c.shine} stroke-width="4" stroke-linecap="round"/>
  {/if}
</svg>
