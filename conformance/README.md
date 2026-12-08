# Conformance vectors

Byte-level test vectors that **every** implementation in this monorepo must reproduce exactly.
They are generated from the canonical TypeScript codec (`packages/protocol-ts`), which is itself
validated against real captured production traffic (see `docs/protocol/capture-log.md`).

| Implementation | Check |
|---|---|
| TypeScript (`packages/protocol-ts`) | `npm run conformance` |
| Rust (`packages/bzkit`) | `cargo test -p bzkit --test conformance` |
| Swift (`packages/BackblazeKit`) | `swift test --filter ConformanceTests` (in `packages/BackblazeKit`) |

CI runs all three, so protocol drift between apps fails the build instead of shipping.

## Workflow for a protocol change

1. Land the change in the canonical TS codec, with evidence in `docs/protocol/capture-log.md`
   and the normative rule in `docs/protocol/spec.md`.
2. `node conformance/generate.ts`, then review the vector diff.
3. Port it to every other implementation until each conformance check passes.

## Vectors

- `vectors/bzmany2-basic.json`: a two-chunk `bz_many_files_2` batch with upload-shaped payloads
  (flag + body + `0x71`). It covers the fguid layout, the `bzff32x` header, the lead-entry type digit,
  the JAMCRC trailer, the whole-chunk and index SHA-1, plus JAMCRC primitive values.
- `vectors/bzdone-v5.json`: `bz_done_YYYYMMDD_0.dat` version 5 lines, one per record kind (whole
  file, first and later part of a large file, reassembly, deletion, a non-ASCII path), each with
  its structured fields and encoded text, plus malformed lines every parser must refuse. The
  column order is from public parsers; the filler for columns no source shows is ASSUMED
  (`packages/protocol-ts/src/bzdone.ts`). The `bzmany2-*` checks skip it by name.
