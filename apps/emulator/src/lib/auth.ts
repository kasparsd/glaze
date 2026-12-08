// auth.ts — principal resolution shared by the storage/restore (B2) tier.
//
// In the real system the CA cluster is the identity authority and the B2 tier
// validates the bz_v5 auth token against it — the two tiers do NOT share a disk.
// We mirror that: resolve a token by (1) local store, else (2) an optional
// synchronous introspection call to the CA tier (BZ_CA_INTROSPECT_URL), else
// (3) a documented emulator fallback that trusts any well-formed bz_v5 token.

import type { Request } from 'express';
import * as store from './store.ts';

export interface Principal {
  accountId: string;
  token?: string;
  email?: string;
  region?: string;
  synthetic?: boolean;
}

export function extractToken(req: Request): string | null {
  return (req.get('x-bz-auth')
    || req.get('authorization')
    || (req.body as Record<string, unknown> | undefined)?.bz_v5_auth_token
    || (req.body as Record<string, unknown> | undefined)?.auth_token
    || null) as string | null;
}

const WELL_FORMED = /^bz_v5_[0-9a-f]{8,}$/i;

export function principalLocal(req: Request): store.Account | null {
  return store.accountByToken(extractToken(req));
}

export async function principal(req: Request): Promise<Principal | null> {
  const token = extractToken(req);
  if (!token) return null;

  const local = store.accountByToken(token);
  if (local) return local;

  const introspectUrl = process.env.BZ_CA_INTROSPECT_URL;
  if (introspectUrl) {
    try {
      const res = await fetch(`${introspectUrl}/internal/introspect?token=${encodeURIComponent(token)}`);
      if (res.ok) {
        const acct = (await res.json()) as Principal;
        if (acct && acct.accountId) return acct;
      }
      return null; // CA said no → reject
    } catch {
      // CA unreachable: fall through to the local-only fallback below.
    }
  }

  if (WELL_FORMED.test(token)) return { accountId: 'introspected', token, synthetic: true };
  return null;
}
