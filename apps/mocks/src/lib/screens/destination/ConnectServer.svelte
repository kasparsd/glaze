<script lang="ts">
  /**
   * Step 2, own server only: one "Server address" field. Connect asks the
   * server who it is (`GET /glaze/v1/info`) and shows its name and version
   * before anything secret is requested. Problems are answered here.
   *
   * Mock triggers: an address containing "down" is unreachable, "example.org"
   * is not a Glaze server, "http://" on a public address is refused,
   * "self-signed" asks to trust a certificate fingerprint.
   */
  import { onDestroy } from 'svelte';
  import { Button, Callout, Icon, TextField } from '../../ui';
  import { SELF_SIGNED_FINGERPRINT } from '../../model/fixtures';
  import { label, usePlatform } from '../../model/platform';
  import type { ServerInfo } from '../../model/types';

  let { address = '', onconnected, onback }: {
    /** Pre-filled, e.g. from a setup link. */
    address?: string;
    onconnected?: (info: ServerInfo) => void;
    onback?: () => void;
  } = $props();
  const p = usePlatform();

  // svelte-ignore state_referenced_locally
  let input = $state(address);
  let phase = $state<'idle' | 'checking' | 'trust' | 'found'>('idle');
  let error = $state<string | null>(null);
  let info = $state<ServerInfo | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => clearTimeout(timer));

  /** "backup.example.com" → https://backup.example.com; http:// is kept as typed. */
  function normalise(raw: string) {
    const t = raw.trim().replace(/\/+$/, '');
    return /^https?:\/\//i.test(t) ? t : `https://${t}`;
  }
  const hostOf = (url: string) => url.replace(/^https?:\/\//i, '').replace(/[:/].*$/, '');
  const isPrivate = (h: string) =>
    h === 'localhost' || h.endsWith('.localhost') || h.endsWith('.local') || /^127\./.test(h) ||
    /^10\./.test(h) || /^192\.168\./.test(h) || /^172\.(1[6-9]|2\d|3[01])\./.test(h) || h === '[::1]';

  function connect() {
    error = null;
    info = null;
    const url = normalise(input);
    const host = hostOf(url);
    const plain = /^http:\/\//i.test(url);
    if (plain && !isPrivate(host)) {
      error = `${host} is a public address, so Glaze won’t connect without encryption. Use https://.`;
      return;
    }
    phase = 'checking';
    timer = setTimeout(() => {
      const lower = url.toLowerCase();
      if (lower.includes('down')) { phase = 'idle'; error = `Can’t reach ${host}. Check the address, and that the server is running.`; return; }
      if (lower.includes('example.org')) { phase = 'idle'; error = `${host} isn’t a Glaze server.`; return; }
      info = { url, name: 'Home server', version: '0.9.2', insecure: plain || undefined };
      if (lower.includes('self-signed')) {
        info.fingerprint = SELF_SIGNED_FINGERPRINT;
        phase = 'trust';
      } else phase = 'found';
    }, 700);
  }

  function edit() {
    phase = 'idle';
    error = null;
    info = null;
  }
</script>

<div class="connect">
  <Icon name="server" size={40} />
  <h3>Connect to your server</h3>
  <p>Enter its address. Glaze checks it before asking for anything else.</p>

  <form class="form" onsubmit={(e) => { e.preventDefault(); if (phase === 'idle' && input.trim()) connect(); }}>
    <TextField
      label="Server address"
      placeholder="backup.example.com"
      name="server"
      autocomplete="url"
      inputmode="url"
      invalid={!!error}
      disabled={phase === 'checking'}
      bind:value={input}
      oninput={edit}
    />

    {#if error}<p class="error" role="alert">{error}</p>{/if}

    {#if phase === 'trust' && info}
      <Callout tone="warn" title="This server’s certificate isn’t from a public authority">
        Home servers often sign their own. Check that this fingerprint matches the one the server shows, then trust it. Glaze remembers it and warns you if it ever changes.
        <code class="fp">SHA-256 {info.fingerprint}</code>
        {#snippet actions()}
          <Button small variant="primary" onclick={() => (phase = 'found')}>{label(p, 'Trust this certificate')}</Button>
          <Button small onclick={edit}>{label(p, 'Cancel')}</Button>
        {/snippet}
      </Callout>
    {:else if phase === 'found' && info}
      <div class="found">
        <Icon name="check-circle" size={18} />
        <span><strong>{info.name}</strong><small>Glaze server {info.version} · {hostOf(info.url)}</small></span>
      </div>
      {#if info.insecure}
        <p class="warn"><Icon name="alert-triangle" size={13} /> Not encrypted in transit. Fine on your own network, not beyond it.</p>
      {/if}
      <Button variant="primary" full onclick={() => onconnected?.(info!)}>{label(p, 'Continue')}</Button>
    {:else}
      <Button variant="primary" full type="submit" disabled={phase === 'checking' || !input.trim()}>{phase === 'checking' ? 'Checking…' : label(p, 'Connect')}</Button>
    {/if}
    {#if onback}<Button variant="plain" full onclick={onback}>{label(p, 'Back')}</Button>{/if}
  </form>
</div>

<style>
  .connect { display: flex; flex-direction: column; align-items: center; text-align: center; gap: 8px; padding: 24px 16px; max-width: 380px; margin: 0 auto; color: var(--accent); }
  h3 { margin: 8px 0 0; font-size: calc(var(--fs) + 5px); font-weight: 600; color: var(--text); }
  .connect > p { margin: 0; color: var(--text-2); }
  .form { display: flex; flex-direction: column; gap: 10px; width: 100%; margin-top: 12px; text-align: left; color: var(--text); }
  .error { margin: 0; color: var(--error); font-size: var(--fs-small); }
  .warn { margin: 0; display: flex; gap: 6px; align-items: center; color: var(--warn, var(--text-2)); font-size: var(--fs-small); }
  .found { display: flex; gap: 10px; align-items: center; padding: 10px 12px; border-radius: var(--r-md); background: var(--bg-group); color: var(--ok, var(--accent)); }
  .found span { display: flex; flex-direction: column; color: var(--text); }
  .found small { color: var(--text-2); font-size: var(--fs-small); }
  .fp { display: block; margin-top: 6px; font-family: ui-monospace, monospace; font-size: 11px; word-break: break-all; color: var(--text); }
</style>
