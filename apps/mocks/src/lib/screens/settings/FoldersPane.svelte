<script lang="ts">
  import type { Target } from './panes';
  import { Badge, Button, Callout, Group, Row, Toggle } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { label, sourceLabel, sourcePath, usePlatform } from '../../model/platform';
  import type { BackupSource } from '../../model/types';
  import * as f from '../../model/format';
  import PaneHeader from './PaneHeader.svelte';

  let { onopen }: { onopen?: (t: Target) => void } = $props();
  const p = usePlatform();
  const sources = $derived(store.sourcesOn(p));
  const local = $derived(sources.filter((s) => s.kind === 'home' || s.kind === 'drive'));
  const apple = $derived(sources.filter((s) => s.kind === 'cloud' || s.kind === 'device-backup'));
  const disconnected = $derived(sources.filter((s) => s.included && !s.connected));

  const icon = (s: BackupSource) =>
    s.kind === 'home' ? 'home' : s.kind === 'drive' ? 'hard-drive' : s.kind === 'device-backup' ? 'smartphone' : s.id === 's-icloud-photos' ? 'image' : 'cloud';
  const where = (s: BackupSource) =>
    s.kind === 'cloud' ? (s.id === 's-onedrive' ? 'C:\\Users\\alex\\OneDrive' : p === 'windows' ? 'via iCloud for Windows' : 'via iCloud') : s.kind === 'device-backup' ? (p === 'windows' ? 'Apple Devices app' : 'Finder') : sourcePath(p, s);
</script>

<PaneHeader title="Folders & Drives" subtitle="Glaze backs up everything on these, minus your exclusions. You don’t have to pick folders one by one." />

{#each disconnected as d (d.id)}
  <Callout tone="warn" title="{d.label} hasn’t been connected for {f.ago(d.lastSeen, store.now).replace(' ago', '')}">
    Backups of drives disconnected for 30 days are deleted. Plug it in to keep {f.bytes(d.bytes)} safe.
  </Callout>
{/each}

<Group title="On this computer" footer="{f.bytes(store.bytesOn(p))} in {f.count(store.filesOn(p))} files across everything below.">
  {#snippet trailing()}<Button small icon="plus" variant="plain">{label(p, 'Add drive…')}</Button>{/snippet}
  {#each local as s (s.id)}
    <Row title={sourceLabel(p, s)} subtitle="{where(s)} · {f.bytes(s.bytes)}" icon={icon(s)} iconTone={s.included ? 'busy' : undefined}>
      {#snippet trailing()}
        {#if !s.connected}<Badge tone="warn">Disconnected</Badge>{/if}
        {#if s.kind === 'home'}<Badge tone="ok">Always</Badge>{:else}<Toggle checked={s.included} onchange={() => store.toggleSource(s.id)} label="Back up {s.label}" />{/if}
      {/snippet}
    </Row>
  {/each}
</Group>

{#if apple.length}
  <Group title={p === 'windows' ? 'Cloud folders and iPhone' : 'iCloud and iPhone'} footer={p === 'macos'
    ? `Most people’s photos only exist in iCloud. These count toward this computer’s backup${store.destination.licencePerBackup ? ', so they need no extra licence' : ''}. iPhone backups need Full Disk Access.`
    : `OneDrive is built in. iCloud needs iCloud for Windows and the Apple Devices app. All count toward this computer’s backup${store.destination.licencePerBackup ? ', so they need no extra licence' : ''}.`}>
    {#each apple as s (s.id)}
      <Row title={sourceLabel(p, s)} subtitle="{where(s)} · {f.bytes(s.bytes)}" icon={icon(s)} iconTone={s.included ? 'busy' : undefined}>
        {#if s.note}<span class="note">{s.note}</span>{/if}
        {#snippet trailing()}<Toggle checked={s.included} onchange={() => store.toggleSource(s.id)} label="Back up {s.label}" />{/snippet}
      </Row>
    {/each}
  </Group>
{/if}

<Group title="Skipped automatically" footer="System files, apps and caches can be reinstalled, so backing them up would only slow things down.">
  <Row title="Exclusions" subtitle="{store.rules.filter((r) => r.enabled).length} rules keep {f.bytes(store.excludedBytes)} out of your backup." icon="eye-off" chevron onclick={() => onopen?.('exclusions')} />
</Group>

<style>
  .note { font-size: var(--fs-small); color: var(--text-2); white-space: normal; line-height: 1.35; margin-top: 2px; }
</style>
