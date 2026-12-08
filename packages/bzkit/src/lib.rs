//! bzkit — the Backblaze personal-backup protocol core, ported from
//! `packages/BackblazeKit/Sources/BackblazeKit`. Cross-platform (Windows / macOS / Linux):
//! the codec and crypto use pure-Rust crates with no OS-specific dependency.
//!
//! * [`livewire`] — the capture-validated `bz_many_files_2` / `bzff32x` codec, JAMCRC
//!   trailer, fguid, chunk planning, XML and multipart helpers, SHA-1.
//! * [`pack`] — protocol-faithful upload planning (chunking, consecutive fileIds, batch
//!   budget, lead-entry type digit) and chunk seal/open.
//! * [`crypto`] — AES-128-CBC (FEK), RSA-2048 OAEP(SHA-1) seal/unseal, PKCS#1 PEM.
//! * [`live_client`] — the async production flow (auth → register → session → upload),
//!   over `reqwest`. Behind the `net` feature (on by default).
//! * [`bzftp`] — the restore (download) side: `bzftp` framing decoder and the Zip-restore
//!   URL parser (ported from `packages/protocol-ts/src/bzftp.ts`).

pub mod bzftp;
pub mod crypto;
pub mod error;
pub mod livewire;
pub mod pack;

#[cfg(feature = "net")]
pub mod live_client;

pub use error::{BzError, Result};
