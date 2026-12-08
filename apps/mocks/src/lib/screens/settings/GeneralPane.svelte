<script lang="ts">
  import { Button, Choice, Group, Row, Toggle } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { usePlatform } from '../../model/platform';
  import PaneHeader from './PaneHeader.svelte';

  const p = usePlatform();
  const s = store.settings;
  // These are owned by the OS; the switch mirrors its state and links there.
  const startupTitle = { macos: 'Open at login', windows: 'Start Glaze when I sign in', linux: 'Run in the background', ios: '' };
  const startupFooter = {
    macos: 'Also listed in System Settings › General › Login Items, where you can turn it off.',
    windows: 'Also listed in Settings › Apps › Startup, where you can turn it off.',
    linux: 'Starts at login and keeps backing up after the window closes. Allowed in Settings › Apps › Glaze.',
    ios: '',
  };
</script>

<PaneHeader title="General" subtitle="When Glaze runs and when it tells you something." />

<Group title="Startup" footer={startupFooter[p]}>
  <Row title={startupTitle[p]} subtitle="Backups only run while Glaze is running." icon="power">
    {#snippet trailing()}<Toggle checked={s.launchAtLogin} onchange={(v) => (s.launchAtLogin = v)} />{/snippet}
  </Row>
  {#if p === 'windows'}
    <Row title="Keep Glaze visible in the system tray" subtitle="Windows hides new tray icons. Turn Glaze on under Other system tray icons." icon="info" chevron onclick={() => {}} />
  {:else if p === 'macos'}
    <Row title="Menu bar icon" subtitle="Hidden it in System Settings › Menu Bar? Open Glaze from Applications to get here." icon="info" />
  {:else}
    <Row title="Status icon" subtitle="Shown on desktops with indicators (KDE, Ubuntu). On GNOME, Glaze appears under Background Apps in Quick Settings." icon="info" />
  {/if}
</Group>

<Group title="Schedule" footer={s.schedule === 'continuous' ? 'Glaze watches for changes and uploads them within a few minutes. It costs almost nothing while idle.' : s.schedule === 'daily' ? 'One run a day. Changes made in between are at risk until then.' : 'Nothing is backed up until you choose Back up now.'}>
  <Row title="Back up" icon="clock">
    {#snippet trailing()}
      <Choice value={s.schedule} onchange={(v) => (s.schedule = v)} options={[
        { value: 'continuous', label: 'Continuously' }, { value: 'daily', label: 'Once a day' }, { value: 'manual', label: 'Manually' },
      ]} />
    {/snippet}
  </Row>
</Group>

<Group title="Notifications">
  <Row title="When something needs my attention" subtitle="Permissions, drives about to age out, unreadable files." icon="bell">
    {#snippet trailing()}<Toggle checked={s.notifyOnIssues} onchange={(v) => (s.notifyOnIssues = v)} />{/snippet}
  </Row>
  <Row title="If a backup hasn’t finished in 3 days" icon="calendar">
    {#snippet trailing()}<Toggle checked={s.notifyStale} onchange={(v) => (s.notifyStale = v)} />{/snippet}
  </Row>
  <Row title="Every time a backup finishes" icon="check-circle">
    {#snippet trailing()}<Toggle checked={s.notifyOnComplete} onchange={(v) => (s.notifyOnComplete = v)} />{/snippet}
  </Row>
</Group>

{#if p === 'windows'}
  <Group title="About">
    <Row title="Glaze" subtitle="Version 0.1.0 · Up to date" icon="shield-check">
      {#snippet trailing()}<Button small>Check for updates</Button>{/snippet}
    </Row>
  </Group>
{/if}
