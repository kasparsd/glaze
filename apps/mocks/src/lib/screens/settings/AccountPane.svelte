<script lang="ts">
  import { Badge, Button, Group, Row, Select } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { thisComputer, usePlatform } from '../../model/platform';
  import type { DesktopPlatform } from '../../model/types';
  import * as f from '../../model/format';
  import PaneHeader from './PaneHeader.svelte';
  import SignIn from './SignIn.svelte';

  const p = usePlatform();
  const host = thisComputer((p === 'ios' ? 'macos' : p) as DesktopPlatform);
  const a = $derived(store.account);
</script>

<PaneHeader title="Account" subtitle="Who you’re signed in as and how this computer’s backup is protected." />

{#if !store.signedIn}
  <SignIn />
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
    <Row title="Private encryption key" subtitle="Only you can decrypt your files. If you lose this key, nobody can restore them — including us." icon="key" iconTone="ok">
      {#snippet trailing()}<Badge tone="ok">{a.encryption === 'private-key' ? 'On' : 'Off'}</Badge>{/snippet}
    </Row>
  </Group>

  <Group title="Advanced" footer="Local emulator runs the backend in this repository (docker compose up). For development only.">
    <Row title="Server" icon="server">
      {#snippet trailing()}
        <Select value={store.settings.server} onchange={(v) => (store.settings.server = v)}
          options={[{ value: 'production', label: 'Backblaze (production)' }, { value: 'emulator', label: 'Local emulator' }]} />
      {/snippet}
    </Row>
  </Group>
{/if}
