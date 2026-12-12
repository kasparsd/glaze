<script lang="ts">
  import { Expander, Group, Row, Segmented, Select, Toggle } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { terms, usePlatform } from '../../model/platform';
  import PaneHeader from './PaneHeader.svelte';
  import IconColorGroup from './IconColorGroup.svelte';

  const p = usePlatform();
  /** A grouped Form on macOS has no icons beside its controls; Windows settings cards do. */
  const icon = (name: string) => (p === 'macos' ? undefined : name);
  const s = store.settings;
  const scheduleNote = $derived(s.schedule === 'continuous' ? 'Glaze watches for changes and uploads them within a few minutes. It costs almost nothing while idle.' : s.schedule === 'daily' ? 'One run a day. Changes made in between are at risk until then.' : 'Nothing is backed up until you choose Back up now.');
  const scheduleOptions = [
    { value: 'continuous', label: 'Continuously' }, { value: 'daily', label: 'Once a day' }, { value: 'manual', label: 'Manually' },
  ] as const;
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
{#if p === 'windows'}
<!-- WinUI: a ComboBox in a SettingsCard whose description is what the choice means (no group footer). -->
<Group title="Schedule">
  <Row title="Back up" subtitle={scheduleNote} icon={icon('clock')}>
    {#snippet trailing()}<Select value={s.schedule} onchange={(v) => (s.schedule = v)} options={[...scheduleOptions]} />{/snippet}
  </Row>
</Group>
{:else if p !== 'macos'}
<Group title="Schedule" footer={scheduleNote}>
  <Row title="Back up" icon={icon('clock')}>
    {#snippet trailing()}
      <Segmented value={s.schedule} onchange={(v) => (s.schedule = v)} options={[...scheduleOptions]} />
    {/snippet}
  </Row>
</Group>
{/if}

{#if p === 'windows'}
<!-- WinUI SettingsExpander: one card, the three switches inside it. -->
<Expander title="Notifications" subtitle="Choose when Glaze tells you something." icon="bell">
  <Row nested title="When something needs my attention" subtitle="Permissions, drives about to age out, unreadable files.">
    {#snippet trailing()}<Toggle checked={s.notifyOnIssues} onchange={(v) => (s.notifyOnIssues = v)} />{/snippet}
  </Row>
  <Row nested title="If a backup hasn’t finished in 3 days">
    {#snippet trailing()}<Toggle checked={s.notifyStale} onchange={(v) => (s.notifyStale = v)} />{/snippet}
  </Row>
  <Row nested title="Every time a backup finishes">
    {#snippet trailing()}<Toggle checked={s.notifyOnComplete} onchange={(v) => (s.notifyOnComplete = v)} />{/snippet}
  </Row>
</Expander>
{:else}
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
{/if}

<IconColorGroup />
