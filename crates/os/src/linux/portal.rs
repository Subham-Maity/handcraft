//! XDG Desktop Portal helpers for Wayland global shortcuts.

use std::process::{Command, Stdio};

/// Checks whether `org.freedesktop.portal.Desktop` is available on the session bus.
pub fn is_portal_available() -> bool {
    Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.DBus.Peer.Ping",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}
