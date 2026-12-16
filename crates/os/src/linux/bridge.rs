//! Linux [`TextBridge`] implementation dispatching between Wayland, X11, and AT-SPI2.

use handcraft_core::bridge::{
    BridgeError, CaptureTarget, CapturedText, ReplaceOutcome, TextBridge,
};

use super::{atspi, wayland, x11};

/// Linux text capture and replacement bridge.
#[derive(Debug, Default)]
pub struct LinuxTextBridge;

impl LinuxTextBridge {
    /// Creates a new [`LinuxTextBridge`].
    pub fn new() -> Self {
        Self
    }
}

impl TextBridge for LinuxTextBridge {
    fn capture(&self) -> Result<CapturedText, BridgeError> {
        if let Some(captured) = atspi::try_capture()? {
            return Ok(captured);
        }
        if wayland::is_wayland_session() {
            return wayland::capture_from_clipboard();
        }
        if x11::is_x11_session() {
            return x11::capture_via_clipboard();
        }
        Err(BridgeError::Os(
            "no supported display server (Wayland or X11) detected".into(),
        ))
    }

    fn replace(
        &self,
        target: &CaptureTarget,
        replacement: &str,
    ) -> Result<ReplaceOutcome, BridgeError> {
        if wayland::is_wayland_session() {
            return wayland::replace_via_clipboard(replacement);
        }
        if x11::is_x11_session() {
            return x11::replace_via_clipboard(target, replacement);
        }
        Err(BridgeError::Os(
            "no supported display server (Wayland or X11) detected".into(),
        ))
    }

    fn copy_to_clipboard(&self, text: &str) -> Result<(), BridgeError> {
        if wayland::is_wayland_session() {
            return wayland::set_clipboard(text);
        }
        if x11::is_x11_session() {
            return x11::set_clipboard(text);
        }
        Err(BridgeError::Clipboard(
            "no supported display server (Wayland or X11) detected".into(),
        ))
    }
}
