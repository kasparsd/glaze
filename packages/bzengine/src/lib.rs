//! bzengine — the low-CPU local backup engine, the reason this client exists.
//!
//! The stock client's CPU cost comes from its control loop (periodic full-tree walks, scheduled
//! re-hashing, a flat ever-growing file index), not from the protocol. This engine:
//!
//! * [`watch`] — kernel change feeds (ReadDirectoryChangesW / FSEvents / inotify); idle ≈ 0 CPU.
//! * [`index`] — SQLite (WAL) dirty gate: "changed?" is one indexed stat lookup, no content read.
//! * [`scan`] — a one-time reconcile walk; only touched-but-uploaded files are re-hashed.
//! * [`upload`] — budgeted batch planning, parallel sealing, all-chunks-or-nothing commit, and
//!   verified restore from sealed per-file keys.
//! * [`excludes`] — the stock client's rule shape plus user globs.
//!
//! The core index and filesystem operations are offline. The backup pass uses bzkit for transport.

pub mod app;

/// This engine's version: the Cargo version, plus `+<build>` when built with `GLAZE_BUILD` set
/// (the app's `CFBundleVersion`, `apps/glaze-macos/scripts/build-app.sh`). The daemon records it
/// in `daemon.json` and `status --json` reports both, so the app can tell a daemon still running
/// an older binary after an update (docs/approach/app-updates.md#daemon-handover).
#[must_use]
pub fn version() -> &'static str {
    static V: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    V.get_or_init(|| match option_env!("GLAZE_BUILD") {
        Some(b) if !b.is_empty() => format!("{}+{b}", env!("CARGO_PKG_VERSION")),
        _ => env!("CARGO_PKG_VERSION").to_string(),
    })
}
pub mod backup;
pub mod bzdone;
pub mod catalog;
pub mod daemon;
pub mod drives;
pub mod error;
pub mod excludes;
pub mod failpoint;
pub mod flight;
pub mod index;
pub mod inherit;
pub mod logfile;
pub mod machine;
pub mod perm;
pub mod privacy;
pub mod profile;
pub mod publish;
pub mod recovery;
pub mod restore_write;
pub mod resume;
pub mod scan;
pub mod service;
pub mod status;
pub mod targets;
pub mod upload;
pub mod verify;
pub mod volumes;
pub mod watch;

pub use error::{Error, Result};
