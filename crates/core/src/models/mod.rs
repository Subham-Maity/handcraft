//! Model management, GGUF metadata parsing, and resumable downloads.

pub mod download;
pub mod error;
pub mod gguf;
pub mod installed;
pub mod job;
pub mod manager;

pub use download::{
    CurlDownloader, Downloader, build_curl_args, is_http_416, sha256_file_hex,
    validate_trusted_url, verify_sha256_and_finalize,
};
pub use error::ModelError;
pub use gguf::{GgufInfo, detect_prompt_format, read_gguf_metadata};
pub use installed::{InstalledModel, SqliteInstalledModelStore};
pub use job::{DownloadJob, DownloadStatus, SqliteDownloadJobStore};
pub use manager::{DISK_SAFETY_MARGIN_BYTES, DefaultModelManager, ModelManager};
