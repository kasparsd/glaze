#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Kit(#[from] bzkit::BzError),
    #[error("index: {0}")]
    Db(#[from] rusqlite::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("exclude pattern: {0}")]
    Glob(#[from] globset::Error),
    #[error("watch: {0}")]
    Notify(#[from] notify::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    /// The `bz_done` log is wrong or must not be published as it is (see `bzdone`).
    #[error("bz_done: {0}")]
    BzDone(String),
    /// `bz_comb` can't be uploaded: its byte layout is not documented well enough to produce.
    #[error(
        "bz_comb upload is gated: its byte layout is unverified. Capture the official client's \
         upload_bzcomb first (docs/approach/protocol-parity.md, \"Capture still needed\")"
    )]
    BzCombUnverified,
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;
