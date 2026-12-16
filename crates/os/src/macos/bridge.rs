//! macOS [`TextBridge`] implementation.

use std::thread;
use std::time::Duration;

use handcraft_core::bridge::{
    BridgeError, CaptureMethod, CaptureTarget, CapturedText, CopyReason, ReplaceOutcome, TextBridge,
};
use handcraft_core::text::UserText;

use super::{ax, clipboard, input};

const CLIPBOARD_SETTLE_DELAY: Duration = Duration::from_millis(80);

/// macOS text capture and replacement bridge.
#[derive(Debug, Default, Clone)]
pub struct MacosTextBridge;

impl MacosTextBridge {
    /// Creates a new [`MacosTextBridge`].
    pub fn new() -> Self {
        Self
    }
}

impl TextBridge for MacosTextBridge {
    fn capture(&self) -> Result<CapturedText, BridgeError> {
        let focused = ax::inspect_focused_element()?;
        if focused.process_id == std::process::id() {
            return Err(BridgeError::NoFocusedText);
        }

        let _guard = clipboard::ClipboardGuard::capture();
        clipboard::write_text("")?;
        input::send_cmd_c()?;
        thread::sleep(CLIPBOARD_SETTLE_DELAY);

        let mut text = clipboard::read_text()?;
        let mut selected_all = false;

        if text.is_empty() {
            input::send_cmd_a()?;
            thread::sleep(CLIPBOARD_SETTLE_DELAY);
            input::send_cmd_c()?;
            thread::sleep(CLIPBOARD_SETTLE_DELAY);
            text = clipboard::read_text()?;
            selected_all = true;
        }

        if text.is_empty() {
            return Err(BridgeError::EmptyText);
        }

        Ok(CapturedText {
            text: UserText::from(text),
            target: CaptureTarget {
                window_id: u64::from(focused.process_id),
                process_id: focused.process_id,
                element_runtime_id: None,
                selected_all,
            },
            anchor: None,
            method: CaptureMethod::Clipboard,
            read_only: false,
        })
    }

    fn replace(
        &self,
        target: &CaptureTarget,
        replacement: &str,
    ) -> Result<ReplaceOutcome, BridgeError> {
        let focused = match ax::inspect_focused_element() {
            Ok(elem) => elem,
            Err(BridgeError::PasswordField) => return Err(BridgeError::PasswordField),
            Err(_) => {
                clipboard::write_text(replacement)?;
                return Ok(ReplaceOutcome::CopiedToClipboard {
                    reason: CopyReason::FocusChanged,
                });
            }
        };

        if focused.process_id != target.process_id {
            clipboard::write_text(replacement)?;
            return Ok(ReplaceOutcome::CopiedToClipboard {
                reason: CopyReason::FocusChanged,
            });
        }

        let _guard = clipboard::ClipboardGuard::capture();
        clipboard::write_text(replacement)?;
        if target.selected_all {
            input::send_cmd_a()?;
            thread::sleep(CLIPBOARD_SETTLE_DELAY);
        }
        input::send_cmd_v()?;
        thread::sleep(CLIPBOARD_SETTLE_DELAY);

        Ok(ReplaceOutcome::Replaced)
    }

    fn copy_to_clipboard(&self, text: &str) -> Result<(), BridgeError> {
        clipboard::write_text(text)
    }
}
