//! bzkit — the Backblaze personal-backup protocol core, ported from
//! `packages/BackblazeKit/Sources/BackblazeKit`. Cross-platform (Windows / macOS / Linux):
//! the codec and crypto use pure-Rust crates with no OS-specific dependency.
//!
//! * [`livewire`] — the capture-validated `bz_many_files_2` / `bzff32x` codec, JAMCRC
//!   trailer, fguid, chunk planning, XML and multipart helpers, SHA-1.
//! * [`pack`] — upload planning and self-hosted chunk seal/open.
//! * [`native`] — Backblaze default-account chunk envelope writer.
//! * [`crypto`] — AES-128-CBC, self-hosted RSA-OAEP(SHA-1) key wrapping, PKCS#1 PEM.
//! * [`live_client`] — the async production flow (auth → register → session → upload),
//!   over `reqwest`. Behind the `net` feature (on by default).
//! * [`bzdone`] — the `bz_done` v5 backup-log line codec (conformance-checked).
//! * [`catalog`] — what a pass publishes besides the data: `bz_comb`, the state extras, the host
//!   testimony and the `filecheck` request (docs/protocol/spec.md section 9).
//! * [`bzftp`] — the restore (download) side: `bzftp` framing decoder and the Zip-restore
//!   URL parser (ported from `packages/protocol-ts/src/bzftp.ts`).

pub mod bzdone;
pub mod bzftp;
pub mod catalog;
pub mod crypto;
pub mod error;
pub mod livewire;
pub mod native;
pub mod pack;
pub mod redact;
pub mod restore;
pub mod volumes;

#[cfg(feature = "net")]
pub mod live_client;

pub use error::{BzError, Result};
