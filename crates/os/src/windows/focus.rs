//! Foreground window, process elevation, terminal detection, and caret/cursor helpers.

use std::ffi::c_void;
use std::mem::size_of;
use std::time::{Duration, Instant};

use handcraft_core::bridge::{BridgeError, ScreenRect};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, IsValidSid,
    TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ES_PASSWORD, GUITHREADINFO, GWL_STYLE, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetGUIThreadInfo, GetWindowLongW, GetWindowThreadProcessId, SetForegroundWindow,
};

const FOREGROUND_POLL_INTERVAL: Duration = Duration::from_millis(10);
const FOREGROUND_WAIT_TIMEOUT: Duration = Duration::from_millis(300);

/// RAII guard for a Win32 `HANDLE`.
struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is a valid non-null Win32 handle owned by this guard.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

/// Returns the current foreground window handle, or `NoFocusedText` if none or if it belongs to us.
pub fn foreground_external_window() -> Result<(HWND, u32), BridgeError> {
    // SAFETY: `GetForegroundWindow` takes no pointers and is safe to call from any thread.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        return Err(BridgeError::NoFocusedText);
    }

    let mut pid: u32 = 0;
    // SAFETY: `hwnd` is non-null and `pid` is a valid out-pointer.
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid == 0 || pid == unsafe { GetCurrentProcessId() } {
        return Err(BridgeError::NoFocusedText);
    }

    Ok((hwnd, pid))
}

/// Returns the UTF-16 window class name for `hwnd`.
pub(crate) fn window_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: `buf` is a writable UTF-16 buffer of length 256.
    let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

/// Returns `true` if the window class is a known Windows terminal host.
pub fn is_terminal_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "ConsoleWindowClass" | "CASCADIA_HOSTING_WINDOW_CLASS"
    )
}

/// Checks whether `target_pid` has a strictly higher integrity level than the current process.
pub fn is_process_elevated_above_self(target_pid: u32) -> Result<bool, BridgeError> {
    let self_il = current_process_integrity_level()?;

    // SAFETY: `OpenProcess` with `PROCESS_QUERY_LIMITED_INFORMATION` is safe for any PID.
    let proc_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, target_pid) };
    if proc_handle.is_null() {
        let err = unsafe { GetLastError() };
        // ERROR_ACCESS_DENIED (5) on a protected/elevated process means higher privilege.
        if err == 5 {
            return Ok(true);
        }
        return Err(BridgeError::Os(format!(
            "OpenProcess failed with error {err}"
        )));
    }
    let _proc_guard = HandleGuard(proc_handle);

    let target_il = process_integrity_level(proc_handle)?;
    Ok(target_il > self_il)
}

fn current_process_integrity_level() -> Result<u32, BridgeError> {
    // SAFETY: `GetCurrentProcess` returns a pseudo-handle that does not need closing.
    let current = unsafe { GetCurrentProcess() };
    process_integrity_level(current)
}

fn process_integrity_level(process: HANDLE) -> Result<u32, BridgeError> {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: `process` is valid and `token` is a valid out-pointer.
    let ok = unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        if err == 5 {
            return Ok(u32::MAX);
        }
        return Err(BridgeError::Os(format!(
            "OpenProcessToken failed with error {err}"
        )));
    }
    let _token_guard = HandleGuard(token);

    let mut needed: u32 = 0;
    // SAFETY: Querying required buffer size with null buffer.
    unsafe {
        GetTokenInformation(
            token,
            TokenIntegrityLevel,
            std::ptr::null_mut(),
            0,
            &mut needed,
        );
    }
    if needed == 0 {
        return Err(BridgeError::Os(
            "GetTokenInformation returned zero size".to_string(),
        ));
    }

    let mut buffer = vec![0u8; needed as usize];
    // SAFETY: `buffer` has `needed` bytes allocated for `TOKEN_MANDATORY_LABEL`.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenIntegrityLevel,
            buffer.as_mut_ptr().cast::<c_void>(),
            needed,
            &mut needed,
        )
    };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        return Err(BridgeError::Os(format!(
            "GetTokenInformation failed with error {err}"
        )));
    }

    // SAFETY: `buffer` was populated by `GetTokenInformation(TokenIntegrityLevel)`.
    let label = unsafe { &*(buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()) };
    let sid = label.Label.Sid;
    if sid.is_null() || unsafe { IsValidSid(sid) } == 0 {
        return Err(BridgeError::Os("Invalid integrity SID".to_string()));
    }

    // SAFETY: `sid` is validated above.
    let count_ptr = unsafe { GetSidSubAuthorityCount(sid) };
    if count_ptr.is_null() {
        return Err(BridgeError::Os(
            "Missing SID sub-authority count".to_string(),
        ));
    }
    // SAFETY: `count_ptr` is non-null.
    let count = unsafe { *count_ptr };
    if count == 0 {
        return Err(BridgeError::Os("Empty SID sub-authority list".to_string()));
    }

    // SAFETY: `count - 1` is within `[0, count)`.
    let il_ptr = unsafe { GetSidSubAuthority(sid, u32::from(count - 1)) };
    if il_ptr.is_null() {
        return Err(BridgeError::Os(
            "Missing integrity sub-authority".to_string(),
        ));
    }
    // SAFETY: `il_ptr` is non-null.
    Ok(unsafe { *il_ptr })
}

/// Checks via Win32 `GetGUIThreadInfo` whether the focused control is a classic `Edit` with `ES_PASSWORD`.
pub(crate) fn is_win32_edit_password(hwnd: HWND) -> bool {
    let thread_id = unsafe { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) };
    if thread_id == 0 {
        return false;
    }

    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `cbSize` is initialized to `size_of::<GUITHREADINFO>()`.
    if unsafe { GetGUIThreadInfo(thread_id, &mut info) } == 0 || info.hwndFocus.is_null() {
        return false;
    }

    let class = window_class_name(info.hwndFocus);
    if !class.eq_ignore_ascii_case("Edit") {
        return false;
    }
    // SAFETY: `info.hwndFocus` is a valid HWND from `GetGUIThreadInfo`.
    let style = unsafe { GetWindowLongW(info.hwndFocus, GWL_STYLE) } as u32;
    (style & (ES_PASSWORD as u32)) != 0
}

/// Returns the caret rectangle in physical screen coordinates via `GetGUIThreadInfo`, if available.
pub(crate) fn gui_caret_rect(hwnd: HWND) -> Option<ScreenRect> {
    let thread_id = unsafe { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) };
    if thread_id == 0 {
        return None;
    }

    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `cbSize` is initialized.
    if unsafe { GetGUIThreadInfo(thread_id, &mut info) } == 0 {
        return None;
    }

    let caret_hwnd = if !info.hwndCaret.is_null() {
        info.hwndCaret
    } else if !info.hwndFocus.is_null() {
        info.hwndFocus
    } else {
        hwnd
    };

    let RECT {
        left,
        top,
        right,
        bottom,
    } = info.rcCaret;
    if left == 0 && top == 0 && right == 0 && bottom == 0 {
        return None;
    }

    let mut top_left = POINT { x: left, y: top };
    // SAFETY: `caret_hwnd` is a valid HWND and `top_left` is a valid `POINT`.
    if unsafe { ClientToScreen(caret_hwnd, &mut top_left) } == 0 {
        return None;
    }

    Some(ScreenRect {
        x: top_left.x,
        y: top_left.y,
        width: (right - left).max(1),
        height: (bottom - top).max(1),
    })
}

/// Returns a 1×1 screen rectangle at the current mouse cursor position.
pub fn cursor_anchor_rect() -> Option<ScreenRect> {
    let mut pt = POINT::default();
    // SAFETY: `pt` is a valid out-pointer.
    if unsafe { GetCursorPos(&mut pt) } == 0 {
        return None;
    }
    Some(ScreenRect {
        x: pt.x,
        y: pt.y,
        width: 1,
        height: 1,
    })
}

/// Restores focus to `hwnd` and waits up to 300 ms for it to become the foreground window.
pub(crate) fn focus_window_and_wait(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    // SAFETY: `SetForegroundWindow` is safe to call with any HWND.
    unsafe {
        SetForegroundWindow(hwnd);
    }
    let deadline = Instant::now() + FOREGROUND_WAIT_TIMEOUT;
    loop {
        if unsafe { GetForegroundWindow() } == hwnd {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(FOREGROUND_POLL_INTERVAL);
    }
}

#[cfg(test)]
mod tests {
    use super::is_terminal_class;

    #[test]
    fn terminal_class_detection_matches_known_hosts() {
        assert!(is_terminal_class("ConsoleWindowClass"));
        assert!(is_terminal_class("CASCADIA_HOSTING_WINDOW_CLASS"));
        assert!(!is_terminal_class("Notepad"));
        assert!(!is_terminal_class("Chrome_WidgetWin_1"));
    }
}
