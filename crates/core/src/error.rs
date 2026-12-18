//! Top-level error type aggregating feature errors across boundaries.

use thiserror::Error;

use crate::action::ActionError;
use crate::bridge::BridgeError;
use crate::cache::{CacheError, CryptoError};
use crate::db::DbError;
use crate::hardware::HardwareError;
use crate::inference::{ApiFailure, InferenceError};
use crate::models::ModelError;
use crate::secret_vault::VaultError;
use crate::settings::SettingsError;

/// Top-level error returned across feature boundaries in `handcraft-core`.
#[derive(Debug, Error)]
pub enum CoreError {
    /// Action or request validation failed.
    #[error(transparent)]
    Action(#[from] ActionError),

    /// OS text bridge failed.
    #[error(transparent)]
    Bridge(#[from] BridgeError),

    /// Inference worker or protocol failed.
    #[error(transparent)]
    Inference(#[from] InferenceError),

    /// Model catalog, download, or storage failed.
    #[error(transparent)]
    Model(#[from] ModelError),

    /// Cache payload encryption or decryption failed.
    #[error(transparent)]
    Crypto(#[from] CryptoError),

    /// OS secret vault access failed.
    #[error(transparent)]
    Vault(#[from] VaultError),

    /// SQLite database or migration failed.
    #[error(transparent)]
    Db(#[from] DbError),

    /// Persistent cache store failed.
    #[error(transparent)]
    Cache(#[from] CacheError),

    /// Application settings store failed.
    #[error(transparent)]
    Settings(#[from] SettingsError),

    /// Hardware probe or profile storage failed.
    #[error(transparent)]
    Hardware(#[from] HardwareError),
}

/// User-facing error message mapped from a [`CoreError`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserMessage {
    /// Short summary suitable for a card heading or toast title.
    pub title: &'static str,
    /// Actionable explanation shown to the user.
    pub detail: String,
    /// Whether retrying or user action can recover without reinstalling.
    pub recoverable: bool,
}

impl UserMessage {
    fn new(title: &'static str, detail: impl Into<String>, recoverable: bool) -> Self {
        Self {
            title,
            detail: detail.into(),
            recoverable,
        }
    }
}

/// Maps any [`CoreError`] to a user-facing [`UserMessage`].
pub fn user_message(err: &CoreError) -> UserMessage {
    match err {
        CoreError::Action(e) => action_message(e),
        CoreError::Bridge(e) => bridge_message(e),
        CoreError::Inference(e) => inference_message(e),
        CoreError::Model(e) => model_message(e),
        CoreError::Crypto(e) => crypto_message(e),
        CoreError::Vault(e) => vault_message(e),
        CoreError::Db(e) => db_message(e),
        CoreError::Cache(e) => cache_message(e),
        CoreError::Settings(e) => settings_message(e),
        CoreError::Hardware(e) => UserMessage::new("Hardware check failed", e.to_string(), true),
    }
}

fn action_message(err: &ActionError) -> UserMessage {
    match err {
        ActionError::EmptyText => {
            UserMessage::new("No text selected", "Select some text first.", true)
        }
        ActionError::TextTooLong { chars, max } => UserMessage::new(
            "Text too long",
            format!("Select up to {max} characters (you selected {chars})."),
            true,
        ),
        ActionError::MissingInstruction => {
            UserMessage::new("Instruction required", "Enter a rewrite instruction.", true)
        }
        ActionError::InstructionTooLong { chars, max } => UserMessage::new(
            "Instruction too long",
            format!("Instruction is too long ({chars} characters; maximum is {max})."),
            true,
        ),
    }
}

fn bridge_message(err: &BridgeError) -> UserMessage {
    match err {
        BridgeError::NoFocusedText => UserMessage::new(
            "No text box focused",
            "Click inside a text box and press the shortcut again.",
            true,
        ),
        BridgeError::PasswordField => UserMessage::new(
            "Password field",
            "Handcraft never reads password fields.",
            false,
        ),
        BridgeError::ElevatedTarget => UserMessage::new(
            "Administrator app",
            "Can't edit text in apps running as administrator.",
            false,
        ),
        BridgeError::UnsupportedTarget(kind) => {
            let detail = if kind.eq_ignore_ascii_case("terminal")
                || kind.eq_ignore_ascii_case("terminals")
            {
                "Terminals aren't supported.".to_owned()
            } else {
                format!("Target isn't supported: {kind}.")
            };
            UserMessage::new("Unsupported app", detail, false)
        }
        BridgeError::EmptyText => {
            UserMessage::new("No text selected", "Select some text first.", true)
        }
        BridgeError::TooLong { chars, max } => UserMessage::new(
            "Text too long",
            format!("Select up to {max} characters (you selected {chars})."),
            true,
        ),
        BridgeError::Timeout(op) => UserMessage::new(
            "Timed out",
            format!("Timed out while {op}. Try again."),
            true,
        ),
        BridgeError::Stale => UserMessage::new(
            "Text changed",
            "The text changed, so it was left alone.",
            true,
        ),
        BridgeError::Clipboard(reason) => UserMessage::new(
            "Clipboard error",
            format!("Could not access the clipboard: {reason}"),
            true,
        ),
        BridgeError::Os(reason) => UserMessage::new(
            "System error",
            format!("Could not read or update the text box: {reason}"),
            true,
        ),
    }
}

fn inference_message(err: &InferenceError) -> UserMessage {
    match err {
        InferenceError::WorkerMissing => UserMessage::new(
            "Worker missing",
            "Inference worker executable not found. Reinstall Handcraft to restore it.",
            false,
        ),
        InferenceError::LoadFailed(reason) => UserMessage::new(
            "Model couldn't be loaded",
            format!("Model file not found or couldn't be loaded: {reason}"),
            true,
        ),
        InferenceError::WorkerExited | InferenceError::WorkerCrashed(_) => UserMessage::new(
            "Model stopped",
            "The model stopped unexpectedly. Try again.",
            true,
        ),
        InferenceError::WorkerError { code, message } => UserMessage::new(
            "Inference error",
            format!("Inference error ({code}): {message}"),
            true,
        ),
        InferenceError::Io(io_err) => UserMessage::new(
            "Worker communication error",
            format!("Could not communicate with the model worker: {io_err}"),
            true,
        ),
        InferenceError::Protocol(reason) => UserMessage::new(
            "Worker protocol error",
            format!("Received an unexpected response from the model worker: {reason}"),
            true,
        ),
        InferenceError::Api(failure) => UserMessage::new(
            failure.short_label(),
            failure.to_string(),
            !matches!(failure, ApiFailure::InsecureUrl),
        ),
    }
}

fn model_message(err: &ModelError) -> UserMessage {
    match err {
        ModelError::UntrustedUrl(url) => UserMessage::new(
            "Untrusted model URL",
            format!("Download blocked for untrusted URL: {url}"),
            false,
        ),
        ModelError::InsufficientDiskSpace {
            needed_bytes,
            available_bytes,
        } => UserMessage::new(
            "Not enough disk space",
            format!(
                "Not enough disk space (need {} MB, have {} MB).",
                needed_bytes.div_ceil(1_048_576),
                available_bytes / 1_048_576,
            ),
            true,
        ),
        ModelError::Cancelled => UserMessage::new(
            "Download cancelled",
            "Download cancelled. You can resume it later.",
            true,
        ),
        ModelError::DownloadPaused(reason) => UserMessage::new(
            "Download paused",
            format!("Download paused ({reason}). Click Resume to continue."),
            true,
        ),
        ModelError::Corrupted => UserMessage::new(
            "Download corrupted",
            "Download was corrupted. Please try again.",
            true,
        ),
        ModelError::InvalidGguf(reason) => UserMessage::new(
            "Invalid model file",
            format!("Invalid GGUF model file: {reason}"),
            true,
        ),
        ModelError::UnsupportedFormat(format_name) => UserMessage::new(
            "Unsupported model format",
            format!("Unsupported model prompt format: {format_name}"),
            false,
        ),
        ModelError::NotFound(id) => {
            UserMessage::new("Model not found", format!("Model not found: {id}"), true)
        }
        ModelError::Db(db_err) => UserMessage::new(
            "Model database error",
            format!("Could not update installed models: {db_err}"),
            true,
        ),
        ModelError::Io(io_err) => UserMessage::new(
            "Model file error",
            format!("Could not access model files: {io_err}"),
            true,
        ),
    }
}

fn crypto_message(err: &CryptoError) -> UserMessage {
    match err {
        CryptoError::Random(reason) => UserMessage::new(
            "Encryption error",
            format!("Could not generate an encryption nonce: {reason}"),
            true,
        ),
        CryptoError::Encrypt => UserMessage::new(
            "Encryption error",
            "Could not encrypt the cached suggestion.",
            true,
        ),
        CryptoError::Decrypt => UserMessage::new(
            "Decryption error",
            "Could not decrypt the cached suggestion.",
            true,
        ),
        CryptoError::InvalidBlob => UserMessage::new(
            "Corrupted cache entry",
            "Cached suggestion data is malformed or truncated.",
            true,
        ),
    }
}

fn vault_message(err: &VaultError) -> UserMessage {
    match err {
        VaultError::Read(reason) => UserMessage::new(
            "Credential store error",
            format!("Could not read cache key from the OS credential store: {reason}"),
            true,
        ),
        VaultError::Write(reason) => UserMessage::new(
            "Credential store error",
            format!("Could not save cache key to the OS credential store: {reason}"),
            true,
        ),
        VaultError::Delete(reason) => UserMessage::new(
            "Credential store error",
            format!("Could not remove cache key from the OS credential store: {reason}"),
            true,
        ),
        VaultError::KeyGen(reason) => UserMessage::new(
            "Key generation error",
            format!("Could not generate a cache encryption key: {reason}"),
            true,
        ),
        VaultError::InvalidKeyLength(len) => UserMessage::new(
            "Invalid cache key",
            format!("Stored cache key has an invalid length ({len} bytes)."),
            true,
        ),
    }
}

fn db_message(err: &DbError) -> UserMessage {
    match err {
        DbError::Sqlite(sql_err) => {
            UserMessage::new("Database error", format!("Database error: {sql_err}"), true)
        }
        DbError::Io(io_err) => UserMessage::new(
            "Database file error",
            format!("Could not access the database file: {io_err}"),
            true,
        ),
        DbError::Corrupt(reason) => UserMessage::new(
            "Database corrupted",
            format!("Database integrity check failed: {reason}"),
            true,
        ),
        DbError::UnsupportedVersion { found, supported } => UserMessage::new(
            "Unsupported database version",
            format!("Database schema version {found} is newer than supported version {supported}."),
            false,
        ),
    }
}

fn cache_message(err: &CacheError) -> UserMessage {
    match err {
        CacheError::Db(sql_err) => UserMessage::new(
            "Cache database error",
            format!("Cache database error: {sql_err}"),
            true,
        ),
        CacheError::Io(io_err) => UserMessage::new(
            "Cache file error",
            format!("Could not access cache files: {io_err}"),
            true,
        ),
        CacheError::Decrypt(id) => UserMessage::new(
            "Cache decryption error",
            format!("Cached entry {id} could not be decrypted."),
            true,
        ),
        CacheError::Key(reason) => UserMessage::new(
            "Cache key error",
            format!("Could not load the cache encryption key: {reason}"),
            true,
        ),
    }
}

fn settings_message(err: &SettingsError) -> UserMessage {
    match err {
        SettingsError::Db(sql_err) => UserMessage::new(
            "Settings error",
            format!("Could not save or load settings: {sql_err}"),
            true,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_message_maps_every_bridge_inference_and_model_variant() {
        let cases: Vec<(CoreError, &'static str, &'static str, bool)> = vec![
            // BridgeError variants
            (
                BridgeError::NoFocusedText.into(),
                "No text box focused",
                "text box",
                true,
            ),
            (
                BridgeError::PasswordField.into(),
                "Password field",
                "Handcraft never reads password fields.",
                false,
            ),
            (
                BridgeError::ElevatedTarget.into(),
                "Administrator app",
                "Can't edit text in apps running as administrator.",
                false,
            ),
            (
                BridgeError::UnsupportedTarget("terminal".to_owned()).into(),
                "Unsupported app",
                "Terminals aren't supported.",
                false,
            ),
            (
                BridgeError::EmptyText.into(),
                "No text selected",
                "Select some text first.",
                true,
            ),
            (
                BridgeError::TooLong {
                    chars: 2500,
                    max: 2000,
                }
                .into(),
                "Text too long",
                "Select up to 2000 characters (you selected 2500).",
                true,
            ),
            (
                BridgeError::Timeout("reading selection").into(),
                "Timed out",
                "reading selection",
                true,
            ),
            (
                BridgeError::Clipboard("access denied".to_owned()).into(),
                "Clipboard error",
                "access denied",
                true,
            ),
            (
                BridgeError::Os("COM error".to_owned()).into(),
                "System error",
                "COM error",
                true,
            ),
            // InferenceError variants
            (
                InferenceError::WorkerMissing.into(),
                "Worker missing",
                "not found",
                false,
            ),
            (
                InferenceError::LoadFailed("missing.gguf".to_owned()).into(),
                "Model couldn't be loaded",
                "missing.gguf",
                true,
            ),
            (
                InferenceError::WorkerExited.into(),
                "Model stopped",
                "The model stopped unexpectedly. Try again.",
                true,
            ),
            (
                InferenceError::WorkerCrashed("segfault".to_owned()).into(),
                "Model stopped",
                "The model stopped unexpectedly. Try again.",
                true,
            ),
            (
                InferenceError::WorkerError {
                    code: "oom".to_owned(),
                    message: "out of memory".to_owned(),
                }
                .into(),
                "Inference error",
                "out of memory",
                true,
            ),
            (
                InferenceError::Io(std::io::Error::other("broken pipe")).into(),
                "Worker communication error",
                "broken pipe",
                true,
            ),
            (
                InferenceError::Protocol("bad json".to_owned()).into(),
                "Worker protocol error",
                "bad json",
                true,
            ),
            // ModelError variants
            (
                ModelError::UntrustedUrl("http://example.com/m.gguf".to_owned()).into(),
                "Untrusted model URL",
                "http://example.com/m.gguf",
                false,
            ),
            (
                ModelError::InsufficientDiskSpace {
                    needed_bytes: 2_000_000_000,
                    available_bytes: 500_000_000,
                }
                .into(),
                "Not enough disk space",
                "Not enough disk space",
                true,
            ),
            (
                ModelError::Cancelled.into(),
                "Download cancelled",
                "Download cancelled",
                true,
            ),
            (
                ModelError::DownloadPaused("network lost".to_owned()).into(),
                "Download paused",
                "Resume",
                true,
            ),
            (
                ModelError::Corrupted.into(),
                "Download corrupted",
                "Download was corrupted. Please try again.",
                true,
            ),
            (
                ModelError::InvalidGguf("bad magic".to_owned()).into(),
                "Invalid model file",
                "bad magic",
                true,
            ),
            (
                ModelError::UnsupportedFormat("unknown".to_owned()).into(),
                "Unsupported model format",
                "unknown",
                false,
            ),
            (
                ModelError::NotFound("qwen2.5-1.5b".to_owned()).into(),
                "Model not found",
                "qwen2.5-1.5b",
                true,
            ),
            (
                ModelError::Db(rusqlite::Error::InvalidQuery).into(),
                "Model database error",
                "Could not update installed models",
                true,
            ),
            (
                ModelError::Io(std::io::Error::other("permission denied")).into(),
                "Model file error",
                "permission denied",
                true,
            ),
        ];

        for (err, expected_title, expected_substr, expected_recoverable) in cases {
            let msg = user_message(&err);
            assert_eq!(msg.title, expected_title, "for error: {err:?}");
            assert!(
                msg.detail.contains(expected_substr),
                "expected {:?} to contain {:?} (for error: {err:?})",
                msg.detail,
                expected_substr
            );
            assert_eq!(msg.recoverable, expected_recoverable, "for error: {err:?}");
        }
    }
}
