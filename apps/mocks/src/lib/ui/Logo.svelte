<script lang="ts">
  // The Glaze mark: a muffin that is mostly glaze, dripping over a wide, low cup. Colour variant
  // for app icons and windows; `mono` is the template glyph for status items,
  // with a big solid glaze over a wide cup and the shine cut out of it.
  // Colours come from model/palettes.json: the picked one, or `colour` to show a specific one.
  import { iconColor, palette } from '../model/iconColor.svelte';

  // `spin` (mono only): inside a still dome the drips and shine slide sideways, the shine
  // bending to match the curve, so the muffin seems to turn.
  let { size = 32, mono = false, spin = false, colour }: { size?: number; mono?: boolean; spin?: boolean; colour?: string } = $props();
  const c = $derived(palette(colour ?? iconColor.id));
  const id = `lg${Math.random().toString(36).slice(2, 7)}`;

  const glaze = 'M6 33C6 18 18 8 32 8S58 18 58 33C58 38 55 40.5 51.5 40.5C48 40.5 47.5 36.5 44 36.5C40 36.5 41.5 47 36.5 47C31.5 47 33 36.5 29 36.5C25 36.5 24.5 42.5 20 42.5C16 42.5 16.5 37.5 12.5 37.5C9 37.5 6 36.5 6 33Z';
  const cup = 'M12.5 35L16.8 50Q17.8 53.5 21.8 53.5H42.2Q46.2 53.5 47.2 50L51.5 35Z';
  const shine = 'M14.5 27C16 20.5 20.5 16 26.5 14.5';
  // The same drips as a strip that repeats every 52 units, and the dome that frames it.
  const wave = 'c4 0 3.5 5 7.5 5c4.5 0 5-6 9-6c4 0 2.5 10.5 7.5 10.5c5 0 3.5-10.5 7.5-10.5c3.5 0 4 4 7.5 4c3.5 0 4-4 6.5-4c3 0 3 1 6.5 1';
  const drips = `M-91.5 37.5${wave.repeat(4)}V0H-91.5Z`;
  const dome = 'M6 33C6 18 18 8 32 8S58 18 58 33C58 52 6 52 6 33Z';
  // The shine on its way across: out of sight, left side, top, right side, out of sight.
  const sweep = [
    'M8 36C8.2 31 9 28 10.5 25',
    shine,
    'M24 15.8C29 13.8 35 13.8 40 15.8',
    'M37.5 14.5C43.5 16 48 20.5 49.5 27',
    'M53.5 25C55 28 55.8 31 56 36',
  ].join(';');
  // SVG animation ignores CSS media queries, so Reduce Motion is checked here.
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
</script>

<svg width={size} height={size} viewBox={mono ? '3.5 2.25 57 57' : '0 0 64 64'} aria-label="Glaze">
  {#if mono}
    <defs>
      <!-- Keeps a clear gap between the glaze and the cup. -->
      <mask id="{id}c" maskUnits="userSpaceOnUse" x="0" y="0" width="64" height="64">
        <rect width="64" height="64" fill="#fff"/>
        {#if spin}
          <path class="turn" d={drips} fill="#000" stroke="#000" stroke-width="5.5"/>
        {:else}
          <path d={glaze} fill="#000" stroke="#000" stroke-width="5.5"/>
        {/if}
      </mask>
      <!-- Stops the moving shine short of the edge, so the dome's outline stays whole. -->
      <clipPath id="{id}i"><path d={dome} transform="translate(32 30) scale(.84) translate(-32 -30)"/></clipPath>
      <!-- The shine is bold so it survives at 16 px. -->
      <mask id="{id}s" maskUnits="userSpaceOnUse" x="0" y="0" width="64" height="64">
        <rect width="64" height="64" fill="#fff"/>
        <g clip-path={spin ? `url(#${id}i)` : undefined}>
          <path d={shine} fill="none" stroke="#000" stroke-width="4.5" stroke-linecap="round">
            {#if spin && !still}<animate attributeName="d" values={sweep} dur="2s" repeatCount="indefinite"/>{/if}
          </path>
        </g>
      </mask>
      <clipPath id="{id}o"><path d={dome}/></clipPath>
    </defs>
    <path mask="url(#{id}c)" d={cup} fill="currentColor"/>
    {#if spin}
      <g mask="url(#{id}s)">
        <g clip-path="url(#{id}o)"><path class="turn" d={drips} fill="currentColor"/></g>
      </g>
    {:else}
      <path mask="url(#{id}s)" d={glaze} fill="currentColor"/>
    {/if}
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

<style>
  .turn { animation: turn 2s linear infinite; }
  @keyframes turn { to { transform: translateX(52px); } }
  @media (prefers-reduced-motion: reduce) { .turn { animation: none; } }
</style>
