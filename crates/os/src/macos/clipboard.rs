//! macOS clipboard read/write/restore helpers via `pbpaste` and `pbcopy`.

use std::io::Write;
use std::process::{Command, Stdio};

use handcraft_core::bridge::BridgeError;

/// Reads plain UTF-8 text from the macOS pasteboard.
pub fn read_text() -> Result<String, BridgeError> {
    let output = Command::new("pbpaste")
        .output()
        .map_err(|err| BridgeError::Clipboard(format!("pbpaste failed: {err}")))?;
    if !output.status.success() {
        return Err(BridgeError::Clipboard(
            "pbpaste returned non-zero".to_owned(),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Writes plain UTF-8 text to the macOS pasteboard.
pub fn write_text(text: &str) -> Result<(), BridgeError> {
    let mut child = Command::new("pbcopy")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|err| BridgeError::Clipboard(format!("pbcopy spawn failed: {err}")))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|err| BridgeError::Clipboard(format!("pbcopy write failed: {err}")))?;
    }

    let status = child
        .wait()
        .map_err(|err| BridgeError::Clipboard(format!("pbcopy wait failed: {err}")))?;
    if !status.success() {
        return Err(BridgeError::Clipboard(
            "pbcopy returned non-zero".to_owned(),
        ));
    }
    Ok(())
}

/// RAII guard that snapshots the macOS pasteboard and restores it on drop.
pub struct ClipboardGuard {
    previous: Option<String>,
}

impl ClipboardGuard {
    /// Snapshots the current pasteboard text.
    pub fn capture() -> Self {
        let previous = read_text().ok();
        Self { previous }
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        if let Some(prev) = self.previous.take() {
            let _ = write_text(&prev);
        }
    }
}
