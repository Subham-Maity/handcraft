//! Typed errors for the suggestion cache.

use thiserror::Error;

/// Errors raised by the suggestion cache and its store.
#[derive(Debug, Error)]
pub enum CacheError {
    /// SQLite returned an error.
    #[error("Cache database error: {0}")]
    Db(#[from] rusqlite::Error),

    /// Filesystem I/O error while inspecting cache files.
    #[error("Cache file error: {0}")]
    Io(#[from] std::io::Error),

    /// A stored payload could not be decrypted (wrong key or corrupt row).
    #[error("Cached entry {0} could not be decrypted")]
    Decrypt(i64),

    /// The encryption key could not be loaded from the OS secret store.
    #[error("Could not load the cache key: {0}")]
    Key(String),
}
