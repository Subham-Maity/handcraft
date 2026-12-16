//! Linux Wayland clipboard helpers (`wl-paste`, `wl-copy`).

use std::io::Write;
use std::process::{Command, Stdio};

use handcraft_core::bridge::{
    BridgeError, CaptureMethod, CaptureTarget, CapturedText, CopyReason, ReplaceOutcome,
};
use handcraft_core::text::UserText;

/// Returns `true` when running under a Wayland session (`WAYLAND_DISPLAY` is set).
pub(crate) fn is_wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

/// Reads the current Wayland clipboard using `wl-paste`.
pub(crate) fn get_clipboard() -> Result<String, BridgeError> {
    let output = Command::new("wl-paste")
        .arg("--no-newline")
        .output()
        .map_err(|err| BridgeError::Clipboard(format!("wl-paste failed: {err}")))?;
    if !output.status.success() {
        return Ok(String::new());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Writes `text` to the Wayland clipboard using `wl-copy`.
pub(crate) fn set_clipboard(text: &str) -> Result<(), BridgeError> {
    let mut child = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| BridgeError::Clipboard(format!("wl-copy failed: {err}")))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|err| BridgeError::Clipboard(format!("wl-copy stdin failed: {err}")))?;
    }
    let status = child
        .wait()
        .map_err(|err| BridgeError::Clipboard(format!("wl-copy wait failed: {err}")))?;
    if !status.success() {
        return Err(BridgeError::Clipboard("wl-copy exited with error".into()));
    }
    Ok(())
}

/// Captures the current Wayland clipboard contents.
pub(crate) fn capture_from_clipboard() -> Result<CapturedText, BridgeError> {
    let text = get_clipboard()?;
    if text.is_empty() {
        return Err(BridgeError::EmptyText);
    }
    Ok(CapturedText {
        text: UserText::new(text),
        target: CaptureTarget {
            window_id: 0,
            process_id: 0,
            element_runtime_id: None,
            selected_all: false,
        },
        anchor: None,
        method: CaptureMethod::Clipboard,
        read_only: false,
    })
}

/// Wayland compositors restrict synthetic paste across windows; copies `replacement`
/// to the clipboard and reports [`CopyReason::Unsupported`].
pub(crate) fn replace_via_clipboard(replacement: &str) -> Result<ReplaceOutcome, BridgeError> {
    set_clipboard(replacement)?;
    Ok(ReplaceOutcome::CopiedToClipboard {
        reason: CopyReason::Unsupported,
    })
}
