# Emulator (`@glaze/emulator`)

A 1:1 local emulator of the Backblaze datacenter API — enough of the control and
storage surface to drive a real account → upload → restore cycle offline. Node 24,
no transpile step (native type stripping).

## Two tiers (as in the real architecture)

| Service | Stands in for | Port | `BZ_TIER` |
|---|---|---|---|
| `ca-cluster` | designated-authority control (`caNNN.backblaze.com`) | 8081 | `ca` |
| `b2-api` | B2 storage/vault + restore (`apiNNN.backblazeb2.com`) | 8082 | `b2` |
| `all-in-one` (dev profile) | everything in one process | 8080 | `all` |

The B2 tier validates `bz_v5` auth tokens against the CA tier via an internal
introspection call (`BZ_CA_INTROSPECT_URL`), mirroring the real split.

## Run

```bash
# from the repo root (npm workspaces)
npm run emulator            # docker-compose up, or `npm start -w @glaze/emulator`
npm run emulator:smoke      # account → PEK → fguid → filecheck → upload → restore

# or with Docker directly
docker compose up -d ca-cluster b2-api
curl -s localhost:8081/healthz && curl -s localhost:8082/healthz
```

## Layout

```
src/
  server.ts          tier router (BZ_TIER=ca|b2|all)
  routes/            control.ts (CA) · storage.ts + restore.ts (B2)
  lib/               bzformat.ts (bzff/bzcomb) · store.ts · auth.ts
scripts/smoke.ts     end-to-end account→upload→restore check
Dockerfile           node:24-alpine, runs .ts via native type-strip
```

> `lib/bzformat.ts` is the emulator's own container codec (an earlier stand-in),
> independent of the capture-validated production codec in
> [`packages/protocol-ts`](../../packages/protocol-ts). The emulator exists for
> offline client development; production behaviour is defined by
> [`docs/protocol/spec.md`](../../docs/protocol/spec.md).
