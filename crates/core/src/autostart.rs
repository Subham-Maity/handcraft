//! OS autostart registration trait and error types.

use thiserror::Error;

/// Failure while reading or updating OS login autostart configuration.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AutostartError {
    /// Could not determine the current application executable path.
    #[error("Could not determine the application executable path: {0}")]
    ExecutablePath(String),

    /// An OS-level error occurred while reading or writing autostart settings.
    #[error("Could not update autostart setting: {0}")]
    Os(String),
}

/// Manages registering Handcraft to launch automatically on user login.
pub trait Autostart: Send + Sync {
    /// Returns `true` if Handcraft is currently registered to start on login.
    fn is_enabled(&self) -> Result<bool, AutostartError>;

    /// Enables or disables starting Handcraft on login (with `--tray`).
    fn set_enabled(&self, enabled: bool) -> Result<(), AutostartError>;
}
