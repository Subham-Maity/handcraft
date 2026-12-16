//! Errors for model catalog, downloads, and storage.

use thiserror::Error;

/// Failure while managing or downloading a model.
#[derive(Debug, Error)]
pub enum ModelError {
    /// The download URL is not an allowed Hugging Face pinned commit URL.
    #[error("Untrusted model URL: {0}")]
    UntrustedUrl(String),

    /// Not enough free disk space for the model plus safety margin.
    #[error("Not enough disk space (need {needed_bytes} bytes, have {available_bytes} bytes).")]
    InsufficientDiskSpace {
        /// Bytes required.
        needed_bytes: u64,
        /// Bytes available on the target volume.
        available_bytes: u64,
    },

    /// The user cancelled the download; the `.part` file is kept for resume.
    #[error("Download cancelled.")]
    Cancelled,

    /// Network or curl failure; the `.part` file is kept for resume.
    #[error("Download paused: {0}")]
    DownloadPaused(String),

    /// Downloaded size or SHA-256 checksum did not match the catalog.
    #[error("Download was corrupted. Please try again.")]
    Corrupted,

    /// GGUF header or metadata is invalid or unreadable.
    #[error("Invalid GGUF file: {0}")]
    InvalidGguf(String),

    /// GGUF chat template or architecture is not supported.
    #[error("Unsupported model prompt format: {0}")]
    UnsupportedFormat(String),

    /// Requested model was not found in the installed models store.
    #[error("Model not found: {0}")]
    NotFound(String),

    /// SQLite database error while managing installed models.
    #[error("Model database error: {0}")]
    Db(#[from] rusqlite::Error),

    /// Filesystem I/O error.
    #[error("File error: {0}")]
    Io(#[from] std::io::Error),
}
