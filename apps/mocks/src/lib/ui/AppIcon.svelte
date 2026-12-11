<script lang="ts">
  // The app icon as each OS shows it: Liquid Glass on Apple platforms (rendered by
  // scripts/render-icons.py), the flat mark on Windows and Linux. Use `Logo` for glyphs.
  import Logo from './Logo.svelte';
  import { iconColor, palettes } from '../model/iconColor.svelte';
  import { usePlatform } from '../model/platform';

  let { size }: { size: number } = $props();
  const p = usePlatform();
  // macOS can't recolour an app's icon, so a picked colour never applies there.
  const colour = $derived(p === 'macos' ? palettes[0].id : iconColor.id);
  const src = (px: number) => `${import.meta.env.BASE_URL}icons/${colour}/Default-${px}.webp`;
  // The smallest rendered size that covers `size` points.
  const px = $derived([16, 32, 64, 128, 256, 512].find((s) => s >= size) ?? 512);
</script>

{#if p === 'ios' || p === 'macos'}
  <img src={src(px)} srcset="{src(px)} 1x, {src(px * 2)} 2x" width={size} height={size} alt="Glaze" />
{:else}
  <Logo {size} />
{/if}

<style>
  img { display: block; }
</style>
