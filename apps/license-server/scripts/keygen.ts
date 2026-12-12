// Creates a license signing key.
//   npm run keygen -- 2027a
// Prints the private JWK (for `wrangler secret put LICENSE_SIGNING_KEY`) and the public key
// (for LICENSE_PUBLIC_KEYS and the apps). Nothing is written to disk.
import { encodeBase64url, decodeBase64url } from '../src/base64url.ts';

const kid = process.argv[2] ?? `${new Date().getUTCFullYear()}a`;
if (!/^[a-z0-9-]{1,16}$/.test(kid)) throw new Error('kid: 1–16 of a-z, 0-9, -');

const pair = (await crypto.subtle.generateKey({ name: 'Ed25519' }, true, ['sign', 'verify'])) as CryptoKeyPair;
const jwk = await crypto.subtle.exportKey('jwk', pair.privateKey);
const publicKey = encodeBase64url(decodeBase64url(jwk.x ?? ''));

console.log(`kid: ${kid}

1. Private key. Store it as the Worker secret, then forget it (keep an offline copy only).
   The secret is this one JWK, or a JSON array of JWKs, newest first (when rotating, put this
   one first and keep the older ones after it):
   npx wrangler secret put LICENSE_SIGNING_KEY
   ${JSON.stringify({ kty: jwk.kty, crv: jwk.crv, d: jwk.d, x: jwk.x, kid })}

2. Public key. Add it to LICENSE_PUBLIC_KEYS in wrangler.jsonc and to every app's key table
   BEFORE the Worker starts signing with it:
   "${kid}": "${publicKey}"`);
