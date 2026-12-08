<script lang="ts">
  import Mock, { mockSize, surfaceLabel, surfacesOf, type Surface } from '../lib/platforms/Mock.svelte';
  import Frame from './Frame.svelte';
  import { Logo } from '../lib/ui';
  import { notes } from './notes';
  import { scenarios, store, type ScenarioId } from '../lib/model/store.svelte';
  import { platformNames } from '../lib/model/platform';
  import type { DestinationKind } from '../lib/model/types';
  import { status } from '../lib/model/status';
  import type { PageId, PaneId } from '../lib/screens/settings/panes';
  import type { Platform } from '../lib/model/types';

  const platforms: Platform[] = ['macos', 'windows', 'linux', 'ios'];
  const surfaces: Surface[] = ['menubar', 'app', 'settings', 'setup'];
  const matrixRows: Surface[] = ['menubar', 'app', 'settings'];
  const pageIds: PageId[] = ['overview', 'restore', 'activity'];
  const paneIds: PaneId[] = ['general', 'account', 'folders', 'exclusions', 'performance'];

  // ── URL state: #/matrix?scenario=…&theme=… or #/macos/settings?… ──────────
  function parse() {
    const [path, q = ''] = location.hash.replace(/^#\/?/, '').split('?');
    const [a, b] = path.split('/');
    const params = new URLSearchParams(q);
    return {
      focus: platforms.includes(a as Platform) ? { platform: a as Platform, surface: (surfaces.includes(b as Surface) ? b : 'menubar') as Surface } : null,
      scenario: (params.get('scenario') ?? 'protected') as ScenarioId,
      dest: (params.get('dest') === 'glaze' ? 'glaze' : 'backblaze') as DestinationKind,
      dark: params.get('theme') === 'dark',
      page: pageIds.find((x) => x === params.get('page')),
      pane: paneIds.find((x) => x === params.get('pane')),
    };
  }
  const initial = parse();
  let focus = $state(initial.focus);
  let dark = $state(initial.dark);
  // Destination first: some scenarios (unreachable server, changed certificate) only exist for a Glaze server.
store.setDestination(initial.dest);
store.load(initial.scenario in scenarios ? initial.scenario : 'protected');

  // Which page / settings pane each platform shows. Shared by every surface so
  // the glance menu lands on the right view.
  let pages = $state<Record<Platform, PageId>>({ macos: 'overview', windows: 'overview', linux: 'overview', ios: 'overview' });
  let panes = $state<Record<Platform, PaneId>>({ macos: 'general', windows: 'general', linux: 'general', ios: 'general' });
  const setPage = (p: Platform) => (page: PageId) => (pages[p] = page);
  const setPane = (p: Platform) => (pane: PaneId) => (panes[p] = pane);
  if (store.scenario === 'signed-out') for (const p of platforms) panes[p] = 'account';
  if (initial.focus) {
    if (initial.page) pages[initial.focus.platform] = initial.page;
    if (initial.pane) panes[initial.focus.platform] = initial.pane;
  }

  $effect(() => {
    let q = `?scenario=${store.scenario}${store.destination.kind === 'glaze' ? '&dest=glaze' : ''}${dark ? '&theme=dark' : ''}`;
    if (focus?.surface === 'app') q += `&page=${pages[focus.platform]}`;
    if (focus?.surface === 'settings') q += `&pane=${panes[focus.platform]}`;
    const path = focus ? `${focus.platform}/${focus.surface}` : 'matrix';
    history.replaceState(null, '', `#/${path}${q}`);
  });

  // Pasted or edited links (hash changes) re-apply the URL state.
  $effect(() => {
    const onhash = () => {
      const next = parse();
      focus = next.focus;
      dark = next.dark;
      if (next.dest !== store.destination.kind) store.setDestination(next.dest);
      if (next.focus && next.page) pages[next.focus.platform] = next.page;
      if (next.scenario !== store.scenario && next.scenario in scenarios) loadScenario(next.scenario as ScenarioId, next.pane);
      else if (next.focus && next.pane) panes[next.focus.platform] = next.pane;
    };
    addEventListener('hashchange', onhash);
    return () => removeEventListener('hashchange', onhash);
  });

  $effect(() => {
    const t = setInterval(() => store.tick(), 1000);
    return () => clearInterval(t);
  });

  // Signed out, Settings opens where the person can act: the Account pane.
  // Loading a scenario resets Settings to where the person can act (Account
  // when signed out); a pane named in the URL wins.
  function loadScenario(id: ScenarioId, pane?: PaneId) {
    store.load(id);
    const fallback: PaneId = id === 'signed-out' ? 'account' : 'general';
    for (const p of platforms) panes[p] = fallback;
    if (pane && focus) panes[focus.platform] = pane;
  }
  // In the matrix every surface already has its own cell, so a request to
  // open another surface only matters when a cell wants to show the tray
  // flyout in place of its window; that is remembered per cell.
  let cellOverride = $state<Record<string, Surface>>({});

  function onsurface(p: Platform, s: Surface, from?: Surface) {
    if (focus) focus = { platform: p, surface: s };
    else if (from) {
      if (s === 'menubar') cellOverride[`${p}/${from}`] = s;
      else delete cellOverride[`${p}/${from}`];
    }
  }
</script>

<div class="gallery">
  <header class="bar">
    <a class="brand" href="#/matrix" onclick={() => (focus = null)}><Logo size={20} /><strong>Glaze</strong> <span>platform mocks</span></a>

    <nav class="views">
      <button class:on={!focus} onclick={() => (focus = null)}>All platforms</button>
      {#each platforms as p (p)}
        <button class:on={focus?.platform === p} onclick={() => (focus = { platform: p, surface: focus && surfacesOf(p).includes(focus.surface) ? focus.surface : 'menubar' })}>{platformNames[p]}</button>
      {/each}
    </nav>

    <div class="controls">
      <label>
        <span>Scenario</span>
        <select value={store.scenario} onchange={(e) => loadScenario(e.currentTarget.value as ScenarioId)}>
          {#each Object.entries(scenarios) as [id, s] (id)}<option value={id}>{s.label}</option>{/each}
        </select>
      </label>
      <label>
        <span>Destination</span>
        <select value={store.destination.kind} onchange={(e) => store.setDestination(e.currentTarget.value as DestinationKind)}>
          <option value="backblaze">Backblaze</option>
          <option value="glaze">Home server</option>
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
      {#each matrixRows as s (s)}
        {#each platforms as p (p)}
          {@const shown = cellOverride[`${p}/${s}`] ?? s}
          {#if !surfacesOf(p).includes(s)}<div></div>{:else}
          <figure class="cell" class:ios={p === 'ios'}>
            <button class="label" onclick={() => (focus = { platform: p, surface: s })} title="Open full size">
              <b class="plat">{platformNames[p]} ·</b> {surfaceLabel[p][s]} <span>↗</span>
            </button>
            <div class="stage">
              <Frame width={mockSize(p).w} height={mockSize(p).h}>
                <Mock platform={p} surface={shown} {dark} page={pages[p]} onpage={setPage(p)} pane={panes[p]} onpane={setPane(p)} onsurface={(next) => onsurface(p, next, s)} />
              </Frame>
            </div>
          </figure>
          {/if}
        {/each}
      {/each}
    </div>
  {:else}
    {@const p = focus.platform}
    <div class="focus">
      <div class="focus-stage">
        {#key p}
          <Frame width={mockSize(p).w} height={mockSize(p).h}>
            <Mock platform={p} surface={focus.surface} {dark} page={pages[p]} onpage={setPage(p)} pane={panes[p]} onpane={setPane(p)} onsurface={(next) => onsurface(p, next)} />
          </Frame>
        {/key}
      </div>
      <aside class="side">
        <div class="gallery-tabs">
          {#each surfacesOf(p) as s (s)}
            <button class:on={focus.surface === s} onclick={() => (focus = { platform: p, surface: s })}>{surfaceLabel[p][s]}</button>
          {/each}
        </div>
        <h3>Design notes</h3>
        <ul>{#each notes[p][focus.surface] as n, i (i)}<li>{n}</li>{/each}</ul>
      </aside>
    </div>
  {/if}
</div>
