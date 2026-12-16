//! macOS OS adapters.

use std::path::Path;
use std::sync::Arc;

pub mod autostart;
pub mod ax;
pub mod bridge;
pub mod clipboard;
pub mod input;
pub mod probe;
pub mod vault;

pub use autostart::MacosAutostart;
pub use bridge::MacosTextBridge;
pub use probe::MacosHardwareProbe;
pub use vault::MacosSecretVault;

use crate::{Adapters, OsError};

/// Builds the macOS adapter bundle.
pub(crate) fn adapters(_data_dir: &Path) -> Result<Adapters, OsError> {
    let bridge = Arc::new(MacosTextBridge::new());
    let autostart = Arc::new(MacosAutostart::new());
    let vault = Arc::new(MacosSecretVault::new());
    let probe = Arc::new(MacosHardwareProbe::new());
    Ok(Adapters {
        bridge,
        autostart,
        vault,
        configure_command: configure_background_command,
        configure_tokio_command: configure_tokio_background_command,
        probe: Some(probe),
    })
}

fn configure_background_command(_cmd: &mut std::process::Command, _low_priority: bool) {}

fn configure_tokio_background_command(_cmd: &mut tokio::process::Command, _low_priority: bool) {}
