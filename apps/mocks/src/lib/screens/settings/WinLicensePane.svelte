<script lang="ts">
  /**
   * Settings › License on Windows (apps/glaze-windows: Settings/LicensePage.xaml, EnterLicenseDialog.xaml; wording in Glaze.Core/License.cs;
   * docs/approach/licensing.md). A supporter license is voluntary and only removes the quiet “Unregistered” note; nothing is locked.
   * A status card (a filled heart for a supporter), InfoBars for the states that need explaining, one “Support Glaze…” card while the
   * computer is marked Unregistered, “Enter license…” / “Use a different license…” in a ContentDialog, and the stored license's own
   * cards. A result or an error from Check license is a closable InfoBar. Fixture data only: nothing is wired to a license server.
   */
  import { Button, ContentDialog, Group, Icon, InfoBar, ProgressRing, Row } from '../../ui';
  import { license, licenseEmail, licenseStatus } from '../../model/license.svelte';
  import PaneHeader from './PaneHeader.svelte';

  const supporter = $derived(license.state === 'supporter');
  const showsCheck = $derived(license.stored && license.canCheck);
  /** What the status card says: a current supporter license, otherwise Unregistered with the problem in the bar above. */
  const status = $derived(supporter ? licenseStatus.supporter : licenseStatus.unregistered);
  /** The states that need explaining get an InfoBar (the app's fixture ends the paid year on 20 October 2026 and 31 December 2026). */
  const notice = $derived.by((): { severity: 'informational' | 'warning' | 'error'; title: string; message: string; manage?: boolean } | null => {
    if (license.state === 'supporter' && license.endingSoon) {
      return { severity: 'informational', title: 'Your supporter license is up for renewal', message: 'It runs through 31 December 2026. Check license picks up a renewal, or manage your subscription.', manage: true };
    }
    if (license.state === 'ended') return { severity: 'warning', title: licenseStatus.ended.title, message: 'It ran until 20 October 2026. Renewing removes the Unregistered note again.' };
    if (license.state === 'other-app') return { severity: 'informational', ...licenseStatus['other-app'], message: licenseStatus['other-app'].detail };
    if (license.state === 'invalid') return { severity: 'error', title: licenseStatus.invalid.title, message: licenseStatus.invalid.detail };
    return null;
  });

  /** The Enter license dialog: opened by its button, and by a state that arrives with a draft (an error, a link waiting for a yes, Use a different license). */
  let entering = $state(false);
  $effect(() => { if (license.error || license.note || license.replacing) entering = true; });
  const replacing = $derived(license.stored || license.replacing);
  function openEnter() { license.text = ''; license.error = null; license.note = null; entering = true; }
  function cancelEnter() { license.cancel(); entering = false; }
  function add() {
    license.add();
    entering = !!license.error;
  }
  const hasText = $derived(license.text.trim().length > 0);
</script>

<PaneHeader title="License" />

<div class="stack">
  {#if notice}
    <InfoBar severity={notice.severity} title={notice.title} message={notice.message}>
      {#snippet action()}{#if notice.manage}<Button>Manage subscription…</Button>{/if}{/snippet}
    </InfoBar>
  {/if}
  {#if license.result}<InfoBar severity="success" title={license.result} closable onclose={() => (license.result = null)} />{/if}
  {#if license.checkFailed}<InfoBar severity="error" title="Couldn’t reach the license server. Your license is unchanged." closable onclose={() => (license.checkFailed = false)} />{/if}

  <Group>
    <Row icon="heart" title={status.title} subtitle={status.detail}>
      {#snippet trailing()}
        {#if showsCheck}
          {#if license.checking}<ProgressRing label="Checking the license" />{/if}
          <Button disabled={license.checking} onclick={() => license.check()}>Check license</Button>
        {/if}
      {/snippet}
    </Row>
    <!-- The address the license was bought with (Find my license and Manage subscription ask for it). -->
    {#if license.email}<Row title="Email">{#snippet trailing()}<span class="email">{licenseEmail}</span>{/snippet}</Row>{/if}
  </Group>
</div>

{#if !supporter}
  <Group title="Support Glaze">
    <Row icon="heart" title="Become a supporter" subtitle="A yearly subscription: Personal, $9 a year, or Family, $18 a year, for up to 6 computers in one household. Buying opens a checkout page in your browser.">
      {#snippet trailing()}<Button variant="primary">Support Glaze…</Button>{/snippet}
    </Row>
  </Group>
{/if}

<Group title="Your license">
  <Row icon="key" title={license.marked ? 'Enter license' : 'Use a different license'} subtitle={license.marked ? 'Paste the license from your email.' : 'Adding a license replaces the current one.'}>
    {#snippet trailing()}<Button onclick={() => (license.marked ? openEnter() : (license.replacing = true))}>{license.marked ? 'Enter license…' : 'Use a different license…'}</Button>{/snippet}
  </Row>
  {#if license.stored}
    <Row icon="credit-card" title="Manage subscription" subtitle="Change the card, see invoices or cancel, on the payment page.">
      {#snippet trailing()}<Button>Manage subscription…</Button>{/snippet}
    </Row>
    <Row icon="trash" title="Remove license" subtitle="Glaze works the same without it.">
      {#snippet trailing()}<Button onclick={() => (license.removing = true)}>Remove license…</Button>{/snippet}
    </Row>
  {/if}
  <Row icon="search" title="Find my license" subtitle="We email every license bought with your address.">
    {#snippet trailing()}<a class="link" href="https://my.psss.app/recover" target="_blank" rel="noreferrer">Find my license…</a>{/snippet}
  </Row>
</Group>

{#if entering}
  <!-- EnterLicenseDialog: a ContentDialog with one multi-line box. Add license stays disabled until something is pasted; text that can't
       be read keeps the dialog open and says why, so a wrong paste is never stored. -->
  <ContentDialog title={replacing ? 'Use a different license' : 'Enter a license'} primary="Add license" close="Cancel" primaryDisabled={!hasText} onprimary={add} onclose={cancelEnter}>
    <p class="dialogtext">{replacing ? 'Paste the new license from your email. Adding a license replaces the current one.' : 'Paste the license from your email.'}</p>
    {#if license.note}<InfoBar severity="informational" message={license.note} />{/if}
    <textarea class="field" placeholder="Paste your license" aria-label="License" spellcheck="false" bind:value={license.text} oninput={() => (license.error = null)}></textarea>
    {#if license.error}<InfoBar severity="error" message={license.error} />{/if}
  </ContentDialog>
{/if}

{#if license.removing}
  <!-- The one confirmation this page has: the safe button is the default, Remove is the primary button. -->
  <ContentDialog title="Remove the license from this computer?" primary="Remove" close="Cancel" defaultButton="close" onprimary={() => license.remove()} onclose={() => (license.removing = false)}>
    <p class="dialogtext">Glaze works the same without it. You can add it again from your license email.</p>
  </ContentDialog>
{/if}

<style>
  .stack { display: flex; flex-direction: column; gap: 4px; }
  .email { color: var(--text-2); user-select: text; }
  .link { color: var(--accent); text-decoration: none; }
  .dialogtext { margin: 0; }
  .field {
    box-sizing: border-box; width: 100%; min-height: 96px; max-height: 160px; padding: 8px 10px; resize: none; border-radius: 4px;
    background: var(--control-bg); color: var(--text); border: 1px solid var(--control-border); border-bottom-color: var(--text-3);
    font: 14px/20px Consolas, ui-monospace, monospace; outline: none;
  }
  .field:focus { border-bottom: 2px solid var(--accent); }
  .field::placeholder { color: var(--text-2); }
</style>
