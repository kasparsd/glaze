<script lang="ts">
  /** iOS sign-in: native fields marked for AutoFill (email, password, one-time code). */
  import { Button, Logo } from '../../ui';
  import { store } from '../../model/store.svelte';

  let step = $state<'credentials' | 'code' | 'sso'>('credentials');
  let email = $state('alex@example.com');
  let password = $state('');
  let code = $state('');
</script>

<div class="signin">
  <Logo size={64} />
  {#if step === 'credentials'}
    <h2>Sign in to see your computers</h2>
    <p>Use the email and password of your Backblaze account.</p>
    <form onsubmit={(e) => { e.preventDefault(); step = 'code'; }}>
      <div class="fields">
        <label><span>Email</span>
          <input type="email" name="username" autocomplete="username" inputmode="email" autocapitalize="none" autocorrect="off" spellcheck="false" enterkeyhint="next" placeholder="Email" bind:value={email} />
        </label>
        <label><span>Password</span>
          <input type="password" name="password" autocomplete="current-password" enterkeyhint="go" placeholder="Required" bind:value={password} />
        </label>
      </div>
      <Button variant="primary" full onclick={() => (step = 'code')}>Continue</Button>
      <Button variant="plain" full onclick={() => (step = 'sso')}>Sign in with SSO…</Button>
    </form>
    <p class="fine">Forgot password? Reset it on backblaze.com.</p>
  {:else if step === 'code'}
    <h2>Enter verification code</h2>
    <p>We sent a 6-digit code to the phone ending in 42.</p>
    <form onsubmit={(e) => { e.preventDefault(); store.signIn(); }}>
      <div class="fields">
        <label><span>Code</span>
          <input type="text" name="code" autocomplete="one-time-code" inputmode="numeric" pattern="[0-9]*" maxlength="6" enterkeyhint="go" placeholder="123456" bind:value={code} />
        </label>
      </div>
      <Button variant="primary" full onclick={() => store.signIn()}>Verify and Sign In</Button>
      <Button variant="plain" full onclick={() => (step = 'credentials')}>Back</Button>
    </form>
  {:else}
    <h2>Continue in your browser</h2>
    <p>Your organization’s sign-in page opened in Safari. Come back here when you’re done.</p>
    <form onsubmit={(e) => e.preventDefault()}>
      <Button variant="primary" full onclick={() => store.signIn()}>I’ve Signed In</Button>
      <Button variant="plain" full onclick={() => (step = 'credentials')}>Cancel</Button>
    </form>
  {/if}
</div>

<style>
  .signin { display: flex; flex-direction: column; align-items: center; text-align: center; gap: 8px; padding: 0 4px; }
  h2 { margin: 12px 0 0; font-size: 28px; font-weight: 700; line-height: 1.15; }
  p { margin: 0; color: var(--text-2); font-size: 15px; }
  form { display: flex; flex-direction: column; gap: 12px; width: 100%; margin-top: 16px; text-align: left; }
  .fields { background: var(--bg-group); border-radius: 12px; overflow: hidden; }
  label { display: flex; align-items: center; gap: 12px; padding: 0 16px; min-height: 48px; }
  label + label { box-shadow: inset 0 .5px 0 var(--separator); }
  label span { width: 78px; flex: none; font-size: 17px; }
  input { flex: 1; min-width: 0; border: 0; background: transparent; outline: none; color: var(--text); font-size: 17px; font-family: inherit; padding: 12px 0; }
  input::placeholder { color: var(--text-3); }
  label:focus-within { background: var(--bg-selected); }
  .fine { font-size: 13px; margin-top: 4px; }
</style>
