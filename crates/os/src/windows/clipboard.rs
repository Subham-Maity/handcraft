//! Clipboard snapshot, restore, and exclusion-format helpers for Windows.

use std::ffi::c_void;
use std::ptr::{copy_nonoverlapping, null_mut};
use std::time::{Duration, Instant};

use handcraft_core::bridge::BridgeError;
use tracing::warn;
use windows_sys::Win32::Foundation::{GetLastError, GlobalFree, HGLOBAL};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use zeroize::Zeroize;

const CLIPBOARD_RETRIES: usize = 10;
const CLIPBOARD_RETRY_DELAY: Duration = Duration::from_millis(20);
const CLIPBOARD_CHANGE_TIMEOUT: Duration = Duration::from_millis(400);
const CLIPBOARD_CHANGE_POLL: Duration = Duration::from_millis(10);
const MAX_SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;

const CF_BITMAP: u32 = 2;
const CF_METAFILEPICT: u32 = 3;
const CF_PALETTE: u32 = 9;
const CF_UNICODETEXT: u32 = 13;
const CF_ENHMETAFILE: u32 = 14;
const CF_OWNERDISPLAY: u32 = 0x0080;
const CF_DSPTEXT: u32 = 0x0081;
const CF_DSPBITMAP: u32 = 0x0082;
const CF_DSPMETAFILEPICT: u32 = 0x0083;
const CF_DSPENHMETAFILE: u32 = 0x008E;
const CF_GDIOBJFIRST: u32 = 0x0300;
const CF_GDIOBJLAST: u32 = 0x03FF;

/// RAII guard for an open Win32 clipboard.
struct OpenClipboardGuard;

impl OpenClipboardGuard {
    fn open() -> Result<Self, BridgeError> {
        for attempt in 0..CLIPBOARD_RETRIES {
            // SAFETY: Passing null HWND associates the open clipboard with the current task.
            if unsafe { OpenClipboard(null_mut()) } != 0 {
                return Ok(Self);
            }
            if attempt + 1 < CLIPBOARD_RETRIES {
                std::thread::sleep(CLIPBOARD_RETRY_DELAY);
            }
        }
        let err = unsafe { GetLastError() };
        Err(BridgeError::Clipboard(format!(
            "OpenClipboard failed after retries (error {err})"
        )))
    }
}

impl Drop for OpenClipboardGuard {
    fn drop(&mut self) {
        // SAFETY: Matches a successful `OpenClipboard` call.
        unsafe {
            CloseClipboard();
        }
    }
}

/// RAII guard for a locked `HGLOBAL`.
struct GlobalLockGuard(HGLOBAL, *const c_void);

impl GlobalLockGuard {
    fn lock(handle: HGLOBAL) -> Option<Self> {
        if handle.is_null() {
            return None;
        }
        // SAFETY: `handle` is a non-null `HGLOBAL`.
        let ptr = unsafe { GlobalLock(handle) };
        if ptr.is_null() {
            None
        } else {
            Some(Self(handle, ptr))
        }
    }

    fn as_ptr(&self) -> *const c_void {
        self.1
    }
}

impl Drop for GlobalLockGuard {
    fn drop(&mut self) {
        // SAFETY: `self.0` was locked by `GlobalLock`.
        unsafe {
            GlobalUnlock(self.0);
        }
    }
}

#[derive(Clone)]
struct SavedFormat {
    format: u32,
    bytes: Vec<u8>,
}

impl Drop for SavedFormat {
    fn drop(&mut self) {
        self.bytes.zeroize();
    }
}

/// Snapshot of clipboard formats and raw bytes, zeroized on drop.
pub struct ClipboardSnapshot {
    formats: Vec<SavedFormat>,
}

impl ClipboardSnapshot {
    /// Captures all non-GDI clipboard formats up to 32 MiB in total.
    pub fn capture() -> Result<Self, BridgeError> {
        let _guard = OpenClipboardGuard::open()?;
        let mut formats = Vec::new();
        let mut total_bytes: usize = 0;

        let mut fmt = 0u32;
        loop {
            // SAFETY: Clipboard is open via `_guard`.
            fmt = unsafe { EnumClipboardFormats(fmt) };
            if fmt == 0 {
                break;
            }
            if is_skipped_format(fmt) {
                continue;
            }

            // SAFETY: Clipboard is open and `fmt` is an enumerated format.
            let handle = unsafe { GetClipboardData(fmt) };
            if handle.is_null() {
                continue;
            }

            let hglobal = handle as HGLOBAL;
            // SAFETY: `hglobal` is a clipboard `HGLOBAL` (GDI-handle formats were filtered out).
            let size = unsafe { GlobalSize(hglobal) };
            if size == 0 {
                continue;
            }
            if total_bytes.saturating_add(size) > MAX_SNAPSHOT_BYTES {
                warn!(
                    format_id = fmt,
                    size_bytes = size,
                    "skipping oversized clipboard format"
                );
                continue;
            }

            let Some(locked) = GlobalLockGuard::lock(hglobal) else {
                continue;
            };
            let mut bytes = vec![0u8; size];
            // SAFETY: `locked.as_ptr()` is valid for `size` bytes.
            unsafe {
                copy_nonoverlapping(locked.as_ptr().cast::<u8>(), bytes.as_mut_ptr(), size);
            }
            total_bytes += size;
            formats.push(SavedFormat { format: fmt, bytes });
        }

        Ok(Self { formats })
    }

    /// Restores the saved formats in their original order and zeroizes the snapshot.
    pub fn restore(mut self) -> Result<(), BridgeError> {
        let _guard = OpenClipboardGuard::open()?;
        // SAFETY: Clipboard is open.
        if unsafe { EmptyClipboard() } == 0 {
            let err = unsafe { GetLastError() };
            return Err(BridgeError::Clipboard(format!(
                "EmptyClipboard failed during restore (error {err})"
            )));
        }

        for item in self.formats.drain(..) {
            if let Err(err) = set_raw_format(item.format, &item.bytes) {
                warn!(format_id = item.format, error = %err, "failed to restore clipboard format");
            }
        }
        Ok(())
    }
}

/// Returns `true` for GDI-handle or owner-display formats that cannot be copied as `HGLOBAL` bytes.
pub fn is_skipped_format(format: u32) -> bool {
    matches!(
        format,
        CF_BITMAP
            | CF_METAFILEPICT
            | CF_PALETTE
            | CF_ENHMETAFILE
            | CF_OWNERDISPLAY
            | CF_DSPTEXT
            | CF_DSPBITMAP
            | CF_DSPMETAFILEPICT
            | CF_DSPENHMETAFILE
    ) || (CF_GDIOBJFIRST..=CF_GDIOBJLAST).contains(&format)
}

/// Returns the current Windows clipboard sequence number.
pub fn sequence_number() -> u32 {
    // SAFETY: `GetClipboardSequenceNumber` takes no arguments.
    unsafe { GetClipboardSequenceNumber() }
}

/// Polls until the clipboard sequence number differs from `before`, up to 400 ms.
pub fn wait_for_sequence_change(before: u32) -> bool {
    let deadline = Instant::now() + CLIPBOARD_CHANGE_TIMEOUT;
    loop {
        if sequence_number() != before {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(CLIPBOARD_CHANGE_POLL);
    }
}

/// Reads `CF_UNICODETEXT` from the clipboard, returning `None` if not present or empty.
pub fn read_unicode_text() -> Result<Option<String>, BridgeError> {
    let _guard = OpenClipboardGuard::open()?;
    // SAFETY: Clipboard is open.
    let handle = unsafe { GetClipboardData(CF_UNICODETEXT) };
    if handle.is_null() {
        return Ok(None);
    }

    let hglobal = handle as HGLOBAL;
    // SAFETY: `CF_UNICODETEXT` is an `HGLOBAL` of UTF-16 code units.
    let size = unsafe { GlobalSize(hglobal) };
    if size < 2 {
        return Ok(None);
    }

    let Some(locked) = GlobalLockGuard::lock(hglobal) else {
        return Ok(None);
    };

    let u16_len = size / 2;
    // SAFETY: `locked.as_ptr()` is valid for `u16_len` `u16` elements.
    let slice = unsafe { std::slice::from_raw_parts(locked.as_ptr().cast::<u16>(), u16_len) };
    let nul_pos = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let text = String::from_utf16_lossy(&slice[..nul_pos]);
    Ok(Some(text))
}

/// Writes `text` as `CF_UNICODETEXT` to the clipboard, optionally adding history-exclusion formats.
pub fn write_unicode_text(text: &str, exclude_history: bool) -> Result<u32, BridgeError> {
    let _guard = OpenClipboardGuard::open()?;
    // SAFETY: Clipboard is open.
    if unsafe { EmptyClipboard() } == 0 {
        let err = unsafe { GetLastError() };
        return Err(BridgeError::Clipboard(format!(
            "EmptyClipboard failed (error {err})"
        )));
    }

    let mut utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = utf16.len() * std::mem::size_of::<u16>();
    let bytes = unsafe { std::slice::from_raw_parts(utf16.as_ptr().cast::<u8>(), byte_len) };
    set_raw_format(CF_UNICODETEXT, bytes)?;
    utf16.zeroize();

    if exclude_history {
        if let Some(fmt) = register_format("ExcludeClipboardContentFromMonitorProcessing") {
            // Intentionally ignore: optional Windows clipboard history exclusion marker.
            let _ = set_raw_format(fmt, &[0u8; 1]);
        }
        if let Some(fmt) = register_format("CanIncludeInClipboardHistory") {
            // Intentionally ignore: optional Windows clipboard history exclusion marker.
            let _ = set_raw_format(fmt, &0u32.to_le_bytes());
        }
    }

    drop(_guard);
    Ok(sequence_number())
}

fn register_format(name: &str) -> Option<u32> {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is null-terminated UTF-16.
    let id = unsafe { RegisterClipboardFormatW(wide.as_ptr()) };
    if id == 0 { None } else { Some(id) }
}

fn set_raw_format(format: u32, bytes: &[u8]) -> Result<(), BridgeError> {
    let alloc_size = bytes.len().max(1);
    // SAFETY: Allocating `alloc_size` moveable bytes for `SetClipboardData`.
    let hglobal = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, alloc_size) };
    if hglobal.is_null() {
        return Err(BridgeError::Clipboard("GlobalAlloc failed".to_string()));
    }

    let ptr = unsafe { GlobalLock(hglobal) };
    if ptr.is_null() {
        // SAFETY: `hglobal` was allocated above and is not owned by the clipboard.
        unsafe {
            GlobalFree(hglobal);
        }
        return Err(BridgeError::Clipboard("GlobalLock failed".to_string()));
    }

    if !bytes.is_empty() {
        // SAFETY: `ptr` has at least `bytes.len()` writable bytes.
        unsafe {
            copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len());
        }
    }
    // SAFETY: Matches `GlobalLock`.
    unsafe {
        GlobalUnlock(hglobal);
    }

    // SAFETY: Clipboard is open and `hglobal` is unlocked; ownership transfers on success.
    let res = unsafe { SetClipboardData(format, hglobal as _) };
    if res.is_null() {
        let err = unsafe { GetLastError() };
        // SAFETY: `SetClipboardData` failed, so we still own `hglobal`.
        unsafe {
            GlobalFree(hglobal);
        }
        return Err(BridgeError::Clipboard(format!(
            "SetClipboardData failed for format {format} (error {err})"
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gdi_and_synthesized_formats_are_skipped() {
        assert!(is_skipped_format(CF_BITMAP));
        assert!(is_skipped_format(CF_PALETTE));
        assert!(is_skipped_format(CF_ENHMETAFILE));
        assert!(is_skipped_format(CF_GDIOBJFIRST));
        assert!(is_skipped_format(CF_GDIOBJLAST));
        assert!(!is_skipped_format(CF_UNICODETEXT));
        assert!(!is_skipped_format(8)); // CF_DIB
    }

    #[test]
    #[ignore = "touches the real Windows clipboard"]
    fn clipboard_round_trip_preserves_text_html_and_image_order() {
        let html_fmt = register_format("HTML Format").expect("register HTML Format");
        let cf_dib = 8u32;

        // Minimal 1x1 24-bit DIB header + pixel data.
        let mut dib = vec![0u8; 44];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes()); // biSize
        dib[4..8].copy_from_slice(&1i32.to_le_bytes()); // biWidth
        dib[8..12].copy_from_slice(&1i32.to_le_bytes()); // biHeight
        dib[12..14].copy_from_slice(&1u16.to_le_bytes()); // biPlanes
        dib[14..16].copy_from_slice(&24u16.to_le_bytes()); // biBitCount

        let html_payload = b"Version:0.9\r\nStartHTML:00000000\r\nEndHTML:00000000\r\n<b>hi</b>\0";
        let text_utf16: Vec<u16> = "hello clipboard".encode_utf16().chain([0]).collect();
        let text_bytes = unsafe {
            std::slice::from_raw_parts(text_utf16.as_ptr().cast::<u8>(), text_utf16.len() * 2)
        };

        {
            let _guard = OpenClipboardGuard::open().expect("open clipboard");
            unsafe {
                EmptyClipboard();
            }
            set_raw_format(CF_UNICODETEXT, text_bytes).expect("set text");
            set_raw_format(html_fmt, html_payload).expect("set html");
            set_raw_format(cf_dib, &dib).expect("set dib");
        }

        let snapshot = ClipboardSnapshot::capture().expect("capture snapshot");
        let original_order: Vec<u32> = snapshot.formats.iter().map(|f| f.format).collect();
        // Windows appends synthesized formats (CF_LOCALE, CF_TEXT, CF_OEMTEXT, CF_DIBV5),
        // so check that our explicit formats lead in their exact insertion order.
        assert!(
            original_order.starts_with(&[CF_UNICODETEXT, html_fmt, cf_dib]),
            "unexpected format order: {original_order:?}"
        );

        write_unicode_text("temporary replacement", true).expect("overwrite clipboard");
        assert_eq!(
            read_unicode_text().expect("read temp").as_deref(),
            Some("temporary replacement")
        );

        snapshot.restore().expect("restore snapshot");

        let restored = ClipboardSnapshot::capture().expect("capture restored");
        let restored_order: Vec<u32> = restored.formats.iter().map(|f| f.format).collect();
        assert_eq!(restored_order, original_order);
        assert_eq!(
            read_unicode_text().expect("read restored").as_deref(),
            Some("hello clipboard")
        );
    }
}
