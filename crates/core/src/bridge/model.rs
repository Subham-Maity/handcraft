//! Types and trait for reading and replacing text in external applications.

use crate::text::UserText;

use super::error::BridgeError;

/// Rectangle in physical screen pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenRect {
    /// Left edge in physical pixels.
    pub x: i32,
    /// Top edge in physical pixels.
    pub y: i32,
    /// Width in physical pixels.
    pub width: i32,
    /// Height in physical pixels.
    pub height: i32,
}

/// Mechanism used to read the text from the target control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureMethod {
    /// Windows UI Automation `TextPattern`.
    Uia,
    /// Simulated Ctrl+C / Cmd+C via the clipboard.
    Clipboard,
    /// Linux AT-SPI accessibility bus.
    AtSpi,
    /// macOS Accessibility API.
    Ax,
}

/// Identifies the target control so replacement can restore focus and verify it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureTarget {
    /// Native window handle (`HWND`, `NSWindow` number, or X11 window id).
    pub window_id: u64,
    /// Target process ID.
    pub process_id: u32,
    /// UIA runtime ID when available, used to verify the same control is focused.
    pub element_runtime_id: Option<Vec<i32>>,
    /// `true` when we selected the whole field ourselves via Ctrl+A.
    pub selected_all: bool,
}

/// Text captured from the focused external control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedText {
    /// The captured text, including any outer whitespace.
    pub text: UserText,
    /// Target metadata for later replacement.
    pub target: CaptureTarget,
    /// Caret or selection bounding rectangle in physical pixels.
    pub anchor: Option<ScreenRect>,
    /// How the text was captured.
    pub method: CaptureMethod,
    /// Whether the target control is read-only.
    pub read_only: bool,
}

/// Reason why replacement fell back to copying to the clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyReason {
    /// Focus moved or the focused control changed before replacing.
    FocusChanged,
    /// The target window was closed before replacing.
    TargetClosed,
    /// The target control is read-only.
    ReadOnly,
    /// Direct replacement is unsupported on this platform/control.
    Unsupported,
}

/// Result of attempting to replace text in the target control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplaceOutcome {
    /// Text was pasted into the target control.
    Replaced,
    /// Replacement was not possible; text was copied to the clipboard instead.
    CopiedToClipboard {
        /// Why direct replacement could not proceed.
        reason: CopyReason,
    },
}

/// Blocking interface for reading and replacing text in the active application.
///
/// Implementations are `Send + Sync` (for example by owning a dedicated COM/OS thread)
/// and are called from `spawn_blocking` in the async runtime.
pub trait TextBridge: Send + Sync {
    /// Reads the selected text (or the whole field) from the focused control.
    fn capture(&self) -> Result<CapturedText, BridgeError>;

    /// Puts `replacement` in place of the captured text in the original control.
    fn replace(
        &self,
        target: &CaptureTarget,
        replacement: &str,
    ) -> Result<ReplaceOutcome, BridgeError>;

    /// Copies text to the clipboard (fallback when replace is impossible).
    fn copy_to_clipboard(&self, text: &str) -> Result<(), BridgeError>;
}
