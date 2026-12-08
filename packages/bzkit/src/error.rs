//! The one error type for the kit. Mirrors Swift's `BZError`.

#[derive(Debug, thiserror::Error)]
pub enum BzError {
    /// A wire-format violation (bad length, bad field, bad magic).
    #[error("format error: {0}")]
    Format(String),
    /// A cryptographic operation failed.
    #[error("crypto error: {0}")]
    Crypto(String),
    /// A protocol/API-level failure (bad HTTP status, `result != true`, …).
    #[error("api error: {0}")]
    Api(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, BzError>;
