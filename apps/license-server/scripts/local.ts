// Local testing at my.psss.localhost and psss.localhost (README, "Local").
//   npm run local:setup              writes .dev.vars with a fresh local signing key (once)
//   npm run local:license -- family  signs a license with that key, no checkout needed
// The local key is not a production key and must never be added to an app's shipped key table.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { decodeBase64url, encodeBase64url } from '../src/base64url.ts';
import { addDays, importSigningKey, signToken } from '../src/token.ts';

const PORT = 8787;
const PORTAL = `http://my.psss.localhost:${PORT}`;
const SITE = `http://psss.localhost:${PORT}`;
const DEV_VARS = new URL('../.dev.vars', import.meta.url);

function readDevVars(): Record<string, string> {
  if (!existsSync(DEV_VARS)) throw new Error('No .dev.vars yet: run `npm run local:setup` first.');
  const vars: Record<string, string> = {};
  for (const line of readFileSync(DEV_VARS, 'utf8').split('\n')) {
    const m = /^([A-Z_]+)='(.*)'$/.exec(line.trim());
    if (m) vars[m[1]!] = m[2]!;
  }
  return vars;
}

function appCommands(publicKeys: string): string {
  return `To point a Glaze build at it (off again with \`defaults delete net.glaze.app LicenseServerURL\`):
  defaults write net.glaze.app LicenseServerURL ${PORTAL}
  defaults write net.glaze.app LicenseLocalKeys '${publicKeys}'
For \`swift run\`: GLAZE_LICENSE_URL=${PORTAL} GLAZE_LICENSE_KEYS='${publicKeys}'`;
}

async function setup(): Promise<void> {
  if (existsSync(DEV_VARS)) {
    console.log(`.dev.vars already exists; leaving it as it is.\n\n${appCommands(readDevVars().LICENSE_PUBLIC_KEYS ?? '{}')}`);
    return;
  }
  const pair = (await crypto.subtle.generateKey({ name: 'Ed25519' }, true, ['sign', 'verify'])) as CryptoKeyPair;
  const jwk = await crypto.subtle.exportKey('jwk', pair.privateKey);
  const publicKeys = JSON.stringify({ dev: encodeBase64url(decodeBase64url(jwk.x ?? '')) });
  writeFileSync(DEV_VARS, `# Local only (npm run local:setup). Never deploy these values.
PUBLIC_URL='${PORTAL}'
SITE_URL='${SITE}'
LICENSE_SIGNING_KEY='${JSON.stringify({ kty: jwk.kty, crv: jwk.crv, d: jwk.d, x: jwk.x, kid: 'dev' })}'
LICENSE_PUBLIC_KEYS='${publicKeys}'
# A Stripe test-mode restricted key and the secret \`stripe listen\` prints; only needed for checkout.
STRIPE_KEY='rk_test_replace_me'
STRIPE_WEBHOOK_SECRET='whsec_replace_me'
`);
  console.log(`Wrote .dev.vars with a new local key "dev".

Next: npm run migrate:local && npm run dev, then open ${PORTAL}

${appCommands(publicKeys)}`);
}

async function license(plan: string, to: string, days: number): Promise<void> {
  const vars = readDevVars();
  const signer = await importSigningKey(vars.LICENSE_SIGNING_KEY ?? '');
  const now = Math.floor(Date.now() / 1000);
  const today = new Date(now * 1000).toISOString().slice(0, 10);
  const token = await signToken(
    { lid: `LOCAL${now}`, plan, products: ['backups'], seats: plan === 'family' ? 6 : 1, to, iat: now, pt: addDays(today, days) },
    signer,
  );
  console.log(`${token}

Page:  ${PORTAL}/license?apps=backups#${token}
Link:  glaze://license?token=${encodeURIComponent(token)}`);
}

const [command = 'setup', ...rest] = process.argv.slice(2);
if (command === 'setup') await setup();
else if (command === 'license') {
  // npm run local:license -- [plan] [days from today, negative for an ended one] [name]
  await license(rest[0] ?? 'personal', rest.slice(2).join(' ') || 'Local Tester', Number(rest[1] ?? 365));
} else throw new Error(`unknown command: ${command}`);
