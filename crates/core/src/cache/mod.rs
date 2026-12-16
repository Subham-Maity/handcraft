//! Local suggestion cache key derivation, encryption, and storage.

pub mod crypto;
pub mod error;
pub mod key;
pub mod service;
pub mod sqlite;
pub mod store;

pub use crypto::{CryptoError, derive_enc_key, open, seal};
pub use error::CacheError;
pub use key::{canonical, lookup_hash, normalize};
pub use service::{CacheRow, CacheService, DefaultCacheService};
pub use sqlite::SqliteCacheStore;
pub use store::{CacheEntryRow, CacheStore, CacheUsage, NewCacheEntry};
