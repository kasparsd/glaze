<script lang="ts">
  import { Badge, Button, Group, Row } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { thisComputer, usePlatform } from '../../model/platform';
  import type { DesktopPlatform } from '../../model/types';
  import * as f from '../../model/format';
  import PaneHeader from './PaneHeader.svelte';
  import SetupFlow from '../SetupFlow.svelte';

  const p = usePlatform();
  const host = thisComputer((p === 'ios' ? 'macos' : p) as DesktopPlatform);
  const a = $derived(store.account);
</script>

<PaneHeader title="Account" subtitle="Who you’re signed in as and how this computer’s backup is protected." />

{#if !store.signedIn}
  <div class="setup"><SetupFlow /></div>
{:else}
  <Group title="Signed in">
    <Row title={a.email} subtitle={a.plan} icon="user" iconTone="busy">
      {#snippet trailing()}<Button small onclick={() => store.signOut()}>Sign out…</Button>{/snippet}
    </Row>
    <Row title="Version history" subtitle="Deleted and changed files are kept this long." icon="history">
      {#snippet trailing()}<span>{a.retention}</span>{/snippet}
    </Row>
    <Row title="Renews" icon="calendar">
      {#snippet trailing()}<span>{f.date(a.renews)}</span>{/snippet}
    </Row>
  </Group>

  <Group title="This computer" footer="Replacing a computer? Choose “Inherit backup” on the new one so nothing has to be uploaded twice.">
    <Row title={host.name} subtitle={host.model} icon={p === 'linux' ? 'laptop' : 'laptop'}>
      {#snippet trailing()}<Button small>Rename…</Button>{/snippet}
    </Row>
    <Row title="Inherit backup from another computer" icon="refresh" chevron onclick={() => {}} />
  </Group>

  <Group title="Encryption">
    <Row title="Recovery key" subtitle={store.report.backups[0]?.recovery === 'ready' ? 'Shown once at setup. With your sign-in, it restores your files on a new computer.' : 'Not available: restore for a Backblaze destination is unverified.'} icon="key" iconTone="ok">
      {#snippet trailing()}<Badge tone={store.report.backups[0]?.recovery === 'ready' ? 'ok' : 'muted'}>{store.report.backups[0]?.recovery === 'ready' ? 'Ready' : 'Unsupported'}</Badge>{/snippet}
    </Row>
  </Group>

  <Group title="Destination" footer={store.settings.destination === 'backblaze' ? 'Backblaze is experimental: Glaze runs alongside the Backblaze app, which keeps protecting this computer.' : 'Moving to another destination starts a new backup there.'}>
    <Row title="Where backups go" icon="server">
      {#snippet trailing()}
        <Badge tone={store.settings.destination === 'backblaze' ? 'warn' : 'ok'}>{store.settings.destination === 'backblaze' ? 'Backblaze (experimental)' : 'My Glaze server'}</Badge>
      {/snippet}
    </Row>
  </Group>
{/if}

<style>
  .setup { width: 100%; max-width: 500px; height: 440px; margin: 0 auto; border-radius: var(--r-md); overflow: hidden; }
</style>
