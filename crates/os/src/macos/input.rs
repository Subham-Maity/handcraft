//! macOS simulated keyboard shortcuts (`Cmd+C`, `Cmd+A`, `Cmd+V`) via `osascript`.

use std::process::Command;

use handcraft_core::bridge::BridgeError;

/// Sends `Cmd+C` to the frontmost application.
pub fn send_cmd_c() -> Result<(), BridgeError> {
    send_cmd_key("c")
}

/// Sends `Cmd+A` to the frontmost application.
pub fn send_cmd_a() -> Result<(), BridgeError> {
    send_cmd_key("a")
}

/// Sends `Cmd+V` to the frontmost application.
pub fn send_cmd_v() -> Result<(), BridgeError> {
    send_cmd_key("v")
}

fn send_cmd_key(key: &str) -> Result<(), BridgeError> {
    let script =
        format!(r#"tell application "System Events" to keystroke "{key}" using command down"#);
    let output = Command::new("osascript")
        .args(["-e", &script])
        .output()
        .map_err(|err| BridgeError::Os(format!("osascript keystroke failed: {err}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(BridgeError::Os(format!(
            "Keystroke Cmd+{key} failed: {}",
            stderr.trim()
        )));
    }
    Ok(())
}
