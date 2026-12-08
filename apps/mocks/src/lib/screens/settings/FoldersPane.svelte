<script lang="ts">
  import { Badge, Button, Callout, Group, Row, Toggle } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { sourcePath, usePlatform } from '../../model/platform';
  import * as f from '../../model/format';
  import PaneHeader from './PaneHeader.svelte';

  let { onopen }: { onopen?: (pane: string) => void } = $props();
  const p = usePlatform();
  const disconnected = $derived(store.sources.filter((s) => s.included && !s.connected));
</script>

<PaneHeader title="Folders & Drives" subtitle="Glaze backs up everything on these, minus your exclusions. You don’t have to pick folders one by one." />

{#each disconnected as d (d.id)}
  <Callout tone="warn" title="{d.label} hasn’t been connected for {f.ago(d.lastSeen, store.now).replace(' ago', '')}">
    Backups of drives disconnected for 30 days are deleted. Plug it in to keep {f.bytes(d.bytes)} safe.
  </Callout>
{/each}

<Group title="Backing up" footer="{f.bytes(store.protectedBytes)} in {f.count(store.protectedFiles)} files.">
  {#snippet trailing()}<Button small icon="plus" variant="plain">Add drive…</Button>{/snippet}
  {#each store.sources as s (s.id)}
    <Row title={s.label} subtitle="{sourcePath(p, s)} · {f.bytes(s.bytes)}" icon={s.kind === 'home' ? 'home' : 'hard-drive'} iconTone={s.included ? 'busy' : undefined}>
      {#snippet trailing()}
        {#if !s.connected}<Badge tone="warn">Disconnected</Badge>{/if}
        {#if s.kind === 'home'}<Badge tone="ok">Always</Badge>{:else}<Toggle checked={s.included} onchange={() => store.toggleSource(s.id)} label="Back up {s.label}" />{/if}
      {/snippet}
    </Row>
  {/each}
</Group>

<Group title="Skipped automatically" footer="System files, apps and caches can be reinstalled, so backing them up would only slow things down.">
  <Row title="Exclusions" subtitle="{store.rules.filter((r) => r.enabled).length} rules keep {f.bytes(store.excludedBytes)} out of your backup." icon="eye-off" chevron onclick={() => onopen?.('exclusions')} />
</Group>
