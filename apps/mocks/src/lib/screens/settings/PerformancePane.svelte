<script lang="ts">
  import { Group, Row, Segmented, Select, Sparkline, Toggle } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { usePlatform } from '../../model/platform';
  import PaneHeader from './PaneHeader.svelte';

  const p = usePlatform();
  /** A grouped Form on macOS has no icons beside its controls; Windows settings cards do. */
  const icon = (name: string) => (p === 'macos' ? undefined : name);
  const s = store.settings;
  const cpu = $derived(store.engine.cpu);
  const avg = $derived(cpu.reduce((a, b) => a + b, 0) / cpu.length);
  const blurb = { gentle: 'Uses one core at low priority. Best for laptops and video calls.', balanced: 'Uses up to half your cores at background priority. Recommended.', fast: 'Uses every core. Good for the first backup on a desktop.' };
  const limit = $derived(s.bandwidthLimit === null ? 'none' : String(s.bandwidthLimit));
</script>

<PaneHeader title="Performance" subtitle="Glaze only reads files that changed, so it stays out of your way. Tune how hard it works when it does." />

<Group title="Right now">
  {#if p === 'windows'}
    <!-- A SettingsCard: the CPU figure at its right, with the sparkline (Future, purely informational). -->
    <Row title="Average CPU" subtitle={store.engine.phase === 'uploading' ? 'Uploading' : 'Idle, watching for changes'} icon="pulse">
      {#snippet trailing()}
        <Sparkline values={cpu} max={25} width={140} height={32} />
        <strong class="cpu">{avg.toFixed(1)}%</strong>
      {/snippet}
    </Row>
  {:else}
  <div class="live">
    <div>
      <strong>{avg.toFixed(1)}%</strong>
      <span>average CPU · {store.engine.phase === 'uploading' ? 'uploading' : 'idle, watching for changes'}</span>
    </div>
    <Sparkline values={cpu} max={25} width={220} height={40} />
  </div>
  {/if}
</Group>

<Group title="Speed" footer={p === 'windows' ? undefined : blurb[s.performance]}>
  <Row title="When uploading" subtitle={p === 'windows' ? blurb[s.performance] : undefined} icon={icon('gauge')}>
    {#snippet trailing()}
      {#if p === 'windows'}
        <Select value={s.performance} onchange={(v) => (s.performance = v)} options={[
          { value: 'gentle', label: 'Gentle' }, { value: 'balanced', label: 'Balanced' }, { value: 'fast', label: 'Fast' },
        ]} />
      {:else}
        <Segmented value={s.performance} onchange={(v) => (s.performance = v)} options={[
          { value: 'gentle', label: 'Gentle' }, { value: 'balanced', label: 'Balanced' }, { value: 'fast', label: 'Fast' },
        ]} />
      {/if}
    {/snippet}
  </Row>
  <Row title="Limit upload speed" icon={icon('upload')}>
    {#snippet trailing()}
      <Select value={limit} onchange={(v) => (s.bandwidthLimit = v === 'none' ? null : Number(v))} options={[
        { value: 'none', label: 'No limit' }, { value: '5', label: '5 Mbit/s' }, { value: '20', label: '20 Mbit/s' }, { value: '50', label: '50 Mbit/s' },
      ]} />
    {/snippet}
  </Row>
</Group>

<Group title="Pause automatically">
    <Row title="On battery power" subtitle="Resumes when you plug in." icon={icon('battery')}>
      {#snippet trailing()}<Toggle checked={s.pauseOnBattery} onchange={(v) => (s.pauseOnBattery = v)} />{/snippet}
    </Row>
  <Row title={p === 'macos' ? 'On Low Data Mode networks' : 'On metered connections'} subtitle="Phone hotspots and capped plans." icon={icon('wifi')}>
    {#snippet trailing()}<Toggle checked={s.pauseOnMetered} onchange={(v) => (s.pauseOnMetered = v)} />{/snippet}
  </Row>
</Group>

<style>
  .live { display: flex; align-items: center; justify-content: space-between; gap: 16px; padding: 14px 16px; }
  .live div { display: flex; flex-direction: column; }
  .live strong { font-size: 26px; font-weight: 600; font-variant-numeric: tabular-nums; }
  .live span { color: var(--text-2); font-size: var(--fs-small); }
  .cpu { font-size: 20px; font-weight: 600; font-variant-numeric: tabular-nums; color: var(--text); min-width: 56px; text-align: right; }
  :global(.p-windows) .live { background: var(--bg-group); border-radius: var(--r-md); box-shadow: 0 0 0 1px var(--border); }
</style>
