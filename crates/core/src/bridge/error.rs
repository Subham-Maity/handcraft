//! Errors returned by OS text bridge implementations.

use thiserror::Error;

/// Failure while capturing or replacing text in a target application.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum BridgeError {
    /// No external text control is currently focused (or our own window is focused).
    #[error("No text box is focused.")]
    NoFocusedText,

    /// The focused control is a password field.
    #[error("Handcraft never reads password fields.")]
    PasswordField,

    /// The target application is running with higher privileges (e.g., Administrator).
    #[error("Can't edit text in apps running as administrator.")]
    ElevatedTarget,

    /// The target window is an unsupported category such as a terminal.
    #[error("Target isn't supported: {0}.")]
    UnsupportedTarget(String),

    /// No text was selected and the field was empty.
    #[error("Select some text first.")]
    EmptyText,

    /// The captured text exceeds the maximum allowed character count.
    #[error("Select up to {max} characters (you selected {chars}).")]
    TooLong {
        /// Number of characters captured.
        chars: usize,
        /// Maximum allowed characters.
        max: usize,
    },

    /// An OS or UI Automation operation timed out.
    #[error("Timed out while {0}.")]
    Timeout(&'static str),

    /// The field changed since it was read, so nothing was edited.
    #[error("The text changed, so it was left alone.")]
    Stale,

    /// Clipboard read, write, or restore failed.
    #[error("Clipboard error: {0}")]
    Clipboard(String),

    /// An unexpected OS API error occurred.
    #[error("System error: {0}")]
    Os(String),
}
