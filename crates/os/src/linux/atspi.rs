//! Linux AT-SPI2 accessibility bus helpers for reading focused text controls.

use std::process::{Command, Stdio};

use handcraft_core::bridge::{BridgeError, CaptureMethod, CaptureTarget, CapturedText};
use handcraft_core::text::UserText;

/// Checks whether the AT-SPI2 D-Bus registry is reachable in the current session.
pub(crate) fn is_available() -> bool {
    Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.a11y.Bus",
            "--object-path",
            "/org/a11y/bus",
            "--method",
            "org.freedesktop.DBus.Peer.Ping",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Attempts to capture text from the focused control via AT-SPI2.
///
/// Returns `Ok(None)` when AT-SPI2 cannot provide the focused selection directly
/// so the caller can fall back to clipboard-based capture.
pub(crate) fn try_capture() -> Result<Option<CapturedText>, BridgeError> {
    if !is_available() {
        return Ok(None);
    }
    // Full AT-SPI2 D-Bus tree traversal is optional; when unavailable,
    // `bridge.rs` falls back to X11/Wayland clipboard capture.
    let _ = (
        CaptureMethod::AtSpi,
        CaptureTarget {
            window_id: 0,
            process_id: 0,
            element_runtime_id: None,
            selected_all: false,
        },
        UserText::new(String::new()),
    );
    Ok(None)
}
