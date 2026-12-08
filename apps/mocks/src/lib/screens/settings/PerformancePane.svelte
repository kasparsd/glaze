<script lang="ts">
  import { Choice, Group, Row, Select, Sparkline, Toggle } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { usePlatform } from '../../model/platform';
  import PaneHeader from './PaneHeader.svelte';

  const p = usePlatform();
  const s = store.settings;
  const cpu = $derived(store.engine.cpu);
  const avg = $derived(cpu.reduce((a, b) => a + b, 0) / cpu.length);
  const blurb = { gentle: 'Uses one core at low priority. Best for laptops and video calls.', balanced: 'Uses up to half your cores at background priority. Recommended.', fast: 'Uses every core. Good for the first backup on a desktop.' };
  const limit = $derived(s.bandwidthLimit === null ? 'none' : String(s.bandwidthLimit));
</script>

<PaneHeader title="Performance" subtitle="Glaze only reads files that changed, so it stays out of your way. Tune how hard it works when it does." />

<Group title="Right now">
  <div class="live">
    <div>
      <strong>{avg.toFixed(1)}%</strong>
      <span>average CPU · {store.engine.phase === 'uploading' ? 'uploading' : 'idle, watching for changes'}</span>
    </div>
    <Sparkline values={cpu} max={25} width={220} height={40} />
  </div>
</Group>

<Group title="Speed" footer={blurb[s.performance]}>
  <Row title="When uploading" icon="gauge">
    {#snippet trailing()}
      <Choice value={s.performance} onchange={(v) => (s.performance = v)} options={[
        { value: 'gentle', label: 'Gentle' }, { value: 'balanced', label: 'Balanced' }, { value: 'fast', label: 'Fast' },
      ]} />
    {/snippet}
  </Row>
  <Row title="Limit upload speed" icon="upload">
    {#snippet trailing()}
      <Select value={limit} onchange={(v) => (s.bandwidthLimit = v === 'none' ? null : Number(v))} options={[
        { value: 'none', label: 'No limit' }, { value: '5', label: '5 Mbit/s' }, { value: '20', label: '20 Mbit/s' }, { value: '50', label: '50 Mbit/s' },
      ]} />
    {/snippet}
  </Row>
</Group>

<Group title="Pause automatically">
    <Row title={p === 'windows' ? 'When Energy saver is on' : p === 'linux' ? 'On battery or in Power Saver' : 'On battery power'} subtitle="Resumes when you plug in." icon="battery">
      {#snippet trailing()}<Toggle checked={s.pauseOnBattery} onchange={(v) => (s.pauseOnBattery = v)} />{/snippet}
    </Row>
  <Row title={p === 'macos' ? 'On Low Data Mode networks' : 'On metered connections'} subtitle="Phone hotspots and capped plans." icon="wifi">
    {#snippet trailing()}<Toggle checked={s.pauseOnMetered} onchange={(v) => (s.pauseOnMetered = v)} />{/snippet}
  </Row>
</Group>

<style>
  .live { display: flex; align-items: center; justify-content: space-between; gap: 16px; padding: 14px 16px; }
  .live div { display: flex; flex-direction: column; }
  .live strong { font-size: 26px; font-weight: 600; font-variant-numeric: tabular-nums; }
  .live span { color: var(--text-2); font-size: var(--fs-small); }
  :global(.p-windows) .live { background: var(--bg-group); border-radius: var(--r-md); box-shadow: 0 0 0 1px var(--border); }
</style>
