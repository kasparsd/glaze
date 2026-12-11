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
pub mod backup;
pub mod bzdone;
pub mod catalog;
pub mod daemon;
pub mod drives;
pub mod error;
pub mod excludes;
pub mod index;
pub mod inherit;
pub mod logfile;
pub mod machine;
pub mod privacy;
pub mod profile;
pub mod publish;
pub mod recovery;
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
