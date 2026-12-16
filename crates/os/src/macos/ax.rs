//! macOS Accessibility (`AXUIElement` via `osascript` / System Events) helpers.

use std::process::Command;

use handcraft_core::bridge::BridgeError;

/// Metadata about the currently focused macOS application and UI element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusedElement {
    /// Frontmost application process ID.
    pub process_id: u32,
    /// AX role of the focused UI element, if available.
    pub role: Option<String>,
}

/// Queries the frontmost application PID and focused UI element role.
///
/// Returns `BridgeError::PasswordField` if the focused element has role `AXSecureTextField`.
pub fn inspect_focused_element() -> Result<FocusedElement, BridgeError> {
    let script = r#"
tell application "System Events"
    set frontApp to first application process whose frontmost is true
    set appPid to unix id of frontApp
    set elemRole to ""
    try
        set focusedElem to value of attribute "AXFocusedUIElement" of frontApp
        set elemRole to value of attribute "AXRole" of focusedElem
    end try
    return (appPid as text) & "|" & elemRole
end tell
"#;

    let output = Command::new("osascript")
        .args(["-e", script])
        .output()
        .map_err(|err| BridgeError::Os(format!("osascript failed: {err}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(BridgeError::Os(format!(
            "Accessibility query failed: {}",
            stderr.trim()
        )));
    }

    let raw = String::from_utf8_lossy(&output.stdout);
    let mut parts = raw.trim().splitn(2, '|');
    let pid_str = parts.next().unwrap_or_default().trim();
    let role_str = parts.next().unwrap_or_default().trim();

    let process_id = pid_str
        .parse::<u32>()
        .map_err(|err| BridgeError::Os(format!("Invalid frontmost PID '{pid_str}': {err}")))?;

    if role_str == "AXSecureTextField" {
        return Err(BridgeError::PasswordField);
    }

    let role = if role_str.is_empty() {
        None
    } else {
        Some(role_str.to_owned())
    };

    Ok(FocusedElement { process_id, role })
}
