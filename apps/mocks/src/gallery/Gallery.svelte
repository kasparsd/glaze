<script lang="ts">
  import Mock, { mockSize, surfaceLabel, type Surface } from '../lib/platforms/Mock.svelte';
  import Frame from './Frame.svelte';
  import { notes } from './notes';
  import { scenarios, store, type ScenarioId } from '../lib/model/store.svelte';
  import { platformNames } from '../lib/model/platform';
  import { status } from '../lib/model/status';
  import type { PaneId } from '../lib/screens/settings/panes';
  import type { Platform } from '../lib/model/types';

  const platforms: Platform[] = ['macos', 'windows', 'linux', 'ios'];
  const surfaces: Surface[] = ['menubar', 'settings'];

  // ── URL state: #/matrix?scenario=…&theme=… or #/macos/settings?… ──────────
  function parse() {
    const [path, q = ''] = location.hash.replace(/^#\/?/, '').split('?');
    const [a, b] = path.split('/');
    const params = new URLSearchParams(q);
    return {
      focus: platforms.includes(a as Platform) ? { platform: a as Platform, surface: (surfaces.includes(b as Surface) ? b : 'menubar') as Surface } : null,
      scenario: (params.get('scenario') ?? 'protected') as ScenarioId,
      dark: params.get('theme') === 'dark',
    };
  }
  const initial = parse();
  let focus = $state(initial.focus);
  let dark = $state(initial.dark);
  store.load(initial.scenario in scenarios ? initial.scenario : 'protected');

  $effect(() => {
    const q = `?scenario=${store.scenario}${dark ? '&theme=dark' : ''}`;
    const path = focus ? `${focus.platform}/${focus.surface}` : 'matrix';
    history.replaceState(null, '', `#/${path}${q}`);
  });

  // Pasted or edited links (hash changes) re-apply the URL state.
  $effect(() => {
    const onhash = () => {
      const next = parse();
      focus = next.focus;
      dark = next.dark;
      if (next.scenario !== store.scenario && next.scenario in scenarios) store.load(next.scenario);
    };
    addEventListener('hashchange', onhash);
    return () => removeEventListener('hashchange', onhash);
  });

  $effect(() => {
    const t = setInterval(() => store.tick(), 1000);
    return () => clearInterval(t);
  });

  // Which settings pane each platform shows; shared by both surfaces so
  // "Settings…" in the menu bar lands on the right pane.
  let panes = $state<Record<Platform, PaneId>>({ macos: 'general', windows: 'general', linux: 'general', ios: 'general' });
  const setPane = (p: Platform) => (pane: PaneId) => (panes[p] = pane);
  // Signed out, Settings opens where the person can act: the Account pane.
  $effect(() => {
    const pane: PaneId = store.scenario === 'signed-out' ? 'account' : 'general';
    for (const p of platforms) panes[p] = pane;
  });
  let surfaceOverride = $state<Partial<Record<Platform, Surface>>>({});

  function onsurface(p: Platform, s: Surface) {
    if (focus) focus = { platform: p, surface: s };
    else surfaceOverride[p] = s;
  }
</script>

<div class="gallery">
  <header class="bar">
    <a class="brand" href="#/matrix" onclick={() => (focus = null)}><strong>Glaze</strong> <span>platform mocks</span></a>

    <nav class="views">
      <button class:on={!focus} onclick={() => (focus = null)}>All platforms</button>
      {#each platforms as p (p)}
        <button class:on={focus?.platform === p} onclick={() => (focus = { platform: p, surface: focus?.surface ?? 'menubar' })}>{platformNames[p]}</button>
      {/each}
    </nav>

    <div class="controls">
      <label>
        <span>Scenario</span>
        <select value={store.scenario} onchange={(e) => store.load(e.currentTarget.value as ScenarioId)}>
          {#each Object.entries(scenarios) as [id, s] (id)}<option value={id}>{s.label}</option>{/each}
        </select>
      </label>
      <button class="theme" onclick={() => (dark = !dark)}>{dark ? '☾ Dark' : '☀︎ Light'}</button>
    </div>
  </header>

  <p class="blurb"><strong>{scenarios[store.scenario].label}.</strong> {scenarios[store.scenario].blurb} <span class="hint">Everything is clickable. All mocks share one simulated engine.</span></p>

  {#if !focus}
    <div class="matrix">
      {#each platforms as p (p)}
        {@const st = status(p)}
        <div class="col-head">
          <strong>{platformNames[p]}</strong>
          <span class="dot tone-{st.tone}"></span>
        </div>
      {/each}
      {#each surfaces as s (s)}
        {#each platforms as p (p)}
          {@const shown = surfaceOverride[p] && s === 'settings' ? 'settings' : s}
          <figure class="cell" class:ios={p === 'ios'}>
            <button class="label" onclick={() => (focus = { platform: p, surface: s })} title="Open full size">
              <b class="plat">{platformNames[p]} ·</b> {surfaceLabel[p][s]} <span>↗</span>
            </button>
            <div class="stage">
              <Frame width={mockSize(p).w} height={mockSize(p).h}>
                <Mock platform={p} surface={shown} {dark} pane={panes[p]} onpane={setPane(p)} onsurface={(next) => onsurface(p, next)} />
              </Frame>
            </div>
          </figure>
        {/each}
      {/each}
    </div>
  {:else}
    {@const p = focus.platform}
    <div class="focus">
      <div class="focus-stage">
        {#key p}
          <Frame width={mockSize(p).w} height={mockSize(p).h}>
            <Mock platform={p} surface={focus.surface} {dark} pane={panes[p]} onpane={setPane(p)} onsurface={(next) => onsurface(p, next)} />
          </Frame>
        {/key}
      </div>
      <aside class="side">
        <div class="tabs">
          {#each surfaces as s (s)}
            <button class:on={focus.surface === s} onclick={() => (focus = { platform: p, surface: s })}>{surfaceLabel[p][s]}</button>
          {/each}
        </div>
        <h3>Design notes</h3>
        <ul>{#each notes[p][focus.surface] as n, i (i)}<li>{n}</li>{/each}</ul>
      </aside>
    </div>
  {/if}
</div>
