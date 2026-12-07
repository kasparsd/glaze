# bzclient-ts — TypeScript Backblaze-protocol client & validator

An independent TypeScript implementation of the Backblaze backup protocol, used
to **validate the reconstructed protocol end-to-end** — the thing that actually
runs in CI here (the Swift client needs macOS). Node 24, no transpile step
(native type stripping). Same wire format and engine design as the Swift client.

## Run the validation

```bash
cd client-ts && npm install            # typescript + @types/node + undici (proxy)

# emulator must be up (from repo root): docker compose up -d ca-cluster b2-api
CA_URL=http://localhost:8081 B2_URL=http://localhost:8082 npm run validate
#   → 12 checks: codec round-trips, auth, set_pek, get_fguids,
#     filecheck(before=false), upload, filecheck(after=true = dedup), restore+decrypt

BZ_PROD=1 CA_URL=... B2_URL=... npm run validate   # + 8 read-only production checks
```

Latest run: **20/20 passing** (12 emulator + 8 production).

### What the production checks prove (read-only, no account created)
- `clientversion.xml` matches the reconstructed build `10.0.4.1082` and uses the
  real richer schema.
- Every reconstructed control endpoint **exists** on `ca000.backblaze.com`
  (correct status codes).
- A **random `bz_v5` token is rejected** (`bzlicense_status="none"`) — the
  handshake gets through the unauthenticated version gate and halts at auth,
  exactly as expected.

## CLI (same verbs as the Swift client)

```bash
node src/cli.ts signin --email you@example.test --host my-box --ca http://localhost:8081 --b2 http://localhost:8082
node src/cli.ts backup ~/Documents --ca http://localhost:8081 --b2 http://localhost:8082
node src/cli.ts watch  ~/Documents --ca http://localhost:8081 --b2 http://localhost:8082   # fs.watch, event-driven
node src/cli.ts status
node src/cli.ts restore --fguid <id> --out /tmp/recovered.bin
```

## Files
```
src/bzformat.ts     bzff / bzcomb codec (byte-identical to the emulator)
src/crypto.ts       AES-128-CBC FEK, RSA-2048 OAEP(SHA-1) seal/unseal, SHA-1
src/client.ts       DatacenterClient — one method per /api/* endpoint
src/index-store.ts  dirty-gate index via node:sqlite (replaces flat bzfileids.dat)
src/engine.ts       reconcile → dirty-gate → bounded-parallel hash/encrypt/dedup → bzcomb upload
src/watch.ts        fs.watch (recursive) event-driven change detection
src/proxy.ts        installs an undici proxy dispatcher so fetch honors HTTPS_PROXY
src/cli.ts          CLI (signin/backup/watch/status/restore)
src/validate.ts     the protocol validation suite (npm run validate[:prod])
```

## Design (same as Swift client, see ../client-swift/README.md)
Event-driven (fs.watch, no periodic full scans), dirty-gated
(`(inode,size,mtime,ctime)` in SQLite, no re-hashing unchanged files),
bounded-parallel hashing/encryption, server-side dedup via `/api/filecheck`.
Wire format is the documented stand-in (swap for the captured real layout to
talk to production's storage tier).
