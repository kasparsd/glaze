<script lang="ts">
  /**
   * The menu bar / tray / indicator panel. Its job, in order:
   *  1. Answer "am I protected?" in one glance.
   *  2. Offer the one action that state calls for.
   *  3. Get out of the way: everything else lives in Settings.
   */
  import { Button, Icon, ProgressBar, Sparkline, StatusMark } from '../ui';
  import { store } from '../model/store.svelte';
  import { status } from '../model/status';
  import { homePath, terms, usePlatform } from '../model/platform';
  import * as f from '../model/format';
  import { HOUR } from '../model/fixtures';
  import type { Target } from './settings/panes';

  let { onopen }: { onopen?: (t: Target) => void } = $props();

  const p = usePlatform();
  const t = terms[p];
  const s = $derived(status(p));
  const issues = $derived(store.issuesOn(p));
  const run = $derived(store.engine.run);
  const cpu = $derived(store.engine.cpu.at(-1) ?? 0);
  const ready = $derived(store.readyRestores);
</script>

<div class="menu">
  <header class="tone-{s.tone}">
    <StatusMark status={s} size={p === 'windows' ? 44 : 38} />
    <div class="head">
      <strong>{s.headline}</strong>
      <span>{s.detail}</span>
    </div>
  </header>

  {#if run && store.engine.phase === 'uploading'}
    <div class="run">
      <ProgressBar value={s.progress} />
      <div class="meta">
        <span class="file" title={homePath(p, run.current)}>{run.current.at(-1)}</span>
        <span>{f.rate(run.rate)}</span>
      </div>
    </div>
  {/if}

  {#if issues.length}
    <ul class="issues">
      {#each issues.slice(0, 2) as i (i.id)}
        <li class="tone-{i.severity === 'error' ? 'error' : 'warn'}">
          <Icon name={i.severity === 'error' ? 'alert-circle' : 'alert-triangle'} size={14} />
          <span>{i.title}</span>
        </li>
      {/each}
      {#if issues.length > 2}<li class="more">and {issues.length - 2} more</li>{/if}
    </ul>
  {/if}

  {#if store.signedIn && store.destination.restore === 'unavailable'}
    <p class="note"><Icon name="info" size={14} /><span>Restores from {store.destination.name} aren’t available yet.</span></p>
  {/if}

  {#if ready}
    <button class="ready" onclick={() => onopen?.('restore')}>
      <Icon name="download" size={14} />
      <span>{ready === 1 ? 'A restore is' : `${ready} restores are`} ready to download</span>
      <Icon name="chevron-right" size={12} />
    </button>
  {/if}

  <div class="actions">
    {#if !store.signedIn}
      <Button variant="primary" full onclick={() => onopen?.('account')}>Sign in…</Button>
    {:else if store.engine.phase === 'paused'}
      <Button variant="primary" icon="play" full onclick={() => store.resume()}>Resume backup</Button>
    {:else if store.engine.phase === 'offline'}
      <Button icon="refresh" full onclick={() => store.goOnline()}>Try again</Button>
    {:else if issues.length}
      <Button variant="primary" full onclick={() => onopen?.('overview')}>Review issues</Button>
      <Button icon="pause" onclick={() => store.pause('user', HOUR)}>Pause</Button>
    {:else if store.engine.phase === 'uploading'}
      <Button icon="pause" full onclick={() => store.pause('user', HOUR)}>Pause for 1 hour</Button>
    {:else}
      <Button variant="primary" icon="upload" full onclick={() => store.backUpNow()}>Back up now</Button>
    {/if}
  </div>

  {#if store.signedIn}
    <div class="stats">
      <div><strong>{f.bytes(store.bytesOn(p))}</strong><span>protected</span></div>
      <div><strong>{f.count(store.filesOn(p))}</strong><span>files</span></div>
      <div class="cpu" title="Glaze engine CPU use, last 40 seconds">
        <Sparkline values={store.engine.cpu} max={25} width={64} height={20} />
        <span>{cpu.toFixed(1)}% CPU</span>
      </div>
    </div>
  {/if}

  <nav>
    <button onclick={() => onopen?.('overview')}><Icon name="shield-check" size={15} />Open Glaze</button>
    <button onclick={() => onopen?.('restore')}><Icon name="history" size={15} />Restore files…</button>
    <button onclick={() => onopen?.('general')}><Icon name="settings" size={15} />{t.settings}</button>
    <hr />
    <button class="quiet"><Icon name="power" size={15} />{t.quit}</button>
  </nav>
</div>

<style>
  .menu { display: flex; flex-direction: column; gap: 12px; padding: 14px; }
  header { display: flex; align-items: center; gap: 12px; }
  .head { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .head strong { font-size: calc(var(--fs) + 2px); font-weight: 600; }
  .head span { color: var(--text-2); font-size: var(--fs-small); }
  .run { display: flex; flex-direction: column; gap: 6px; }
  .meta { display: flex; justify-content: space-between; gap: 8px; font-size: var(--fs-small); color: var(--text-2); }
  .file { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .issues { list-style: none; margin: 0; padding: 8px 10px; display: flex; flex-direction: column; gap: 6px; border-radius: var(--r-sm); background: var(--bg-group); }
  .issues li { display: flex; gap: 8px; align-items: flex-start; font-size: var(--fs-small); }
  .issues li :global(.g-icon) { color: var(--tone); margin-top: 1px; }
  .issues .more { color: var(--text-2); padding-left: 22px; }
  .note { margin: 0; display: flex; gap: 8px; align-items: flex-start; font-size: var(--fs-small); color: var(--text-2); }
  .note :global(.g-icon) { margin-top: 1px; color: var(--warn); }
  .actions { display: flex; gap: 8px; }
  .ready { display: flex; align-items: center; gap: 8px; padding: 8px 10px; border: 0; border-radius: var(--r-sm); background: var(--accent-soft); color: var(--accent); font-size: var(--fs-small); font-weight: 600; text-align: left; cursor: default; }
  .ready span { flex: 1; }
  .stats { display: grid; grid-template-columns: 1fr 1fr 1.3fr; gap: 8px; padding: 10px 0 0; border-top: 1px solid var(--separator); }
  .stats div { display: flex; flex-direction: column; gap: 1px; }
  .stats strong { font-weight: 600; font-variant-numeric: tabular-nums; }
  .stats span { font-size: var(--fs-small); color: var(--text-2); }
  .cpu { align-items: flex-end; }
  nav { display: flex; flex-direction: column; margin: 0 -8px -6px; padding-top: 6px; border-top: 1px solid var(--separator); }
  nav button { display: flex; align-items: center; gap: 10px; padding: 6px 8px; border: 0; background: none; border-radius: var(--r-sm); text-align: left; cursor: default; }
  nav button :global(.g-icon) { color: var(--text-2); }
  nav button:hover { background: var(--accent); color: var(--accent-text); }
  nav button:hover :global(.g-icon) { color: inherit; }
  nav hr { border: 0; border-top: 1px solid var(--separator); margin: 4px 8px; }

  :global(.p-windows) .menu { padding: 16px; gap: 14px; }
  :global(.p-windows) nav button:hover { background: var(--bg-hover); color: var(--text); }
  :global(.p-windows) nav button { padding: 9px 10px; }
  :global(.p-linux) nav button { padding: 8px 10px; }
  :global(.p-linux) nav button:hover { background: var(--bg-hover); color: var(--text); }
  :global(.p-linux) nav button:hover :global(.g-icon) { color: var(--text-2); }
</style>
