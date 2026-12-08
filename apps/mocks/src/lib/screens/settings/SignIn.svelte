<script lang="ts">
  /**
   * Destination-aware sign-in: b2_create_session → present password → the
   * second factor the destination asks for (TOTP, or SMS on request).
   *
   * Errors stay generic because the server never reveals whether an email
   * exists. Mock triggers: a password containing "wrong" fails; the third
   * failure locks sign-in.
   */
  import { Button, Icon, Logo, TextField } from '../../ui';
  import { store } from '../../model/store.svelte';
  import { label, usePlatform } from '../../model/platform';
  import type { Destination, SecondFactor } from '../../model/types';

  let { destination, ondestination, onsignedin, email: initialEmail = 'alex@example.com' }: {
    /** Defaults to the store's current destination. */
    destination?: Destination;
    /** Shows a "Change…" link next to the destination; the caller decides what it opens. */
    ondestination?: () => void;
    /** Called with the email once the second factor passes. Default: signs in the store. */
    onsignedin?: (email: string) => void;
    email?: string;
  } = $props();

  const p = usePlatform();
  const dest = $derived(destination ?? store.destination);
  const MAX_FAILURES = 3;

  let step = $state<'credentials' | 'factor'>('credentials');
  // svelte-ignore state_referenced_locally
  let email = $state(initialEmail);
  let password = $state('');
  let code = $state('');
  let chosen = $state<SecondFactor | null>(null);
  let smsSent = $state(false);
  let failures = $state(0);
  let error = $state<string | null>(null);
  const locked = $derived(failures >= MAX_FAILURES);
  const factor = $derived<SecondFactor>(chosen && dest.factors.includes(chosen) ? chosen : dest.factors[0]);
  const otherFactor = $derived(dest.factors.find((x) => x !== factor));
  const factorName = (x: SecondFactor) => (x === 'sms' ? 'a text message' : 'an authenticator app');
  const ownerMode = $derived(dest.kind === 'glaze' && (dest.mode ?? 'owner') === 'owner');

  function submitCredentials() {
    if (locked) return;
    if (password.includes('wrong')) {
      failures++;
      error = failures >= MAX_FAILURES ? 'Too many attempts. Try again in 15 minutes.' : 'That email and password don’t match.';
      password = '';
      return;
    }
    error = null;
    step = 'factor';
  }

  function submitCode() {
    if (code === '000000') { error = 'That code isn’t right. Check it and try again.'; code = ''; return; }
    error = null;
    if (onsignedin) onsignedin(email);
    else store.signIn(email);
  }

  function useFactor(x: SecondFactor) {
    chosen = x;
    smsSent = false;
    code = '';
    error = null;
  }
</script>

<div class="signin">
  <Logo size={56} />

  {#if step === 'credentials'}
    <h3>Sign in to start backing up</h3>
    <div class="where">
      <Icon name={dest.kind === 'glaze' ? 'server' : 'cloud'} size={14} />
      <span>Backups go to <strong>{dest.name}</strong>{#if dest.url}<small> · {dest.url.replace(/^https?:\/\//, '')}</small>{/if}</span>
      {#if ondestination}<Button small variant="plain" onclick={ondestination}>{label(p, 'Change…')}</Button>{/if}
    </div>
    <form class="form" onsubmit={(e) => { e.preventDefault(); submitCredentials(); }}>
      <TextField label="Email" name="username" autocomplete="username" inputmode="email" disabled={locked} bind:value={email} />
      <TextField label="Password" type="password" name="password" autocomplete="current-password" placeholder="Required" invalid={!!error} disabled={locked} bind:value={password} />
      {#if ownerMode}
        <details class="help">
          <summary>Where do I find this?</summary>
          <p>The password the server printed the first time it started, or the one its owner set. To reset it, run <code>glaze admin owner set-password</code> on the server.</p>
        </details>
      {/if}
      {#if error}<p class="error" role="alert">{error}</p>{/if}
      <Button variant="primary" full type="submit" disabled={locked || !email.trim() || !password}>{label(p, 'Continue')}</Button>
    </form>
    {#if dest.accountLinks && dest.accountUrl}
      <p class="fine">No account? <a href={dest.accountUrl} target="_blank" rel="noreferrer">Create one</a> · <a href={dest.accountUrl} target="_blank" rel="noreferrer">Forgot password</a></p>
    {/if}
  {:else}
    <h3>Enter verification code</h3>
    {#if factor === 'totp'}
      <p>Open your authenticator app and enter the 6-digit code for {dest.name}.</p>
    {:else if smsSent}
      <p>We sent a 6-digit code to the phone ending in 42.</p>
    {:else}
      <p>This account uses a text message to verify it’s you. Glaze only sends the code when you ask.</p>
    {/if}
    <form class="form" onsubmit={(e) => { e.preventDefault(); if (code.length === 6) submitCode(); }}>
      {#if factor === 'sms' && !smsSent}
        <Button variant="primary" full icon="mail" onclick={() => (smsSent = true)}>{label(p, 'Text me a code')}</Button>
      {:else}
        <TextField label="Code" placeholder="123456" name="one-time-code" autocomplete="one-time-code" inputmode="numeric" maxlength={6} invalid={!!error} bind:value={code} />
        {#if error}<p class="error" role="alert">{error}</p>{/if}
        <Button variant="primary" full type="submit" disabled={code.length !== 6}>{label(p, 'Verify and sign in')}</Button>
        {#if factor === 'sms'}<Button variant="plain" full onclick={() => (code = '')}>{label(p, 'Text me a new code')}</Button>{/if}
      {/if}
      {#if otherFactor}<Button variant="plain" full onclick={() => useFactor(otherFactor)}>Use {factorName(otherFactor)} instead</Button>{/if}
      <Button variant="plain" full onclick={() => { step = 'credentials'; error = null; code = ''; smsSent = false; }}>{label(p, 'Back')}</Button>
    </form>
  {/if}
</div>

<style>
  .signin { display: flex; flex-direction: column; align-items: center; text-align: center; gap: 8px; padding: 28px 16px; max-width: 360px; margin: 0 auto; }
  h3 { margin: 8px 0 0; font-size: calc(var(--fs) + 5px); font-weight: 600; }
  p { margin: 0; color: var(--text-2); }
  .where { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; justify-content: center; color: var(--text-2); font-size: var(--fs-small); }
  .where strong { color: var(--text); font-weight: 600; }
  .where small { font-size: inherit; }
  .form { display: flex; flex-direction: column; gap: 10px; width: 100%; margin-top: 12px; text-align: left; }
  .fine { font-size: var(--fs-small); margin-top: 6px; }
  .error { color: var(--error); font-size: var(--fs-small); }
  .help { font-size: var(--fs-small); color: var(--text-2); }
  .help summary { cursor: default; color: var(--accent); }
  .help p { margin-top: 6px; line-height: 1.4; }
  code { font-family: ui-monospace, monospace; font-size: .95em; color: var(--text); }
  a { color: var(--accent); text-decoration: none; }
</style>
