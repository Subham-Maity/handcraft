//! `WindowsTextBridge` implementation of `TextBridge` owning a dedicated COM MTA thread.

use std::sync::mpsc;
use std::time::Duration;

use handcraft_core::bridge::{
    BridgeError, CaptureMethod, CaptureTarget, CapturedText, CopyReason, ReplaceOutcome, TextBridge,
};
use handcraft_core::text::UserText;
use tracing::warn;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

use super::clipboard::{
    ClipboardSnapshot, read_unicode_text, sequence_number, wait_for_sequence_change,
    write_unicode_text,
};
use super::focus::{
    cursor_anchor_rect, focus_window_and_wait, foreground_external_window, gui_caret_rect,
    is_process_elevated_above_self, is_terminal_class, is_win32_edit_password, window_class_name,
};
use super::input::{send_ctrl_a, send_ctrl_c, send_ctrl_v, wait_for_modifiers_release};
use super::uia::{UiaFocusInfo, focused_runtime_id_matches, init_uiautomation, inspect_focused};

const DEFAULT_PASTE_SETTLE: Duration = Duration::from_millis(150);
const UIA_CALL_TIMEOUT: Duration = Duration::from_millis(300);

enum BridgeJob {
    Capture {
        reply: mpsc::Sender<Result<CapturedText, BridgeError>>,
    },
    Replace {
        target: CaptureTarget,
        replacement: String,
        settle: Duration,
        reply: mpsc::Sender<Result<ReplaceOutcome, BridgeError>>,
    },
    Copy {
        text: String,
        reply: mpsc::Sender<Result<(), BridgeError>>,
    },
}

/// Windows implementation of [`TextBridge`].
///
/// Owns a dedicated `hc-bridge` OS thread initialized with `COINIT_MULTITHREADED`.
pub struct WindowsTextBridge {
    tx: mpsc::Sender<BridgeJob>,
    paste_settle: Duration,
}

impl WindowsTextBridge {
    /// Spawns the `hc-bridge` COM MTA thread with default paste settle delay (150 ms).
    pub fn new() -> Result<Self, BridgeError> {
        Self::with_paste_settle(DEFAULT_PASTE_SETTLE)
    }

    /// Spawns the `hc-bridge` COM MTA thread with a custom paste settle delay (used by T0.3 probe).
    pub fn with_paste_settle(paste_settle: Duration) -> Result<Self, BridgeError> {
        let (tx, rx) = mpsc::channel::<BridgeJob>();
        let (init_tx, init_rx) = mpsc::channel::<Result<(), BridgeError>>();

        std::thread::Builder::new()
            .name("hc-bridge".to_string())
            .spawn(move || bridge_thread_loop(rx, init_tx))
            .map_err(|e| BridgeError::Os(format!("failed to spawn hc-bridge thread: {e}")))?;

        match init_rx.recv() {
            Ok(Ok(())) => Ok(Self { tx, paste_settle }),
            Ok(Err(err)) => Err(err),
            Err(_) => Err(BridgeError::Os(
                "hc-bridge thread exited before initialization".to_string(),
            )),
        }
    }
}

impl TextBridge for WindowsTextBridge {
    fn capture(&self) -> Result<CapturedText, BridgeError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(BridgeJob::Capture { reply: reply_tx })
            .map_err(|_| BridgeError::Os("hc-bridge thread stopped".to_string()))?;

        // Plan §11.2 step 9: time out waiting on UIA/capture if a target hangs.
        match reply_rx.recv_timeout(UIA_CALL_TIMEOUT + Duration::from_secs(2)) {
            Ok(res) => res,
            Err(_) => Err(BridgeError::Timeout("reading text from target app")),
        }
    }

    fn replace(
        &self,
        target: &CaptureTarget,
        replacement: &str,
    ) -> Result<ReplaceOutcome, BridgeError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(BridgeJob::Replace {
                target: target.clone(),
                replacement: replacement.to_string(),
                settle: self.paste_settle,
                reply: reply_tx,
            })
            .map_err(|_| BridgeError::Os("hc-bridge thread stopped".to_string()))?;

        reply_rx
            .recv()
            .map_err(|_| BridgeError::Os("hc-bridge thread stopped".to_string()))?
    }

    fn copy_to_clipboard(&self, text: &str) -> Result<(), BridgeError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(BridgeJob::Copy {
                text: text.to_string(),
                reply: reply_tx,
            })
            .map_err(|_| BridgeError::Os("hc-bridge thread stopped".to_string()))?;

        reply_rx
            .recv()
            .map_err(|_| BridgeError::Os("hc-bridge thread stopped".to_string()))?
    }
}

fn bridge_thread_loop(
    rx: mpsc::Receiver<BridgeJob>,
    init_tx: mpsc::Sender<Result<(), BridgeError>>,
) {
    // SAFETY: Initializing COM as MTA once on this dedicated thread.
    let hr = unsafe { CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32) };
    if hr < 0 {
        // Intentionally ignore: receiver only drops on init failure.
        let _ = init_tx.send(Err(BridgeError::Os(format!(
            "CoInitializeEx failed: 0x{hr:08x}"
        ))));
        return;
    }

    let uia = match init_uiautomation() {
        Ok(uia) => uia,
        Err(err) => {
            // Intentionally ignore: receiver only drops on init failure.
            let _ = init_tx.send(Err(err));
            // SAFETY: Matches `CoInitializeEx` above.
            unsafe {
                CoUninitialize();
            }
            return;
        }
    };

    // Intentionally ignore: receiver only drops if caller aborted.
    let _ = init_tx.send(Ok(()));

    while let Ok(job) = rx.recv() {
        match job {
            BridgeJob::Capture { reply } => {
                let res = handle_capture(&uia);
                // Intentionally ignore: caller may have timed out and dropped receiver.
                let _ = reply.send(res);
            }
            BridgeJob::Replace {
                target,
                replacement,
                settle,
                reply,
            } => {
                let res = handle_replace(&uia, &target, &replacement, settle);
                // Intentionally ignore: caller may have dropped receiver.
                let _ = reply.send(res);
            }
            BridgeJob::Copy { text, reply } => {
                let res = write_unicode_text(&text, false).map(|_| ());
                // Intentionally ignore: caller may have dropped receiver.
                let _ = reply.send(res);
            }
        }
    }

    // SAFETY: Matches `CoInitializeEx` above.
    unsafe {
        CoUninitialize();
    }
}

fn handle_capture(uia: &uiautomation::UIAutomation) -> Result<CapturedText, BridgeError> {
    let (hwnd, pid) = foreground_external_window()?;

    if is_process_elevated_above_self(pid)? {
        return Err(BridgeError::ElevatedTarget);
    }

    let class_name = window_class_name(hwnd);
    if is_terminal_class(&class_name) {
        return Err(BridgeError::UnsupportedTarget("terminal".to_string()));
    }

    if is_win32_edit_password(hwnd) {
        return Err(BridgeError::PasswordField);
    }

    let uia_info = match inspect_focused(uia) {
        Ok(info) => Some(info),
        Err(BridgeError::PasswordField) => return Err(BridgeError::PasswordField),
        Err(err) => {
            warn!(error = %err, "UIA inspect_focused failed, falling back to clipboard");
            None
        }
    };

    let (runtime_id, read_only, uia_anchor, uia_text) = match uia_info {
        Some(UiaFocusInfo {
            selected_text,
            anchor,
            read_only,
            runtime_id,
        }) => (runtime_id, read_only, anchor, selected_text),
        None => (None, false, None, None),
    };

    let anchor = uia_anchor
        .or_else(|| gui_caret_rect(hwnd))
        .or_else(cursor_anchor_rect);

    if let Some(text) = uia_text
        && !text.trim().is_empty()
    {
        return Ok(CapturedText {
            text: UserText::new(text),
            target: CaptureTarget {
                window_id: hwnd as usize as u64,
                process_id: pid,
                element_runtime_id: runtime_id,
                selected_all: false,
            },
            anchor,
            method: CaptureMethod::Uia,
            read_only,
        });
    }

    // Step 6: Clipboard fallback (selection first, then Ctrl+A if still empty).
    let (text, selected_all) = capture_via_clipboard()?;
    if text.trim().is_empty() {
        return Err(BridgeError::EmptyText);
    }

    Ok(CapturedText {
        text: UserText::new(text),
        target: CaptureTarget {
            window_id: hwnd as usize as u64,
            process_id: pid,
            element_runtime_id: runtime_id,
            selected_all,
        },
        anchor,
        method: CaptureMethod::Clipboard,
        read_only,
    })
}

fn capture_via_clipboard() -> Result<(String, bool), BridgeError> {
    let snapshot = ClipboardSnapshot::capture()?;
    let result = (|| {
        wait_for_modifiers_release();
        let before = sequence_number();
        if !send_ctrl_c() {
            return Err(BridgeError::Os("SendInput Ctrl+C failed".to_string()));
        }

        let mut text = if wait_for_sequence_change(before) {
            read_unicode_text()?.unwrap_or_default()
        } else {
            String::new()
        };

        let mut selected_all = false;
        if text.trim().is_empty() {
            // Plan §11.2 step 6 / Q2 option A: select the whole field and copy again.
            if send_ctrl_a() {
                std::thread::sleep(Duration::from_millis(20));
                let before_all = sequence_number();
                if send_ctrl_c() && wait_for_sequence_change(before_all) {
                    text = read_unicode_text()?.unwrap_or_default();
                    if !text.trim().is_empty() {
                        selected_all = true;
                    }
                }
            }
        }

        Ok((text, selected_all))
    })();

    if let Err(err) = snapshot.restore() {
        warn!(error = %err, "failed to restore clipboard after capture");
    }

    result
}

fn handle_replace(
    uia: &uiautomation::UIAutomation,
    target: &CaptureTarget,
    replacement: &str,
    settle: Duration,
) -> Result<ReplaceOutcome, BridgeError> {
    let hwnd = target.window_id as usize as HWND;
    if !focus_window_and_wait(hwnd) {
        write_unicode_text(replacement, false)?;
        return Ok(ReplaceOutcome::CopiedToClipboard {
            reason: CopyReason::FocusChanged,
        });
    }

    if let Some(ref expected_id) = target.element_runtime_id
        && !focused_runtime_id_matches(uia, expected_id)
    {
        write_unicode_text(replacement, false)?;
        return Ok(ReplaceOutcome::CopiedToClipboard {
            reason: CopyReason::FocusChanged,
        });
    }

    if target.selected_all {
        if !send_ctrl_a() {
            write_unicode_text(replacement, false)?;
            return Ok(ReplaceOutcome::CopiedToClipboard {
                reason: CopyReason::Unsupported,
            });
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    let snapshot = ClipboardSnapshot::capture()?;
    let seq_ours = write_unicode_text(replacement, true)?;

    if !send_ctrl_v() {
        // Intentionally ignore: best-effort clipboard restore before copying replacement.
        let _ = snapshot.restore();
        write_unicode_text(replacement, false)?;
        return Ok(ReplaceOutcome::CopiedToClipboard {
            reason: CopyReason::Unsupported,
        });
    }

    std::thread::sleep(settle);

    if sequence_number() == seq_ours
        && let Err(err) = snapshot.restore()
    {
        warn!(error = %err, "failed to restore clipboard after paste");
    }

    Ok(ReplaceOutcome::Replaced)
}
