<script lang="ts">
  /**
   * Mirrors UpdatesPage in apps/glaze-macos/Sources/GlazeUI/SettingsView.swift: Sparkle's settings
   * as a grouped Form. The update window itself is Sparkle's (docs/approach/app-updates.md).
   */
  import { Button, Group, Row, Toggle } from '../../ui';
  import PaneHeader from './PaneHeader.svelte';

  let auto = $state(true);
  let download = $state(false);
</script>

<PaneHeader title="Updates" subtitle="Glaze updates itself from its own update server." />

<Group footer="Update checks go only to Glaze's own update server and send the app's version, nothing about your backups. After an update, backups carry on with the new version.">
  <Row title="Version">{#snippet trailing()}<span class="value">0.1.0 (412)</span>{/snippet}</Row>
  <Row title="Check for updates automatically">
    {#snippet trailing()}<Toggle checked={auto} onchange={(v) => (auto = v)} />{/snippet}
  </Row>
  <Row title="Download and install updates automatically">
    {#snippet trailing()}<Toggle checked={download && auto} onchange={(v) => (download = v)} />{/snippet}
  </Row>
  <Row title="Last checked">
    {#snippet trailing()}<span class="value">3 hours ago</span> <Button small>Check Now</Button>{/snippet}
  </Row>
</Group>

<style>
  .value { color: var(--text-secondary); }
</style>
