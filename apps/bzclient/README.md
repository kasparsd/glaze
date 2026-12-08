# bzclient (Rust)

The cross-platform backup client — one codebase for Windows, macOS and Linux. It
is built on the Rust packages [`bzkit`](../../packages/bzkit) (protocol codec,
crypto, HTTP) and [`bzengine`](../../packages/bzengine) (SQLite index, scan,
upload/restore, native watcher). Protocol: [`docs/protocol/spec.md`](../../docs/protocol/spec.md).

## Build

```bash
cargo build --release -p bzclient                 # host platform
# Windows cross-build (mingw configured in .cargo/config.toml):
rustup target add x86_64-pc-windows-gnu
cargo build --release -p bzclient --target x86_64-pc-windows-gnu
```

## Commands

```
bzclient [--data <dir>] [--threads <n>] <command>

  signin   register a host / refresh a session (--env production)
  scan     walk paths, update the dirty-gate index, queue changed files
  backup   scan + seal + upload changed files (restorable; keys kept locally)
  watch    event-driven backup: native watcher drives incremental uploads
  push     upload specific files
  status   index summary (tracked, pending, uploaded, rejected)
```

Global `--data` (or `BZCLIENT_DATA`) sets the state directory; `--threads`
defaults to cores − 1. Upload verbs take `--dry-run`, `--max-batch-bytes` and
`--max-failures`.

## Notes

- Each file is encrypted with its own AES-128-CBC key, sealed to the host RSA
  public key and stored in the local index — the client owns restore.
- Upload payloads are framed `flag + IV + ciphertext + 0x71`; the decoders are
  strict and never panic on hostile input.
- Byte identity with the TS and Swift implementations is enforced by the shared
  [`conformance`](../../conformance) vectors (`cargo test -p bzkit --test conformance`).
