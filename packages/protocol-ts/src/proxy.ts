// proxy.ts — make Node's global fetch honor the environment's HTTPS proxy.
// Node's built-in fetch (undici) ignores HTTPS_PROXY by default; a real app in
// a corporate/sandboxed network installs a proxy dispatcher. Imported for its
// side effect by entrypoints that may talk to the internet (validate, cli).
// CA trust comes from NODE_EXTRA_CA_CERTS, already set in this environment.

import { setGlobalDispatcher, EnvHttpProxyAgent } from 'undici';

if (process.env.HTTPS_PROXY || process.env.https_proxy || process.env.HTTP_PROXY) {
  setGlobalDispatcher(new EnvHttpProxyAgent());
}
