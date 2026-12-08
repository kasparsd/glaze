<script lang="ts">
  /**
   * Mirrors the real flow: b2_create_session → present password → SMS/TOTP,
   * or SSO handed out by the datacenter and finished in the browser.
   */
  import { Button, Logo, TextField } from '../../ui';
  import { store } from '../../model/store.svelte';

  let step = $state<'credentials' | 'code' | 'sso'>('credentials');
  let email = $state('alex@example.com');
  let password = $state('');
  let code = $state('');
</script>

<div class="signin">
  <Logo size={56} />
  {#if step === 'credentials'}
    <h3>Sign in to start backing up</h3>
    <p>Use the email and password of your Backblaze Personal Backup account.</p>
    <div class="form">
      <TextField label="Email" bind:value={email} />
      <TextField label="Password" type="password" placeholder="Required" bind:value={password} />
      <Button variant="primary" full onclick={() => (step = 'code')}>Continue</Button>
      <Button variant="plain" full onclick={() => (step = 'sso')}>Sign in with SSO…</Button>
    </div>
    <p class="fine">No account? <a href="#create">Create one</a> · <a href="#forgot">Forgot password</a></p>
  {:else if step === 'code'}
    <h3>Enter verification code</h3>
    <p>We sent a 6-digit code to the phone ending in 42.</p>
    <div class="form">
      <TextField label="Code" placeholder="123456" bind:value={code} />
      <Button variant="primary" full onclick={() => store.signIn()}>Verify and sign in</Button>
      <Button variant="plain" full onclick={() => (step = 'credentials')}>Back</Button>
    </div>
  {:else}
    <h3>Continue in your browser</h3>
    <p>Your organization’s sign-in page opened in your browser. Come back here when you’re done.</p>
    <div class="form">
      <Button variant="primary" full onclick={() => store.signIn()}>I’ve signed in</Button>
      <Button variant="plain" full onclick={() => (step = 'credentials')}>Cancel</Button>
    </div>
  {/if}
</div>

<style>
  .signin { display: flex; flex-direction: column; align-items: center; text-align: center; gap: 8px; padding: 28px 16px; max-width: 360px; margin: 0 auto; }
  h3 { margin: 8px 0 0; font-size: calc(var(--fs) + 5px); font-weight: 600; }
  p { margin: 0; color: var(--text-2); }
  .form { display: flex; flex-direction: column; gap: 10px; width: 100%; margin-top: 12px; text-align: left; }
  .fine { font-size: var(--fs-small); margin-top: 6px; }
  a { color: var(--accent); text-decoration: none; }
</style>
