<script lang="ts">
  /**
   * Mirrors LicensePage in apps/glaze-macos/Sources/GlazeUI/LicenseView.swift (docs/approach/licensing.md,
   * “The apps › macOS”): a grouped form. The status; Support Glaze while the Mac is marked
   * Unregistered; the Enter License field (inline, with Add License) while marked, after a
   * glaze://license link filled it (only when another valid license is stored; with none the link
   * is added at once and a line under the status says so), and after Use a Different License…; the
   * stored license’s Manage, Use a Different License… and Remove buttons in one row (Check License
   * sits in the status row, its result under it); the Email row under the status when the license
   * carries the buyer’s address (supporter, ended, other app); Find My License… always.
   * Nothing is locked in any state: a license only removes the Unregistered note.
   */
  import { Button, Group, Icon, Row, TextField } from '../../ui';
  import { license, licenseStatus, paidThrough } from '../../model/license.svelte';
  import LicenseDialogs from './LicenseDialogs.svelte';

  const status = $derived(licenseStatus[license.state]);
  const supporter = $derived(license.state === 'supporter');
  const showsCheck = $derived(license.stored && license.canCheck);
</script>

<Group>
  <div class="lstatus">
    {#if supporter}<span class="heart"><Icon name="heart" size={14} /></span>{/if}
    <div class="texts">
      <strong>{status.title}</strong>
      <span>{status.detail}</span>
    </div>
    {#if showsCheck}
      <span class="check">
        {#if license.checking}<span class="spin" role="progressbar" aria-label="Checking the license"></span>{/if}
        <Button small disabled={license.checking} onclick={() => license.check()}>Check License</Button>
      </span>
    {/if}
  </div>
  {#if supporter}
    <Row title="Paid through">
      {#snippet trailing()}<span class="email">{paidThrough}</span>{/snippet}
    </Row>
  {/if}
  {#if license.email}
    <!-- LabeledContent("Email") { Text(email).textSelection(.enabled) } -->
    <Row title="Email">
      {#snippet trailing()}<span class="email">{license.email}</span>{/snippet}
    </Row>
  {/if}
  {#if license.result}<p class="result" role="status"><span class="ok"><Icon name="check-circle" size={13} /></span> {license.result}</p>{/if}
</Group>

{#if !supporter}
  <Group title="Support Glaze" footer="A yearly subscription. Family covers up to 6 computers in one household. Buying opens a checkout page in your browser.">
    <div class="row">
      <Button small>Personal, $9 a year…</Button>
      <Button small>Family, $18 a year…</Button>
    </div>
  </Group>
{/if}

{#if license.entering}
  <Group title="Enter License" footer={license.marked ? undefined : 'Adding a license replaces the current one.'}>
    <div class="enter">
      <div class="field">
        <TextField placeholder="Paste your license" bind:value={license.text} />
        {#if !license.marked}<Button small onclick={() => license.cancel()}>Cancel</Button>{/if}
        <Button small disabled={!license.text.trim()} onclick={() => license.add()}>Add License</Button>
      </div>
      {#if license.error}
        <p class="err" role="alert"><Icon name="alert-triangle" size={13} /> {license.error}</p>
      {:else if license.note}
        <p class="note">{license.note}</p>
      {/if}
    </div>
  </Group>
{/if}

{#if license.stored}
  <Group>
    <div class="row">
      <Button small>Manage Subscription…</Button>
      <Button small onclick={() => (license.replacing = true)}>Use a Different License…</Button>
      <Button small variant="destructive" onclick={() => (license.removing = true)}>Remove License…</Button>
    </div>
  </Group>
{/if}

<Group footer="We email every license bought with your address.">
  <div class="cmds"><Button small>Find My License…</Button></div>
</Group>

<LicenseDialogs />

<style>
  .lstatus { display: flex; gap: 8px; align-items: center; padding: 10px 12px; }
  .texts { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .texts strong { font-size: var(--fs-head); }
  .texts span { color: var(--text-2); font-size: var(--fs-small); white-space: normal; overflow-wrap: anywhere; }
  .email { color: var(--text-2); user-select: text; }
  .result { margin: 0; padding: 0 12px 10px; }
  .result .ok { color: var(--ok); }
  .heart { color: var(--text-2); padding-top: 2px; }
  .cmds { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; padding: 10px 12px; }
  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 10px 12px; }
  .check { margin-left: auto; flex: none; display: flex; align-items: center; gap: 8px; }
  .spin { width: 12px; height: 12px; border-radius: 50%; border: 2px solid var(--text-3); border-top-color: transparent; animation: spin .8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation: none; } }
  .enter { display: flex; flex-direction: column; gap: 8px; padding: 10px 12px; }
  .field { display: flex; gap: 8px; align-items: center; }
  .field :global(.g-field) { flex: 1; min-width: 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
  .enter p { margin: 0; font-size: var(--fs-small); display: flex; gap: 6px; align-items: flex-start; }
  .note { color: var(--text-2); }
  .err { color: var(--error); }
</style>
