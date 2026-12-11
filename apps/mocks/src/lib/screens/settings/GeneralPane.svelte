<script lang="ts">
  import { Group, Row, Segmented, Toggle } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { terms, usePlatform } from '../../model/platform';
  import PaneHeader from './PaneHeader.svelte';
  import IconColorGroup from './IconColorGroup.svelte';

  const p = usePlatform();
  /** A grouped Form on macOS has no icons beside its controls; Windows settings cards do. */
  const icon = (name: string) => (p === 'macos' ? undefined : name);
  const s = store.settings;
</script>

<PaneHeader title="General" subtitle="When Glaze runs and when it tells you something." />

<Group title="Startup">
  <Row title={p === 'windows' ? 'Start Glaze when I sign in' : 'Open at login'} subtitle="Backups only run while Glaze is running." icon={icon('power')}>
    {#snippet trailing()}<Toggle checked={s.launchAtLogin} onchange={(v) => (s.launchAtLogin = v)} />{/snippet}
  </Row>
  <Row title="Show in {terms[p].tray}" subtitle="Status at a glance, without opening a window." icon={icon('info')}>
    {#snippet trailing()}<Toggle checked={true} />{/snippet}
  </Row>
</Group>

<!-- On macOS each backup has its own schedule, in the Backups tab. -->
{#if p !== 'macos'}
<Group title="Schedule" footer={s.schedule === 'continuous' ? 'Glaze watches for changes and uploads them within a few minutes. It costs almost nothing while idle.' : s.schedule === 'daily' ? 'One run a day. Changes made in between are at risk until then.' : 'Nothing is backed up until you choose Back up now.'}>
  <Row title="Back up" icon={icon('clock')}>
    {#snippet trailing()}
      <Segmented value={s.schedule} onchange={(v) => (s.schedule = v)} options={[
        { value: 'continuous', label: 'Continuously' }, { value: 'daily', label: 'Once a day' }, { value: 'manual', label: 'Manually' },
      ]} />
    {/snippet}
  </Row>
</Group>
{/if}

<Group title="Notifications">
  <Row title="When something needs my attention" subtitle="Permissions, drives about to age out, unreadable files." icon={icon('bell')}>
    {#snippet trailing()}<Toggle checked={s.notifyOnIssues} onchange={(v) => (s.notifyOnIssues = v)} />{/snippet}
  </Row>
  <Row title="If a backup hasn’t finished in 3 days" icon={icon('calendar')}>
    {#snippet trailing()}<Toggle checked={s.notifyStale} onchange={(v) => (s.notifyStale = v)} />{/snippet}
  </Row>
  <Row title="Every time a backup finishes" icon={icon('check-circle')}>
    {#snippet trailing()}<Toggle checked={s.notifyOnComplete} onchange={(v) => (s.notifyOnComplete = v)} />{/snippet}
  </Row>
</Group>

<IconColorGroup />
