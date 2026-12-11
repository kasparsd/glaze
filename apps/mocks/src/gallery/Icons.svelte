<script lang="ts">
  // Every form of the Glaze mark. The Liquid Glass images are rendered by scripts/render-icons.py.
  import { Logo } from '../lib/ui';
  import CookieDrive from './CookieDrive.svelte';
  import TrayIcon from '../lib/shells/TrayIcon.svelte';
  import { iconColor, palettes } from '../lib/model/iconColor.svelte';
  import type { Status } from '../lib/model/status';

  const renditions = [
    { id: 'Default', name: 'Default' }, { id: 'Dark', name: 'Dark' },
    { id: 'ClearLight', name: 'Clear, light' }, { id: 'ClearDark', name: 'Clear, dark' },
    { id: 'TintedLight', name: 'Tinted, light' }, { id: 'TintedDark', name: 'Tinted, dark' },
  ];
  const points = [16, 32, 64, 128, 256, 512];
  const logoSizes = [16, 20, 24, 32, 48, 64, 128, 256];
  const monoSizes = [16, 18, 22, 24, 32, 48, 64, 128];
  const monoOn = [
    { name: 'Light', bg: '#f2f2f7', ink: '#1d1d1f' }, { name: 'Dark', bg: '#1c1c1e', ink: '#f5f5f7' },
    { name: 'Accent', bg: '#0a6cff', ink: '#ffffff' }, { name: 'Caramel', bg: '#f58a2e', ink: '#ffffff' },
  ];
  const tray = [
    { health: 'backed-up', name: 'Idle' }, { health: 'backing-up', name: 'Uploading' }, { health: 'paused', name: 'Paused' },
    { health: 'needs-attention', name: 'Needs attention' }, { health: 'offline', name: 'Off' },
  ];
  const src = (colour: string, rendition: string, px: number) => `${import.meta.env.BASE_URL}icons/${colour}/${rendition}-${px}.webp`;
  const current = $derived(palettes.find((p) => p.id === iconColor.id) ?? palettes[0]);
</script>

<div class="icons">
  <div class="pick" role="radiogroup" aria-label="Icon colour">
    {#each palettes as c (c.id)}
      <button role="radio" aria-checked={iconColor.id === c.id} class:on={iconColor.id === c.id} onclick={() => (iconColor.id = c.id)}>
        <Logo size={20} colour={c.id} /> {c.name}
        <span class="tag {c.paid ? 'future' : 'implemented'}">{c.paid ? 'Paid, future' : 'Default'}</span>
      </button>
    {/each}
  </div>

  <section>
    <h2>App icon: {current.name}</h2>
    <p>macOS Liquid Glass in all six appearances, at 16 to 512 points (2× images, so up to 1024 px).</p>
    {#each renditions as r (r.id)}
      <h3>{r.name}</h3>
      <div class="strip wall">
        {#each points as pt (pt)}
          <figure>
            <img src={src(iconColor.id, r.id, pt)} srcset="{src(iconColor.id, r.id, pt)} 1x, {src(iconColor.id, r.id, pt * 2)} 2x"
              width={pt} height={pt} alt="{current.name}, {r.name}, {pt} points" loading="lazy" />
            <figcaption>{pt} pt</figcaption>
          </figure>
        {/each}
      </div>
    {/each}
  </section>

  <section>
    <h2>Every colour, every appearance</h2>
    <div class="grid wall">
      <span></span>{#each renditions as r (r.id)}<strong>{r.name}</strong>{/each}
      {#each palettes as c (c.id)}
        <strong>{c.name}</strong>
        {#each renditions as r (r.id)}<img src={src(c.id, r.id, 256)} width="104" height="104" alt="{c.name}, {r.name}" loading="lazy" />{/each}
      {/each}
    </div>
  </section>

  <section>
    <h2>Flat logo</h2>
    <p>The vector mark used inside the apps, on Windows, Linux and as a favicon.</p>
    {#each palettes as c (c.id)}
      <h3>{c.name}</h3>
      <div class="strip">
        {#each logoSizes as s (s)}<figure><Logo size={s} colour={c.id} /><figcaption>{s} px</figcaption></figure>{/each}
      </div>
    {/each}
  </section>

  <section>
    <h2>Monochrome glyph</h2>
    <p>One colour, for menu bar, tray and symbolic icons.</p>
    {#each monoOn as m (m.name)}
      <h3>{m.name}</h3>
      <div class="strip" style:background={m.bg} style:color={m.ink}>
        {#each monoSizes as s (s)}<figure><Logo mono size={s} /><figcaption>{s} px</figcaption></figure>{/each}
      </div>
    {/each}
  </section>

  <section>
    <h2>Tray states</h2>
    <p>Windows and Linux design. The macOS app uses SF Symbols in the menu bar.</p>
    {#each monoOn.slice(0, 2) as m (m.name)}
      <div class="strip" style:background={m.bg} style:color={m.ink} style:--bar-bg={m.bg}>
        {#each tray as t (t.health)}
          <figure>
            <span class="pair">
              {#each [16, 22, 32] as s (s)}<TrayIcon size={s} status={{ health: t.health, headline: t.name } as Status} />{/each}
            </span>
            <figcaption>{t.name}</figcaption>
          </figure>
        {/each}
      </div>
    {/each}
  </section>

  <section>
    <h2>Considered alternative: cookie drive <span class="tag pending">Not used</span></h2>
    <p>A glazed drive that reads as a cookie. The muffin stays the Glaze mark.</p>
    <h3>Colour</h3>
    <div class="strip">
      {#each logoSizes as s (s)}<figure><CookieDrive size={s} colour={iconColor.id} /><figcaption>{s} px</figcaption></figure>{/each}
    </div>
    <h3>Every colour</h3>
    <div class="strip">
      {#each palettes as c (c.id)}<figure><CookieDrive size={64} colour={c.id} /><figcaption>{c.name}</figcaption></figure>{/each}
    </div>
    <h3>Outline glyph</h3>
    {#each monoOn.slice(0, 2) as m (m.name)}
      <div class="strip" style:background={m.bg} style:color={m.ink}>
        {#each monoSizes as s (s)}<figure><CookieDrive mono size={s} /><figcaption>{s} px</figcaption></figure>{/each}
      </div>
    {/each}
  </section>
</div>

<style>
  .icons { padding: 14px 20px 40px; display: flex; flex-direction: column; gap: 32px; max-width: 1240px; margin: 0 auto; }
  h2 { margin: 0 0 4px; font-size: 18px; }
  h3 { margin: 14px 0 6px; font-size: 13px; }
  p { margin: 0 0 8px; font-size: 13px; opacity: .7; }
  .pick { display: flex; flex-wrap: wrap; gap: 8px; }
  .pick button { display: flex; align-items: center; gap: 7px; padding: 6px 10px; font: inherit; font-size: 13px; color: inherit;
    background: none; border: 1px solid color-mix(in srgb, CanvasText 15%, transparent); border-radius: 9px; cursor: pointer; }
  .pick button.on { border-color: Highlight; box-shadow: 0 0 0 1px Highlight; }
  .strip { display: flex; align-items: flex-start; gap: 24px; padding: 16px; border-radius: 12px; overflow-x: auto;
    background: color-mix(in srgb, CanvasText 5%, transparent); }
  /* Clear and tinted icons need a wallpaper behind them. */
  .wall { background: linear-gradient(135deg, #7a8fb8, #b98aa6); color: #fff; }
  figure { margin: 0; display: flex; flex-direction: column; align-items: center; gap: 6px; flex: none; }
  figure img { display: block; }
  figcaption { font-size: 11px; opacity: .75; }
  .pair { display: flex; align-items: center; gap: 12px; }
  .grid { display: grid; grid-template-columns: 90px repeat(6, 1fr); gap: 12px; align-items: center; justify-items: center;
    padding: 16px; border-radius: 12px; font-size: 12px; overflow-x: auto; }
</style>
