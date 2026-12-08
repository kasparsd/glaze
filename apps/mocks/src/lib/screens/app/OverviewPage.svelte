<script lang="ts">
  /**
   * The main window's home: "am I protected?" first, then the one action the
   * state calls for, anything that needs the person, and quiet stats.
   */
  import { Button, Callout, Icon, Menu, ProgressBar, Row, StatusMark } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { status } from '../../model/status';
  import { primaryAction, pauseOptions } from '../../model/actions';
  import { homePath, label, usePlatform } from '../../model/platform';
  import * as f from '../../model/format';
  import type { Target } from '../settings/panes';
  import SetupDestination from '../destination/SetupDestination.svelte';

  let { onopen }: { onopen?: (t: Target) => void } = $props();

  const p = usePlatform();
  const s = $derived(status(p));
  const issues = $derived(store.issuesOn(p));
  const run = $derived(store.engine.run);
  // On Overview the issues are already listed, so a button that opens Overview is dropped.
  const primary = $derived.by(() => { const a = primaryAction(p); return a?.open === 'overview' ? null : a; });
  const ready = $derived(store.readyRestores);
  const canPause = $derived(store.signedIn && store.engine.phase !== 'paused' && store.engine.phase !== 'offline');
  let pauseOpen = $state(false);

  function act() {
    primary?.run?.();
    if (primary?.open) onopen?.(primary.open);
  }
</script>

{#if store.health(p) === 'signed-out'}
  <SetupDestination />
{:else}
  <div class="overview">
    <section class="hero tone-{s.tone}">
      <StatusMark status={s} size={72} />
      <div class="text">
        <h2>{s.headline}</h2>
        <p>{s.detail}</p>
      </div>
      <div class="buttons">
        {#if primary}
          <Button variant="primary" icon={primary.icon} onclick={act}>{primary.label}</Button>
        {/if}
        {#if canPause}
          <div class="pause">
            <Button icon="pause" onclick={() => (pauseOpen = !pauseOpen)}>{label(p, 'Pause')}</Button>
            {#if pauseOpen}
              <div class="pop">
                <Menu actions={pauseOptions(p).map((a) => ({ ...a, run: () => { a.run?.(); pauseOpen = false; } }))} icons={false} />
              </div>
            {/if}
          </div>
        {/if}
      </div>
    </section>

    {#if run && store.engine.phase === 'uploading'}
      <section class="run">
        <ProgressBar value={s.progress} />
        <div class="meta">
          <span class="file" title={homePath(p, run.current)}>{run.current.at(-1)}</span>
          <span>{f.rate(run.rate)}</span>
        </div>
      </section>
    {/if}

    {#if issues.length}
      <section class="issues">
        {#each issues as i (i.id)}
          <Callout tone={i.severity === 'error' ? 'error' : i.severity === 'info' ? 'info' : 'warn'} title={i.title} ondismiss={i.severity === 'info' && !i.action ? () => store.resolve(i.id) : undefined}>
            {i.detail}
            {#snippet actions()}
              {#if i.action}<Button small onclick={() => (i.id === 'cert-changed' ? onopen?.('account') : store.resolve(i.id))}>{label(p, i.action!.label)}</Button>{/if}
            {/snippet}
          </Callout>
        {/each}
      </section>
    {/if}

    {#if store.destination.restore === 'unavailable' || !store.keyNoticeDismissed}
      <section class="issues">
        {#if store.destination.restore === 'unavailable'}
          <Callout tone="warn" title="Restores from {store.destination.name} aren’t available yet">
            Your files are being uploaded, but Glaze can’t bring them back from {store.destination.name} yet. Until it can, this backup isn’t fully protected.
            {#snippet actions()}<Button small onclick={() => onopen?.('restore')}>{label(p, 'Learn more')}</Button>{/snippet}
          </Callout>
        {/if}
        {#if !store.keyNoticeDismissed}
          <Callout tone="info" title="Your encryption key is only on this computer" ondismiss={() => (store.keyNoticeDismissed = true)}>
            If you lose this computer, you won’t be able to restore this backup. A recovery key you can save elsewhere is coming.
          </Callout>
        {/if}
      </section>
    {/if}

    {#if ready}
      <Row title="{ready === 1 ? '1 restore is' : `${ready} restores are`} ready" subtitle="Download your files from the Restore page." icon="download" chevron onclick={() => onopen?.('restore')} />
    {/if}

    <section class="stats">
      <div><strong>{f.bytes(store.bytesOn(p))}</strong><span>backed up</span></div>
      <div><strong>{f.count(store.filesOn(p))}</strong><span>files</span></div>
      <div><strong>{f.ago(store.engine.lastCompleted, store.now)}</strong><span>last backup</span></div>
    </section>
  </div>
{/if}

<style>
  .overview { display: flex; flex-direction: column; gap: 18px; }
  .hero { display: flex; align-items: center; gap: 18px; flex-wrap: wrap; padding: 22px; border-radius: var(--r-lg, 12px); background: var(--bg-group); }
  .text { flex: 1; min-width: 200px; display: flex; flex-direction: column; gap: 4px; }
  h2 { margin: 0; font-size: calc(var(--fs) + 7px); font-weight: 600; }
  .text p { margin: 0; color: var(--text-2); }
  .buttons { display: flex; gap: 8px; align-items: center; }
  .pause { position: relative; }
  .pop { position: absolute; right: 0; top: calc(100% + 4px); z-index: 10; }
  .run { display: flex; flex-direction: column; gap: 6px; }
  .meta { display: flex; justify-content: space-between; gap: 8px; font-size: var(--fs-small); color: var(--text-2); }
  .file { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .issues { display: flex; flex-direction: column; gap: 10px; }
  .stats { display: grid; grid-template-columns: repeat(3, 1fr); gap: 12px; padding-top: 14px; border-top: 1px solid var(--separator); }
  .stats div { display: flex; flex-direction: column; gap: 2px; }
  .stats strong { font-weight: 600; font-variant-numeric: tabular-nums; }
  .stats span { font-size: var(--fs-small); color: var(--text-2); }
</style>
