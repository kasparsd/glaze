<script lang="ts">
  import { Badge, Button, Callout, Group, Row, TextField, Toggle } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { homePath, label, rulePattern, usePlatform } from '../../model/platform';
  import * as f from '../../model/format';
  import PaneHeader from './PaneHeader.svelte';

  const p = usePlatform();
  // "Why isn't this file backed up?" is the question people actually have.
  let probe = $state('');
  const verdict = $derived.by(() => {
    const q = probe.trim().toLowerCase();
    if (!q) return null;
    if (q.includes('node_modules')) return { ok: false, why: 'Matches “node_modules folders”.' };
    if (q.includes('/library/caches') || q.includes('\\appdata\\local\\temp') || q.includes('.cache')) return { ok: false, why: 'Matches “App caches”.' };
    if (/\.(vmdk|vdi|qcow2)$/.test(q)) return { ok: false, why: 'Matches “Virtual machine disks”.' };
    if (q.endsWith('.tmp')) return { ok: false, why: 'Matches “Temporary files”.' };
    if (/\.(iso|dmg)$/.test(q) && store.rules.find((r) => r.id === 'r-iso')?.enabled) return { ok: false, why: 'Matches “Disk images”.' };
    return { ok: true, why: 'Included. Last backed up 2 min ago.' };
  });
</script>

<PaneHeader title="Exclusions" subtitle="Files matching these rules are never uploaded. Fewer exclusions means more protection." />

<Group title="Is this file backed up?">
  <div class="probe">
    <TextField icon="search" placeholder={homePath(p, ['Projects', 'app', 'node_modules', 'react', 'index.js'])} bind:value={probe} />
    {#if verdict}
      <Callout tone={verdict.ok ? 'ok' : 'warn'} title={verdict.ok ? 'Backed up' : 'Not backed up'}>{verdict.why}</Callout>
    {/if}
  </div>
</Group>

<Group title="Rules" footer="Built-in rules skip things that can be re-downloaded or rebuilt. You can turn any of them off.">
  {#snippet trailing()}<Button small icon="plus" variant="plain">{label(p, 'Add rule…')}</Button>{/snippet}
  {#each store.rules as r (r.id)}
    <Row title={r.label} subtitle="{rulePattern(p, r.pattern)} · saves {f.bytes(r.bytes)}">
      {#snippet trailing()}
        {#if !r.builtin}<Badge>Custom</Badge>{/if}
        <Toggle checked={r.enabled} onchange={() => store.toggleRule(r.id)} label="Exclude {r.label}" />
      {/snippet}
    </Row>
  {/each}
</Group>

<style>
  .probe { display: flex; flex-direction: column; gap: 10px; padding: 12px; }
  :global(.p-windows) .probe { background: var(--bg-group); border-radius: var(--r-md); box-shadow: 0 0 0 1px var(--border); padding: 16px; }
</style>
