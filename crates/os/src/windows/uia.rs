//! Windows UI Automation helpers running on the dedicated `hc-bridge` thread.

use handcraft_core::bridge::{BridgeError, ScreenRect};
use uiautomation::patterns::{UITextPattern, UIValuePattern};
use uiautomation::{UIAutomation, UIElement};

/// Result of inspecting the currently focused element via UI Automation.
pub struct UiaFocusInfo {
    /// Selected text if `TextPattern` returned a non-empty selection.
    pub selected_text: Option<String>,
    /// Caret or enclosing bounding rectangle in physical pixels.
    pub anchor: Option<ScreenRect>,
    /// Whether the control appears read-only.
    pub read_only: bool,
    /// UIA runtime ID of the focused element, if available.
    pub runtime_id: Option<Vec<i32>>,
}

/// Creates a `UIAutomation` instance on the current MTA thread.
pub fn init_uiautomation() -> Result<UIAutomation, BridgeError> {
    UIAutomation::new_direct().map_err(|e| BridgeError::Os(format!("UIAutomation init: {e}")))
}

/// Queries the focused element for password status, selection text, anchor rect, read-only, and runtime ID.
pub fn inspect_focused(uia: &UIAutomation) -> Result<UiaFocusInfo, BridgeError> {
    let element = uia
        .get_focused_element()
        .map_err(|e| BridgeError::Os(format!("get_focused_element: {e}")))?;

    if element.is_password().unwrap_or(false) {
        return Err(BridgeError::PasswordField);
    }

    let runtime_id = element.get_runtime_id().ok();
    let read_only = detect_read_only(uia, &element);

    let (selected_text, mut anchor) = match element.get_pattern::<UITextPattern>() {
        Ok(text_pat) => extract_text_selection(&text_pat),
        Err(_) => (None, None),
    };

    if anchor.is_none() {
        anchor = element_rect(&element);
    }

    Ok(UiaFocusInfo {
        selected_text,
        anchor,
        read_only,
        runtime_id,
    })
}

/// Checks whether the currently focused element still has `expected_runtime_id`.
pub fn focused_runtime_id_matches(uia: &UIAutomation, expected_runtime_id: &[i32]) -> bool {
    let Ok(element) = uia.get_focused_element() else {
        return false;
    };
    let Ok(actual) = element.get_runtime_id() else {
        return false;
    };
    actual == expected_runtime_id
}

fn extract_text_selection(text_pat: &UITextPattern) -> (Option<String>, Option<ScreenRect>) {
    let Ok(ranges) = text_pat.get_selection() else {
        return (None, None);
    };
    if ranges.is_empty() {
        return (None, None);
    }

    let mut combined = String::new();
    let mut anchor = None;
    for range in &ranges {
        if anchor.is_none()
            && let Ok(enclosing) = range.get_enclosing_element()
        {
            anchor = element_rect(&enclosing);
        }
        if let Ok(piece) = range.get_text(-1) {
            combined.push_str(&piece);
        }
    }

    let selected = if combined.is_empty() {
        None
    } else {
        Some(combined)
    };
    (selected, anchor)
}

fn element_rect(element: &UIElement) -> Option<ScreenRect> {
    let rect = element.get_bounding_rectangle().ok()?;
    let width = rect.get_width();
    let height = rect.get_height();
    if width <= 0 && height <= 0 {
        return None;
    }
    Some(ScreenRect {
        x: rect.get_left(),
        y: rect.get_top(),
        width: width.max(1),
        height: height.max(1),
    })
}

fn detect_read_only(_uia: &UIAutomation, element: &UIElement) -> bool {
    if let Ok(val_pat) = element.get_pattern::<UIValuePattern>()
        && let Ok(ro) = val_pat.is_readonly()
    {
        return ro;
    }

    false
}
