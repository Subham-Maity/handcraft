//! OS adapter error types.

use handcraft_core::autostart::AutostartError;
use handcraft_core::bridge::BridgeError;
use handcraft_core::hardware::HardwareError;
use handcraft_core::secret_vault::VaultError;
use thiserror::Error;

/// Errors raised by OS-specific adapters.
#[derive(Debug, Error)]
pub enum OsError {
    /// Text bridge failure.
    #[error(transparent)]
    Bridge(#[from] BridgeError),

    /// Autostart configuration failure.
    #[error(transparent)]
    Autostart(#[from] AutostartError),

    /// Secret vault failure.
    #[error(transparent)]
    Vault(#[from] VaultError),

    /// Hardware probe failure.
    #[error(transparent)]
    Hardware(#[from] HardwareError),

    /// Failed to resolve the application data directory.
    #[error("Could not resolve data directory: {0}")]
    DataDir(String),

    /// Current operating system is not yet supported.
    #[error("Unsupported operating system.")]
    UnsupportedPlatform,
}
