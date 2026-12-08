<script lang="ts">
  /**
   * iOS "Add a destination": choose (Backblaze first and selected) → own server:
   * address, Connect, or scan its setup code → sign in (email and password, then
   * the second factor). Fields carry AutoFill attributes. No SSO.
   *
   * Mock triggers (as on desktop): an address containing "down" is unreachable,
   * "example.org" is not a Glaze server, public "http://" is refused,
   * "self-signed" asks to trust a fingerprint. A password containing "wrong"
   * fails; the third failure locks sign-in.
   */
  import { onDestroy } from 'svelte';
  import { Button, Icon, Logo, OptionCard } from '../../ui';
  import { SELF_SIGNED_FINGERPRINT, destination as makeDestination } from '../../model/fixtures';
  import type { Destination, DestinationKind, SecondFactor, ServerInfo } from '../../model/types';

  let { oncomplete, oncancel, address = '' }: {
    /** Signed in: the destination to add. */
    oncomplete?: (d: Destination, email: string) => void;
    /** Shown only when adding to a phone that is already signed in somewhere. */
    oncancel?: () => void;
    /** A setup link's address: skips the choice and starts at Connect. */
    address?: string;
  } = $props();

  type Step = 'choose' | 'connect' | 'credentials' | 'factor';
  // svelte-ignore state_referenced_locally
  let step = $state<Step>(address ? 'connect' : 'choose');
  // svelte-ignore state_referenced_locally
  let kind = $state<DestinationKind>(address ? 'glaze' : 'backblaze');
  let dest = $state<Destination>(makeDestination('backblaze'));

  // Connect
  // svelte-ignore state_referenced_locally
  let input = $state(address);
  let phase = $state<'idle' | 'checking' | 'trust' | 'found'>('idle');
  let connectError = $state<string | null>(null);
  let info = $state<ServerInfo | null>(null);
  let scanning = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => clearTimeout(timer));

  // Sign in
  const MAX_FAILURES = 3;
  let email = $state('alex@example.com');
  let password = $state('');
  let code = $state('');
  let chosenFactor = $state<SecondFactor | null>(null);
  let smsSent = $state(false);
  let failures = $state(0);
  let error = $state<string | null>(null);
  const locked = $derived(failures >= MAX_FAILURES);
  const factor = $derived<SecondFactor>(chosenFactor && dest.factors.includes(chosenFactor) ? chosenFactor : dest.factors[0]);
  const otherFactor = $derived(dest.factors.find((x) => x !== factor));
  const factorName = (x: SecondFactor) => (x === 'sms' ? 'a text message' : 'an authenticator app');
  const ownerMode = $derived(dest.kind === 'glaze' && (dest.mode ?? 'owner') === 'owner');

  const normalise = (raw: string) => {
    const t = raw.trim().replace(/\/+$/, '');
    return /^https?:\/\//i.test(t) ? t : `https://${t}`;
  };
  const hostOf = (url: string) => url.replace(/^https?:\/\//i, '').replace(/[:/].*$/, '');
  const isPrivate = (h: string) =>
    h === 'localhost' || h.endsWith('.localhost') || h.endsWith('.local') || /^127\./.test(h) ||
    /^10\./.test(h) || /^192\.168\./.test(h) || /^172\.(1[6-9]|2\d|3[01])\./.test(h) || h === '[::1]';

  function chosen() {
    if (kind === 'backblaze') { dest = makeDestination('backblaze'); step = 'credentials'; }
    else step = 'connect';
  }

  function connect() {
    connectError = null;
    info = null;
    const url = normalise(input);
    const host = hostOf(url);
    const plain = /^http:\/\//i.test(url);
    if (plain && !isPrivate(host)) {
      connectError = `${host} is a public address, so Glaze won’t connect without encryption. Use https://.`;
      return;
    }
    phase = 'checking';
    timer = setTimeout(() => {
      const lower = url.toLowerCase();
      if (lower.includes('down')) { phase = 'idle'; connectError = `Can’t reach ${host}. Check the address, and that the server is running.`; return; }
      if (lower.includes('example.org')) { phase = 'idle'; connectError = `${host} isn’t a Glaze server.`; return; }
      info = { url, name: 'Home server', version: '0.9.2', insecure: plain || undefined };
      if (lower.includes('self-signed')) { info.fingerprint = SELF_SIGNED_FINGERPRINT; phase = 'trust'; }
      else phase = 'found';
    }, 700);
  }

  function editAddress() {
    phase = 'idle';
    connectError = null;
    info = null;
  }

  function scanned() {
    scanning = false;
    input = 'https://backup.example.com';
    editAddress();
    connect();
  }

  function connected() {
    const i = info!;
    dest = makeDestination('glaze', { url: i.url, name: i.name, version: i.version, fingerprint: i.fingerprint });
    step = 'credentials';
  }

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
    oncomplete?.(dest, email);
  }

  function useFactor(x: SecondFactor) {
    chosenFactor = x;
    smsSent = false;
    code = '';
    error = null;
  }

  function back() {
    error = null;
    code = '';
    smsSent = false;
    if (step === 'factor') step = 'credentials';
    else if (step === 'credentials') step = kind === 'glaze' ? 'connect' : 'choose';
    else if (step === 'connect') { editAddress(); step = 'choose'; }
  }
</script>

<div class="signin">
  <Logo size={64} />

  {#if step === 'choose'}
    <h2>Add a destination</h2>
    <p>Where should Glaze look for your backups?</p>
    <div class="options" role="radiogroup" aria-label="Backup destination">
      <OptionCard icon="cloud" title="Backblaze" description="Use your Backblaze Personal Backup subscription. Each computer uses one licence." selected={kind === 'backblaze'} onselect={() => (kind = 'backblaze')} />
      <OptionCard icon="server" title="Your own server" description="A Glaze server you or someone you trust runs. Free for any number of computers. The server can’t read your files." selected={kind === 'glaze'} onselect={() => (kind = 'glaze')} />
    </div>
    <form onsubmit={(e) => { e.preventDefault(); chosen(); }}>
      <Button variant="primary" full type="submit">Continue</Button>
      {#if oncancel}<Button variant="plain" full onclick={oncancel}>Cancel</Button>{/if}
    </form>
  {:else if step === 'connect'}
    <h2>Connect to your server</h2>
    <p>Enter its address, or scan the setup code the server shows. Glaze checks it before asking for anything else.</p>
    <form onsubmit={(e) => { e.preventDefault(); if (phase === 'idle' && input.trim()) connect(); }}>
      <div class="fields">
        <label><span>Address</span>
          <input type="url" name="server" autocomplete="url" inputmode="url" autocapitalize="none" autocorrect="off" spellcheck="false" enterkeyhint="go" placeholder="backup.example.com" aria-invalid={!!connectError || undefined} disabled={phase === 'checking'} bind:value={input} oninput={editAddress} />
        </label>
      </div>
      {#if connectError}<p class="error" role="alert">{connectError}</p>{/if}

      {#if phase === 'trust' && info}
        <div class="note warn" role="alert">
          <strong>This server’s certificate isn’t from a public authority</strong>
          <span>Home servers often sign their own. Check that this fingerprint matches the one the server shows, then trust it. Glaze remembers it and warns you if it ever changes.</span>
          <code>SHA-256 {info.fingerprint}</code>
        </div>
        <Button variant="primary" full onclick={() => (phase = 'found')}>Trust This Certificate</Button>
        <Button variant="plain" full onclick={editAddress}>Cancel</Button>
      {:else if phase === 'found' && info}
        <div class="found">
          <Icon name="check-circle" size={22} />
          <span><strong>{info.name}</strong><small>Glaze server {info.version} · {hostOf(info.url)}</small></span>
        </div>
        {#if info.insecure}<p class="warnline"><Icon name="alert-triangle" size={14} /> Not encrypted in transit. Fine on your own network, not beyond it.</p>{/if}
        <Button variant="primary" full onclick={connected}>Continue</Button>
      {:else}
        <Button variant="primary" full type="submit" disabled={phase === 'checking' || !input.trim()}>{phase === 'checking' ? 'Checking…' : 'Connect'}</Button>
        <Button variant="secondary" full icon="search" onclick={() => (scanning = true)}>Scan Setup Code</Button>
      {/if}
      <Button variant="plain" full onclick={back}>Back</Button>
    </form>
  {:else if step === 'credentials'}
    <h2>Sign in</h2>
    <p class="where">
      <Icon name={dest.kind === 'glaze' ? 'server' : 'cloud'} size={14} />
      <span>{dest.name}{#if dest.url} · {hostOf(dest.url)}{/if}</span>
    </p>
    <form onsubmit={(e) => { e.preventDefault(); if (email.trim() && password) submitCredentials(); }}>
      <div class="fields">
        <label><span>Email</span>
          <input type="email" name="username" autocomplete="username" inputmode="email" autocapitalize="none" autocorrect="off" spellcheck="false" enterkeyhint="next" placeholder="Email" disabled={locked} bind:value={email} />
        </label>
        <label><span>Password</span>
          <input type="password" name="password" autocomplete="current-password" enterkeyhint="go" placeholder="Required" aria-invalid={!!error || undefined} disabled={locked} bind:value={password} />
        </label>
      </div>
      {#if ownerMode}
        <details class="help">
          <summary>Where do I find this?</summary>
          <p>The password the server printed the first time it started, or the one its owner set. To reset it, run <code>glaze admin owner set-password</code> on the server.</p>
        </details>
      {/if}
      {#if error}<p class="error" role="alert">{error}</p>{/if}
      <Button variant="primary" full type="submit" disabled={locked || !email.trim() || !password}>Continue</Button>
      <Button variant="plain" full onclick={back}>Back</Button>
    </form>
    {#if dest.accountLinks && dest.accountUrl}
      <p class="fine">No account? <a href={dest.accountUrl} target="_blank" rel="noreferrer">Create one</a> · <a href={dest.accountUrl} target="_blank" rel="noreferrer">Forgot password</a></p>
    {/if}
  {:else}
    <h2>Enter verification code</h2>
    {#if factor === 'totp'}
      <p>Open your authenticator app and enter the 6-digit code for {dest.name}.</p>
    {:else if smsSent}
      <p>We sent a 6-digit code to the phone ending in 42.</p>
    {:else}
      <p>This account uses a text message to verify it’s you. Glaze only sends the code when you ask.</p>
    {/if}
    <form onsubmit={(e) => { e.preventDefault(); if (code.length === 6) submitCode(); }}>
      {#if factor === 'sms' && !smsSent}
        <Button variant="primary" full icon="mail" onclick={() => (smsSent = true)}>Text Me a Code</Button>
      {:else}
        <div class="fields">
          <label><span>Code</span>
            <input type="text" name="code" autocomplete="one-time-code" inputmode="numeric" pattern="[0-9]*" maxlength="6" enterkeyhint="go" placeholder="123456" aria-invalid={!!error || undefined} bind:value={code} />
          </label>
        </div>
        {#if error}<p class="error" role="alert">{error}</p>{/if}
        <Button variant="primary" full type="submit" disabled={code.length !== 6}>Verify and Sign In</Button>
        {#if factor === 'sms'}<Button variant="plain" full onclick={() => (code = '')}>Text Me a New Code</Button>{/if}
      {/if}
      {#if otherFactor}<Button variant="plain" full onclick={() => useFactor(otherFactor)}>Use {factorName(otherFactor)} instead</Button>{/if}
      <Button variant="plain" full onclick={back}>Back</Button>
    </form>
  {/if}
</div>

{#if scanning}
  <div class="scanner" role="dialog" aria-modal="true" aria-label="Scan setup code">
    <div class="viewfinder" aria-hidden="true">
      <i class="c tl"></i><i class="c tr"></i><i class="c bl"></i><i class="c br"></i>
      <div class="qr">{#each Array(49) as _, n (n)}<b class:on={[0,1,2,4,6,7,9,10,12,14,16,17,18,20,22,24,26,28,30,31,32,34,36,38,40,42,44,46,47,48].includes(n)}></b>{/each}</div>
    </div>
    <p>Point the camera at the code the server printed when it first started.</p>
    <Button variant="primary" full onclick={scanned}>Simulate Scan</Button>
    <Button variant="plain" full onclick={() => (scanning = false)}>Cancel</Button>
  </div>
{/if}

<style>
  .signin { display: flex; flex-direction: column; align-items: center; text-align: center; gap: 8px; padding: 0 4px; }
  h2 { margin: 12px 0 0; font-size: 28px; font-weight: 700; line-height: 1.15; }
  p { margin: 0; color: var(--text-2); font-size: 15px; }
  form { display: flex; flex-direction: column; gap: 12px; width: 100%; margin-top: 16px; text-align: left; }
  .options { display: flex; flex-direction: column; gap: 8px; width: 100%; margin-top: 12px; text-align: left; }
  .fields { background: var(--bg-group); border-radius: 12px; overflow: hidden; }
  label { display: flex; align-items: center; gap: 12px; padding: 0 16px; min-height: 48px; }
  label + label { box-shadow: inset 0 .5px 0 var(--separator); }
  label span { width: 78px; flex: none; font-size: 17px; }
  input { flex: 1; min-width: 0; border: 0; background: transparent; outline: none; color: var(--text); font-size: 17px; font-family: inherit; padding: 12px 0; }
  input::placeholder { color: var(--text-3); }
  label:focus-within { background: var(--bg-selected); }
  .fine { font-size: 13px; margin-top: 4px; }
  .where { display: flex; align-items: center; gap: 6px; font-size: 15px; }
  .error { color: var(--error); font-size: 13px; }
  .warnline { display: flex; gap: 6px; align-items: center; color: var(--warn, var(--text-2)); font-size: 13px; }
  .found { display: flex; gap: 12px; align-items: center; padding: 12px 16px; border-radius: 12px; background: var(--bg-group); color: var(--ok, var(--accent)); }
  .found span { display: flex; flex-direction: column; color: var(--text); font-size: 17px; }
  .found small { color: var(--text-2); font-size: 13px; }
  .note { display: flex; flex-direction: column; gap: 4px; padding: 12px 16px; border-radius: 12px; background: var(--bg-group); font-size: 13px; color: var(--text-2); }
  .note strong { color: var(--text); font-size: 15px; }
  .note code { font-family: ui-monospace, monospace; font-size: 11px; word-break: break-all; color: var(--text); margin-top: 4px; }
  .help { font-size: 13px; color: var(--text-2); padding: 0 4px; }
  .help summary { color: var(--accent); }
  .help p { margin-top: 6px; line-height: 1.4; font-size: 13px; }
  .help code { font-family: ui-monospace, monospace; color: var(--text); }
  a { color: var(--accent); text-decoration: none; }

  /* QR scanner mock: a full-screen camera cover. */
  .scanner { position: absolute; inset: 0; z-index: 30; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 14px; padding: 40px 28px; background: #0b0b0d; color: #fff; text-align: center; }
  .scanner p { color: rgba(255,255,255,.75); }
  .scanner :global(.g-btn.plain) { color: #fff; }
  .viewfinder { position: relative; width: 220px; height: 220px; display: grid; place-items: center; margin-bottom: 8px; }
  .c { position: absolute; width: 36px; height: 36px; border: 4px solid #fff; border-radius: 6px; }
  .tl { top: 0; left: 0; border-right: 0; border-bottom: 0; }
  .tr { top: 0; right: 0; border-left: 0; border-bottom: 0; }
  .bl { bottom: 0; left: 0; border-right: 0; border-top: 0; }
  .br { bottom: 0; right: 0; border-left: 0; border-top: 0; }
  .qr { display: grid; grid-template-columns: repeat(7, 1fr); width: 112px; height: 112px; gap: 2px; opacity: .55; }
  .qr b { background: transparent; border-radius: 1px; }
  .qr b.on { background: #fff; }
</style>
