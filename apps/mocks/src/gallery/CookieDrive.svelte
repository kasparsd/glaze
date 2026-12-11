<script lang="ts">
  // Considered alternative to the muffin, not used in the apps: a glazed drive that reads as
  // a cookie ("C3"). `mono` is its outline glyph, drawn on an 18 px grid. See
  // docs/apps/client-apps.md, "Alternatives considered".
  import { palette } from '../lib/model/iconColor.svelte';

  let { size = 32, mono = false, colour = 'caramel' }: { size?: number; mono?: boolean; colour?: string } = $props();
  const c = $derived(palette(colour));
  const uid = $props.id();

  const body = 'M22 11H42Q53 11 53 22V43Q53 54 42 54H22Q11 54 11 43V22Q11 11 22 11Z';
  const pour = 'M0 -33H64V31H53C53 36 46 36 46 31C46 28 41 28 41 32V38C41 43 34 43 34 38V32C34 28 28 28 28 31C28 36 21 36 21 31C21 28 11 34 11 30H0Z';
  const glyphGlaze = 'M1 5.75Q1 1 5.75 1H12.25Q17 1 17 5.75V9.5C17 11 14 11 14 9.5C14 8 11 8 11 9.5V11C11 13.5 7 13.5 7 11V9C7 7.5 1 8.5 1 9Z';
</script>

<svg width={size} height={size} viewBox={mono ? '0 0 18 18' : '0 0 64 64'} role="img" aria-label="Cookie drive">
  {#if mono}
    <defs>
      <mask id="{uid}s" maskUnits="userSpaceOnUse" x="0" y="0" width="18" height="18">
        <rect width="18" height="18" fill="#fff"/>
        <path d="M4 6.75C4 5 5 4 7 4" fill="none" stroke="#000" stroke-width="1.5" stroke-linecap="round"/>
      </mask>
    </defs>
    <rect x="1.75" y="1.75" width="14.5" height="14.5" rx="4" fill="none" stroke="currentColor" stroke-width="1.5"/>
    <path mask="url(#{uid}s)" d={glyphGlaze} fill="currentColor"/>
    <circle cx="13.5" cy="13.5" r="1.25" fill="currentColor"/>
  {:else}
    <defs>
      <linearGradient id="{uid}b" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color={c.bg[0]}/><stop offset="1" stop-color={c.bg[1]}/></linearGradient>
      <linearGradient id="{uid}g" gradientUnits="userSpaceOnUse" x1="0" y1="11" x2="0" y2="43"><stop offset="0" stop-color={c.glaze[0]}/><stop offset="1" stop-color={c.glaze[1]}/></linearGradient>
      <clipPath id="{uid}c"><path d={body}/></clipPath>
    </defs>
    <rect width="64" height="64" rx="15" fill="url(#{uid}b)"/>
    <path d={body} fill={c.cup[1]}/>
    <path clip-path="url(#{uid}c)" d={pour} fill="url(#{uid}g)"/>
    <path d="M17 24C17 19 20 17 26 17" fill="none" stroke={c.shine} stroke-width="3.6" stroke-linecap="round"/>
    <!-- Two chips, and a third that glows as the drive light. -->
    <circle cx="20" cy="45" r="3" fill="#000" opacity=".32"/>
    <circle cx="29" cy="49" r="2.2" fill="#000" opacity=".32"/>
    <circle cx="44" cy="46" r="2.6" fill={c.shine}/>
  {/if}
</svg>
