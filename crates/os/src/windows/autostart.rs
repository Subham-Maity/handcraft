//! Windows Registry `HKCU\...\Run` autostart adapter.

use std::path::Path;
use std::ptr;

use handcraft_core::autostart::{Autostart, AutostartError};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const DEFAULT_VALUE_NAME: &str = "Handcraft";

/// Formats the Windows Run registry command line for the given executable path.
pub fn format_autostart_command(exe: &Path) -> String {
    format!("\"{}\" --tray", exe.display())
}

struct HKeyGuard(HKEY);

impl Drop for HKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // Intentionally ignore: best-effort handle cleanup on drop.
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Windows implementation of [`Autostart`] using `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
#[derive(Debug, Clone)]
pub struct WindowsAutostart {
    value_name: &'static str,
}

impl WindowsAutostart {
    /// Creates an autostart manager for the `Handcraft` Run value.
    pub fn new() -> Self {
        Self {
            value_name: DEFAULT_VALUE_NAME,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_value_name(value_name: &'static str) -> Self {
        Self { value_name }
    }
}

impl Default for WindowsAutostart {
    fn default() -> Self {
        Self::new()
    }
}

impl Autostart for WindowsAutostart {
    fn is_enabled(&self) -> Result<bool, AutostartError> {
        let subkey = to_wide_null(RUN_SUBKEY);
        let value_name = to_wide_null(self.value_name);
        let mut hkey: HKEY = ptr::null_mut();

        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };

        if status == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if status != ERROR_SUCCESS {
            return Err(AutostartError::Os(format!(
                "RegOpenKeyExW failed with error {status}"
            )));
        }

        let guard = HKeyGuard(hkey);
        let mut reg_type: u32 = 0;
        let mut byte_len: u32 = 0;
        let query_status = unsafe {
            RegQueryValueExW(
                guard.0,
                value_name.as_ptr(),
                ptr::null_mut(),
                &mut reg_type,
                ptr::null_mut(),
                &mut byte_len,
            )
        };

        if query_status == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if query_status != ERROR_SUCCESS {
            return Err(AutostartError::Os(format!(
                "RegQueryValueExW failed with error {query_status}"
            )));
        }

        Ok(reg_type == REG_SZ && byte_len > 0)
    }

    fn set_enabled(&self, enabled: bool) -> Result<(), AutostartError> {
        let subkey = to_wide_null(RUN_SUBKEY);
        let value_name = to_wide_null(self.value_name);

        if enabled {
            let exe = std::env::current_exe()
                .map_err(|e| AutostartError::ExecutablePath(e.to_string()))?;
            let cmd = format_autostart_command(&exe);
            let wide_cmd = to_wide_null(&cmd);
            let byte_len = u32::try_from(wide_cmd.len() * std::mem::size_of::<u16>())
                .map_err(|_| AutostartError::Os("autostart command is too long".to_string()))?;

            let mut hkey: HKEY = ptr::null_mut();
            let status = unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    subkey.as_ptr(),
                    0,
                    ptr::null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_WRITE,
                    ptr::null(),
                    &mut hkey,
                    ptr::null_mut(),
                )
            };
            if status != ERROR_SUCCESS {
                return Err(AutostartError::Os(format!(
                    "RegCreateKeyExW failed with error {status}"
                )));
            }

            let guard = HKeyGuard(hkey);
            let set_status = unsafe {
                RegSetValueExW(
                    guard.0,
                    value_name.as_ptr(),
                    0,
                    REG_SZ,
                    wide_cmd.as_ptr().cast::<u8>(),
                    byte_len,
                )
            };
            if set_status != ERROR_SUCCESS {
                return Err(AutostartError::Os(format!(
                    "RegSetValueExW failed with error {set_status}"
                )));
            }

            Ok(())
        } else {
            let mut hkey: HKEY = ptr::null_mut();
            let status = unsafe {
                RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey)
            };
            if status == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            if status != ERROR_SUCCESS {
                return Err(AutostartError::Os(format!(
                    "RegOpenKeyExW failed with error {status}"
                )));
            }

            let guard = HKeyGuard(hkey);
            let del_status = unsafe { RegDeleteValueW(guard.0, value_name.as_ptr()) };
            if del_status != ERROR_SUCCESS && del_status != ERROR_FILE_NOT_FOUND {
                return Err(AutostartError::Os(format!(
                    "RegDeleteValueW failed with error {del_status}"
                )));
            }

            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use handcraft_core::autostart::Autostart;

    use super::{WindowsAutostart, format_autostart_command};

    #[test]
    fn autostart_command_quotes_exe_and_adds_tray() {
        let exe = Path::new(r"C:\Program Files\Handcraft\handcraft.exe");
        assert_eq!(
            format_autostart_command(exe),
            r#""C:\Program Files\Handcraft\handcraft.exe" --tray"#
        );
    }

    #[test]
    #[ignore = "touches the real Windows registry"]
    fn registry_round_trip_enables_reads_and_disables() {
        let autostart = WindowsAutostart::with_value_name("HandcraftTestRoundTrip");
        autostart
            .set_enabled(false)
            .expect("initial cleanup should succeed");
        assert!(!autostart.is_enabled().expect("is_enabled should succeed"));

        autostart
            .set_enabled(true)
            .expect("enabling autostart should succeed");
        assert!(autostart.is_enabled().expect("is_enabled should be true"));

        autostart
            .set_enabled(false)
            .expect("disabling autostart should succeed");
        assert!(
            !autostart
                .is_enabled()
                .expect("is_enabled should be false after disable")
        );
    }
}
