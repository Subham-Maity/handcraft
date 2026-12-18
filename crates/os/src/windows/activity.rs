//! Input-idle time and process names, read without observing any key contents.

use std::mem::size_of;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

/// Milliseconds since the last keyboard or mouse input anywhere in the session.
///
/// Only a timestamp is read; no key or text is ever observed.
pub fn idle_millis() -> Option<u64> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `info` is a valid, correctly sized out-parameter.
    let ok = unsafe { GetLastInputInfo(&mut info) };
    if ok == 0 {
        return None;
    }
    // SAFETY: no arguments, always safe.
    let now = unsafe { GetTickCount64() };
    // `dwTime` is a 32-bit tick count that wraps, so compare against the low 32 bits.
    let delta = (now as u32).wrapping_sub(info.dwTime);
    Some(u64::from(delta))
}

/// Lower-case executable name (for example `notepad.exe`) of process `pid`.
pub fn process_name(pid: u32) -> Option<String> {
    // SAFETY: plain Win32 call; the handle is closed below.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let mut buf = [0u16; 520];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` and `len` describe a valid writable buffer.
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) };
    // SAFETY: `handle` came from `OpenProcess` above.
    unsafe {
        CloseHandle(handle);
    }
    if ok == 0 {
        return None;
    }
    let path = String::from_utf16_lossy(&buf[..len as usize]);
    let name = path.rsplit(['\\', '/']).next()?.to_ascii_lowercase();
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_time_is_readable() {
        assert!(idle_millis().is_some());
    }

    #[test]
    fn own_process_has_a_name() {
        let name = process_name(std::process::id()).expect("name");
        assert!(name.ends_with(".exe"), "{name}");
    }
}
