<script lang="ts">
  /**
   * The Destination pane (id 'account'): where backups go and who you are
   * there. Shows only what the destination's capabilities say exists, and
   * never lets the destination change as a quiet field edit.
   */
  import { Badge, Button, Callout, Group, Row } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { label, thisComputer, usePlatform } from '../../model/platform';
  import type { DesktopPlatform } from '../../model/types';
  import * as f from '../../model/format';
  import PaneHeader from './PaneHeader.svelte';
  import SetupDestination from '../destination/SetupDestination.svelte';

  const p = usePlatform();
  const host = thisComputer((p === 'ios' ? 'macos' : p) as DesktopPlatform);
  const a = $derived(store.account);
  const dest = $derived(store.destination);
  const certChanged = $derived(store.issues.some((i) => i.id === 'cert-changed'));
  let moving = $state(false);

  const factorLabel = { totp: 'Authenticator app', sms: 'Text message' } as const;
</script>

<PaneHeader title="Destination" subtitle="Where your backups go, and who you’re signed in as there." />

{#if !store.signedIn}
  <SetupDestination />
{:else}
  {#if certChanged}
    <Callout tone="error" title="{dest.name}’s identity changed">
      Its certificate no longer matches the one you trusted, so uploads are stopped. If you didn’t expect this, don’t trust it.
      <code class="fp">SHA-256 {dest.fingerprint ?? '7C:21:E8:0D:94:B3:5A:F6:12:CE:48:A0:3B:D7:69:1F'}</code>
      {#snippet actions()}
        <Button small variant="primary" onclick={() => store.trustCertificate()}>{label(p, 'Trust new certificate')}</Button>
        <Button small onclick={() => store.signOut()}>{label(p, 'Sign out')}</Button>
      {/snippet}
    </Callout>
  {/if}

  <Group title="Backing up to">
    <Row title={dest.name} subtitle={dest.url ?? a.plan} icon={dest.kind === 'glaze' ? 'server' : 'cloud'} iconTone="busy" />
    {#if dest.version}
      <Row title="Server version" icon="info">
        {#snippet trailing()}<span>{dest.version}</span>{/snippet}
      </Row>
    {/if}
    {#if dest.fingerprint}
      <Row title="Certificate" subtitle="SHA-256 {dest.fingerprint}" icon="lock" iconTone="ok">
        {#snippet trailing()}<Badge tone="ok">Trusted by you</Badge>{/snippet}
      </Row>
    {/if}
    {#if !dest.readsPaths}
      <Row title="What the server can see" subtitle="File contents never. File names stay in your encrypted catalog." icon="eye-off" />
    {/if}
  </Group>

  <Group title="Signed in">
    <Row title={a.email} subtitle="Glaze asks for your password only when something needs it." icon="user" iconTone="busy">
      {#snippet trailing()}<Button small onclick={() => store.signOut()}>{label(p, 'Sign out…')}</Button>{/snippet}
    </Row>
    <Row title="Second factor" subtitle={dest.factors.map((x) => factorLabel[x]).join(' or ')} icon="shield">
      {#snippet trailing()}<Badge tone="ok">On</Badge>{/snippet}
    </Row>
  </Group>

  {#if dest.licencePerBackup}
    <Group title="Plan" footer="Each computer’s backup uses one licence.">
      <Row title={a.plan} icon="archive" />
      <Row title="Version history" subtitle="Deleted and changed files are kept this long." icon="history">
        {#snippet trailing()}<span>{a.retention}</span>{/snippet}
      </Row>
      <Row title="Renews" icon="calendar">
        {#snippet trailing()}<span>{f.date(a.renews)}</span>{/snippet}
      </Row>
    </Group>
  {/if}

  <Group title="This computer" footer={dest.adoptBackup ? 'Replacing a computer? Choose “Continue that backup” on the new one so nothing has to be uploaded twice.' : undefined}>
    <Row title={store.computerName ?? host.name} subtitle={host.model} icon="laptop">
      {#snippet trailing()}<Button small>{label(p, 'Rename…')}</Button>{/snippet}
    </Row>
  </Group>

  <Group title="Encryption">
    <Row title="Private encryption key" subtitle="Only you can decrypt your files. If you lose this key, nobody can restore them, including us." icon="key" iconTone="ok">
      {#snippet trailing()}<Badge tone="ok">{a.encryption === 'private-key' ? 'On' : 'Off'}</Badge>{/snippet}
    </Row>
  </Group>

  <Group title="Move">
    {#if moving}
      <Callout tone="warn" title="Move to another destination?">
        This starts a new backup there and uploads everything again. Your backup on {dest.name} stays where it is until you delete it, and Glaze stops adding to it.
        {#snippet actions()}
          <Button small variant="primary" onclick={() => { moving = false; store.signOut(); }}>{label(p, 'Choose destination…')}</Button>
          <Button small onclick={() => (moving = false)}>{label(p, 'Cancel')}</Button>
        {/snippet}
      </Callout>
    {:else}
      <Row title={label(p, 'Move to another destination…')} subtitle="Starts a new backup. Never a quiet setting." icon="refresh" chevron onclick={() => (moving = true)} />
    {/if}
  </Group>
{/if}

<style>
  .fp { display: block; margin-top: 6px; font-family: ui-monospace, monospace; font-size: 11px; word-break: break-all; color: var(--text); }
</style>
