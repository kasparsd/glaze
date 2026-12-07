# backblaze-clone

A local **1:1 emulator** of the Backblaze Personal Backup datacenter API, and a
**modern Swift client** that speaks the same protocol with a far cheaper,
event-driven sync engine. Reverse-engineered from the macOS client
**v10.0.4.1082** (static analysis only — see `../Backblaze-Architecture-Map.md`).

> Not affiliated with or endorsed by Backblaze. For interoperability and
> research. The protocol wire format includes a documented stand-in where the
> real bytes were not recoverable statically (see each README's "Wire format").

```
backblaze-clone/
├── docker-compose.yml        two-tier emulator (ca-cluster + b2-api)
├── backend/                  TypeScript, Node 24 — the 1:1 API emulator
│   ├── src/
│   │   ├── server.ts         tier router (BZ_TIER=ca|b2|all)
│   │   ├── routes/           control.ts (CA) · storage.ts + restore.ts (B2)
│   │   └── lib/              bzformat.ts (bzff/bzcomb) · store.ts · auth.ts
│   ├── scripts/smoke.ts      end-to-end account→upload→restore check
│   └── Dockerfile            node:24-alpine, runs .ts via native type-strip
└── client-swift/             Swift (SwiftPM) — BackblazeKit + bzclient CLI
```

## Two tiers (fixed by the real architecture)

| Service | Stands in for | Port | `BZ_TIER` |
|---|---|---|---|
| `ca-cluster` | designated-authority control (`caNNN.backblaze.com`) | 8081 | `ca` |
| `b2-api` | B2 storage/vault + restore (`apiNNN.backblazeb2.com`) | 8082 | `b2` |
| `all-in-one` (dev profile) | everything in one process | 8080 | `all` |

The B2 tier validates `bz_v5` auth tokens against the CA tier via an internal
introspection call (`BZ_CA_INTROSPECT_URL`) — mirroring the real split where the
two tiers don't share storage.

## Quick start

```bash
# backend
docker compose up -d ca-cluster b2-api
curl -s localhost:8081/healthz && curl -s localhost:8082/healthz

# end-to-end smoke (account → PEK → fguid → filecheck → vault upload → restore)
cd backend && CA_URL=http://localhost:8081 B2_URL=http://localhost:8082 npm run smoke

# client (macOS, needs Swift toolchain) — see client-swift/README.md
cd ../client-swift && swift build && swift test
```

## Endpoints implemented (1:1 with the reconstructed protocol)

Control (CA): `clientversion.xml`, `create_account_in_group_and_add_backup_client`,
`authquery`, `hostkey`, `host_testimony`, `sync_host_info`, `set_pek`,
`get_fguids`, `get_hguids`.
Storage (B2): `filecheck`, `upload_to_vault`, `upload_bzcomb`,
`upload_batch_of_files[_to_server_chosen_vault]`, `bz_comb_inventory`,
`upload_metadata_archive`, `upload_backup_state_extras`, `ul_backup_state_extras`,
`b2_get_upload_url`.
Restore / migrate: `restoreinfo`, `myrestore_download`, `restorezipdownloadex`,
`cluster_restore`, the `inherit_backup_state_*` family, client-log + healing-log
uploads.

## What's deliberately different in the client

The backend is faithful to the real protocol; the **client engine is not a clone**.
It is event-driven (FSEvents), dirty-gated (SQLite `(inode,size,mtime,ctime)`),
and parallel-but-polite (bounded concurrency, `.utility` QoS) — directly
targeting the "Backblaze pegs my CPU" complaints. Details in
`client-swift/README.md`.
```
