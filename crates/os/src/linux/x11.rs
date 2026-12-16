//! Linux X11 clipboard and input helpers (`xclip`, `xdotool`).

use std::io::Write;
use std::process::{Command, Stdio};

use handcraft_core::bridge::{
    BridgeError, CaptureMethod, CaptureTarget, CapturedText, CopyReason, ReplaceOutcome,
};
use handcraft_core::text::UserText;

/// Returns `true` when running under an X11 session (`DISPLAY` is set).
pub(crate) fn is_x11_session() -> bool {
    std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
}

/// Reads the current X11 clipboard using `xclip`.
pub(crate) fn get_clipboard() -> Result<String, BridgeError> {
    let output = Command::new("xclip")
        .args(["-o", "-selection", "clipboard"])
        .output()
        .map_err(|err| BridgeError::Clipboard(format!("xclip read failed: {err}")))?;
    if !output.status.success() {
        return Ok(String::new());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Writes `text` to the X11 clipboard using `xclip`.
pub(crate) fn set_clipboard(text: &str) -> Result<(), BridgeError> {
    let mut child = Command::new("xclip")
        .args(["-i", "-selection", "clipboard"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| BridgeError::Clipboard(format!("xclip write failed: {err}")))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|err| BridgeError::Clipboard(format!("xclip stdin failed: {err}")))?;
    }
    let status = child
        .wait()
        .map_err(|err| BridgeError::Clipboard(format!("xclip wait failed: {err}")))?;
    if !status.success() {
        return Err(BridgeError::Clipboard("xclip exited with error".into()));
    }
    Ok(())
}

/// Captures the active window ID and selected text via `xdotool` + `xclip`.
pub(crate) fn capture_via_clipboard() -> Result<CapturedText, BridgeError> {
    let window_id = active_window_id().unwrap_or(0);
    let previous = get_clipboard().ok();

    send_key("ctrl+c")?;
    std::thread::sleep(std::time::Duration::from_millis(40));

    let captured = get_clipboard()?;
    if let Some(prev) = previous {
        let _ = set_clipboard(&prev);
    }

    if captured.is_empty() {
        return Err(BridgeError::EmptyText);
    }

    Ok(CapturedText {
        text: UserText::new(captured),
        target: CaptureTarget {
            window_id,
            process_id: 0,
            element_runtime_id: None,
            selected_all: false,
        },
        anchor: None,
        method: CaptureMethod::Clipboard,
        read_only: false,
    })
}

/// Replaces the selection in the target X11 window by pasting `replacement`.
pub(crate) fn replace_via_clipboard(
    target: &CaptureTarget,
    replacement: &str,
) -> Result<ReplaceOutcome, BridgeError> {
    if target.window_id != 0 {
        if let Some(current) = active_window_id() {
            if current != target.window_id {
                set_clipboard(replacement)?;
                return Ok(ReplaceOutcome::CopiedToClipboard {
                    reason: CopyReason::FocusChanged,
                });
            }
        }
    }

    let previous = get_clipboard().ok();
    set_clipboard(replacement)?;
    send_key("ctrl+v")?;
    std::thread::sleep(std::time::Duration::from_millis(40));
    if let Some(prev) = previous {
        let _ = set_clipboard(&prev);
    }
    Ok(ReplaceOutcome::Replaced)
}

fn active_window_id() -> Option<u64> {
    let output = Command::new("xdotool")
        .arg("getactivewindow")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u64>()
        .ok()
}

fn send_key(combo: &str) -> Result<(), BridgeError> {
    let status = Command::new("xdotool")
        .args(["key", "--clearmodifiers", combo])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|err| BridgeError::Os(format!("xdotool failed: {err}")))?;
    if !status.success() {
        return Err(BridgeError::Os("xdotool key exited with error".into()));
    }
    Ok(())
}
