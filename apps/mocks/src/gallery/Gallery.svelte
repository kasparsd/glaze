<script lang="ts">
  import Mock, { mockSize, surfaceLabel, surfacesOf, type Surface } from '../lib/platforms/Mock.svelte';
  import Frame from './Frame.svelte';
  import Icons from './Icons.svelte';
  import AccessLab from './AccessLab.svelte';
  import { Logo } from '../lib/ui';
  import Showcase, { showcaseSize } from '../lib/platforms/Showcase.svelte';
  import { availabilityLabel, availabilityShort, notes, platformAvailability } from './notes';
  import { setup, setupJumps } from '../lib/model/setup.svelte';
  import { scenarioInfo, scenarios, store, type ScenarioId } from '../lib/model/store.svelte';
  import { isLicenseScenario } from '../lib/model/license.svelte';
  import { updateStates, winUpdates } from '../lib/model/updates.svelte';
  import { platformNames } from '../lib/model/platform';
  import { status } from '../lib/model/status';
  import type { PaneId } from '../lib/screens/settings/panes';
  import type { Platform } from '../lib/model/types';

  const platforms: Platform[] = ['macos', 'windows', 'linux', 'ios'];
  const surfaces: Surface[] = ['menubar', 'setup', 'settings', 'restore'];
  const implemented = Object.entries(scenarioInfo).filter(([, s]) => !s.future && !s.pending);
  const future = Object.entries(scenarioInfo).filter(([, s]) => s.future);
  const pending = Object.entries(scenarioInfo).filter(([, s]) => s.pending);

  // ── URL state: #/matrix?scenario=…&theme=… or #/macos/settings?… ──────────
  function parse() {
    const [path, q = ''] = location.hash.replace(/^#\/?/, '').split('?');
    const [a, b] = path.split('/');
    const params = new URLSearchParams(q);
    return {
      showcase: a === 'showcase',
      icons: a === 'icons',
      access: a === 'access',
      focus: platforms.includes(a as Platform) ? { platform: a as Platform, surface: (surfaces.includes(b as Surface) || b === 'menu' ? b : 'menubar') as Surface } : null,
      scenario: (params.get('scenario') ?? 'backed-up') as ScenarioId,
      dark: params.get('theme') === 'dark',
      step: params.get('step'),
      updates: params.get('updates'),
    };
  }
  const initial = parse();
  let focus = $state(initial.focus);
  let showcase = $state(initial.showcase && !initial.focus);
  let icons = $state(initial.icons);
  let accessLab = $state(initial.access);
  const desktopPlatforms = ['macos', 'windows', 'linux'] as const;
  let dark = $state(initial.dark);
  store.load(initial.scenario in scenarios ? initial.scenario : 'backed-up');
  if (initial.step && setupJumps.some((j) => j.id === initial.step)) setup.jump(initial.step);
  // Windows' Settings › Updates states (`&updates=important`), the fixtures of the app's `--update <name>`.
  const startUpdates = initial.updates && (updateStates as readonly string[]).includes(initial.updates) ? initial.updates : 'available';
  let updatesState = $state(startUpdates);
  winUpdates.load(startUpdates);

  $effect(() => {
    const step = setup.jumpId === 'welcome' ? '' : `&step=${setup.jumpId}`;
    const q = `?scenario=${store.scenario}${dark ? '&theme=dark' : ''}${step}`;
    const path = focus ? `${focus.platform}/${focus.surface}` : accessLab ? 'access' : icons ? 'icons' : showcase ? 'showcase' : 'matrix';
    history.replaceState(null, '', `#/${path}${q}`);
  });

  // Pasted or edited links (hash changes) re-apply the URL state.
  $effect(() => {
    const onhash = () => {
      const next = parse();
      focus = next.focus;
      showcase = next.showcase && !next.focus;
      icons = next.icons;
      accessLab = next.access;
      dark = next.dark;
      if (next.scenario !== store.scenario && next.scenario in scenarios) store.load(next.scenario);
      if (next.step && next.step !== setup.jumpId && setupJumps.some((j) => j.id === next.step)) setup.jump(next.step);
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
  // Not set up, Settings opens where the person can act: the empty Backups page.
  $effect(() => {
    const pane: PaneId = store.scenario === 'not-set-up' ? 'backups' : 'general';
    for (const p of platforms) panes[p] = pane;
    // With several backups, macOS Settings opens on the tab that is about them.
    if (store.scenario === 'multiple') panes.macos = 'backups';
    // The license scenarios open on Settings › License (macOS and Windows; the others have none yet).
    if (isLicenseScenario(store.scenario)) panes.macos = panes.windows = 'license';
  });
  let surfaceOverride = $state<Partial<Record<Platform, Surface>>>({});

  function onsurface(p: Platform, s: Surface) {
    if (focus) focus = { platform: p, surface: s };
    else surfaceOverride[p] = s;
  }
</script>

<div class="gallery">
  <header class="bar">
    <a class="brand" href="#/matrix" onclick={() => { focus = null; showcase = false; icons = false; accessLab = false; }}><Logo size={20} /><strong>Glaze</strong> <span>platform mocks</span></a>

    <nav class="views">
      <button class:on={!focus && !showcase && !icons && !accessLab} onclick={() => { focus = null; showcase = false; icons = false; accessLab = false; }}>All platforms</button>
      <button class:on={!focus && showcase && !accessLab} onclick={() => { focus = null; showcase = true; icons = false; accessLab = false; }}>Showcase</button>
      <button class:on={!focus && icons && !accessLab} onclick={() => { focus = null; showcase = false; icons = true; accessLab = false; }}>Icons</button>
      <button class:on={!focus && accessLab} onclick={() => { focus = null; showcase = false; icons = false; accessLab = true; }}>Full Disk Access</button>
      {#each platforms as p (p)}
        <button class:on={focus?.platform === p} onclick={() => { showcase = false; icons = false; accessLab = false; focus = { platform: p, surface: focus?.surface ?? 'menubar' }; }}>{platformNames[p]}</button>
      {/each}
    </nav>

    <div class="controls">
      <label>
        <span>Scenario</span>
        <select value={store.scenario} onchange={(e) => store.load(e.currentTarget.value as ScenarioId)}>
          <optgroup label="Implemented in the macOS app">
            {#each implemented as [id, s] (id)}<option value={id}>{s.label}</option>{/each}
          </optgroup>
          <optgroup label="Future (design only)">
            {#each future as [id, s] (id)}<option value={id}>{s.label} (Future)</option>{/each}
          </optgroup>
          <optgroup label="Not built yet (supporter license)">
            {#each pending as [id, s] (id)}<option value={id}>{s.label} (Not built yet)</option>{/each}
          </optgroup>
        </select>
      </label>
      <label>
        <span>Setup step</span>
        <select value={setup.jumpId} onchange={(e) => { setup.jump(e.currentTarget.value); if (focus?.platform === 'macos' || focus?.platform === 'windows') focus = { platform: focus.platform, surface: 'setup' }; }}>
          {#each setupJumps as j (j.id)}<option value={j.id}>{j.label}</option>{/each}
        </select>
      </label>
      {#if focus?.platform === 'windows'}
        <label>
          <span>Updates state</span>
          <select value={updatesState} onchange={(e) => { updatesState = e.currentTarget.value; winUpdates.load(updatesState); if (focus) panes.windows = 'updates'; }}>
            {#each updateStates as u (u)}<option value={u}>{u}</option>{/each}
          </select>
        </label>
      {/if}
      <button class="theme" onclick={() => (dark = !dark)}>{dark ? '☾ Dark' : '☀︎ Light'}</button>
    </div>
  </header>

  {#if accessLab}
    <p class="blurb"><strong>Full Disk Access lab.</strong> <span class="tag implemented">Implemented</span> option D, <span class="tag future">Future</span> the others. Ways to guide someone through granting Full Disk Access, tried on one simulated Mac: Glaze’s step on the left, System Settings on the right. Switch the option and the macOS version; everything is clickable. Findings: docs/notes/2026-12-12-full-disk-access-onboarding.md.</p>
  {:else}
  <p class="blurb">
    <strong>{scenarios[store.scenario].label}.</strong>
    {#if scenarioInfo[store.scenario].future}<span class="tag future">Future</span>{/if}
    {#if scenarioInfo[store.scenario].pending}<span class="tag pending">Not built yet</span>{/if}
    {scenarios[store.scenario].blurb}
    <span class="hint">Everything is clickable. The mocks follow the implementation (apps/glaze-macos); <span class="tag implemented">Implemented</span> <span class="tag future">Future</span> <span class="tag pending">Not implemented yet</span> say where each one stands.</span>
  </p>
  {/if}

  {#if !focus && accessLab}
    <AccessLab {dark} />
  {:else if !focus && icons}
    <Icons />
  {:else if !focus && showcase}
    <div class="showcase">
      {#each desktopPlatforms as p (p)}
        <figure class="show" data-platform={p}>
          <figcaption>
            <strong>{platformNames[p]}</strong>
            <span class="tag {platformAvailability[p] === 'implemented' ? 'implemented' : 'pending'}">{availabilityShort[platformAvailability[p]]}</span>
            <span class="what">{p === 'macos'
              ? 'Menu bar extra (Implemented), Restore Files window (Implemented) and Settings window (Implemented: backups, folders, recovery key, Remove Backup; General, Performance and Activity are Future).'
              : p === 'windows' ? 'Tray flyout and Settings window, following the WinUI scaffold. No engine behind it yet.' : 'Top bar indicator and Preferences window. No native app yet.'}</span>
          </figcaption>
          <div class="show-stage" style:aspect-ratio="{showcaseSize.w} / {showcaseSize.h}">
            <Frame width={showcaseSize.w} height={showcaseSize.h}><Showcase platform={p} {dark} /></Frame>
          </div>
        </figure>
      {/each}
    </div>
  {:else if !focus}
    <div class="matrix">
      {#each platforms as p (p)}
        {@const st = status(p)}
        <div class="col-head">
          <strong>{platformNames[p]}</strong>
          <span class="dot tone-{st.tone}"></span>
          <span class="tag {platformAvailability[p] === 'implemented' ? 'implemented' : 'pending'}">{availabilityShort[platformAvailability[p]]}</span>
        </div>
      {/each}
      {#each surfaces as s (s)}
        {#each platforms as p (p)}
          {@const shown = surfaceOverride[p] && s === 'settings' ? 'settings' : s}
          {#if surfacesOf(p).includes(s)}
            {@const n = notes[p][s]}
            <figure class="cell" class:ios={p === 'ios'}>
              <button class="label" onclick={() => (focus = { platform: p, surface: s })} title="Open full size">
                {surfaceLabel[p][s]} <span>↗</span>
                {#if n}<span class="tag {n.availability === 'not-implemented' ? 'pending' : n.availability}">{availabilityShort[n.availability]}</span>{/if}
              </button>
              <div class="stage">
                <Frame width={mockSize(p).w} height={mockSize(p).h}>
                  <Mock platform={p} surface={shown} {dark} pane={panes[p]} onpane={setPane(p)} onsurface={(next) => onsurface(p, next)} />
                </Frame>
              </div>
            </figure>
          {:else if s === 'setup' && p !== 'ios'}
            <div class="cell none"><span>Setup is a dialog over Settings: try Add backup there.</span></div>
          {:else if s === 'setup'}
            <div class="cell none"><span>Sign-in is embedded in the companion app.</span></div>
          {:else if s === 'restore'}
            <div class="cell none"><span>The restore browser is macOS only for now.</span></div>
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
            <Mock platform={p} surface={focus.surface} {dark} pane={panes[p]} onpane={setPane(p)} onsurface={(next) => onsurface(p, next)} />
          </Frame>
        {/key}
      </div>
      <aside class="side">
        <div class="tabs">
          {#each surfacesOf(p) as s (s)}
            {@const n = notes[p][s]}
            <button class:on={focus.surface === s} onclick={() => (focus = { platform: p, surface: s })}>
              {surfaceLabel[p][s]}
              {#if n && n.availability !== 'implemented'}<span class="tag {n.availability === 'not-implemented' ? 'pending' : n.availability}">{availabilityShort[n.availability]}</span>{/if}
            </button>
          {/each}
        </div>
        {#each [notes[p][focus.surface]] as cur (focus.surface)}
         {#if cur}
          <div class="status {cur.availability}">
            <span class="tag {cur.availability === 'not-implemented' ? 'pending' : cur.availability}">{availabilityLabel[cur.availability]}</span>
            <p>{cur.summary}</p>
          </div>
          <h3>Design notes</h3>
          <ul>{#each cur.notes as n, i (i)}<li>{n}</li>{/each}</ul>
         {/if}
        {/each}
      </aside>
    </div>
  {/if}
</div>
