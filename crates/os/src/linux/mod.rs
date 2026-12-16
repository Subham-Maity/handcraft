//! Linux OS adapters (X11, Wayland, AT-SPI, XDG autostart, Secret Service, `/proc`).

use std::path::Path;
use std::sync::Arc;

pub mod atspi;
pub mod autostart;
pub mod bridge;
pub mod portal;
pub mod probe;
pub mod vault;
pub mod wayland;
pub mod x11;

pub use autostart::LinuxAutostart;
pub use bridge::LinuxTextBridge;
pub use probe::LinuxHardwareProbe;
pub use vault::LinuxSecretVault;

use crate::{Adapters, OsError};

/// Builds the Linux adapter bundle.
pub(crate) fn adapters(data_dir: &Path) -> Result<Adapters, OsError> {
    let bridge = Arc::new(LinuxTextBridge::new());
    let autostart = Arc::new(LinuxAutostart::new());
    let vault = Arc::new(LinuxSecretVault::new(data_dir));
    let probe = Arc::new(LinuxHardwareProbe::new());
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
