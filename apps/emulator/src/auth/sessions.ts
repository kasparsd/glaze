// sessions.ts — resolving a token presented to the registration / control-plane endpoints.

import * as store from './store.ts';

/** `5_000-ct_1_…` (Backblaze's form) → the clientToken inside; anything else unchanged. */
function normalize(header: string): string {
  const m = /^5_\d{3}-(ct_1_.+)$/.exec(header);
  return m?.[1] ?? header;
}

function find(s: store.AuthState, header: string): store.Session | null {
  const t = normalize(header);
  for (const x of Object.values(s.sessions)) {
    if (x.stage === 'done' && (x.token === t || x.clientToken === t)) return x;
  }
  return null;
}

/** Registration: authToken or clientToken of a signed-in session that has not expired. */
export function accountForInstall(header: string | undefined): string | null {
  if (!header) return null;
  const x = find(store.read(), header);
  return x && x.expires >= Date.now() ? x.accountId : null;
}

/**
 * sync_host_info: the authToken a registered host keeps long-term. The TTL gates sign-in, not
 * refreshing write tokens, so an expired session is fine as long as the caller then checks that
 * its account owns the host.
 */
export function accountForSync(header: string | undefined): string | null {
  if (!header) return null;
  const s = store.read();
  const x = s.sessions[header];
  return x && x.stage === 'done' ? x.accountId : null;
}
