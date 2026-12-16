//! Windows Credential Manager implementation of [`SecretVault`].

use std::ptr::null_mut;

use handcraft_core::secret_vault::{SecretVault, VaultError};
use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, FILETIME, GetLastError};
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW,
    CredWriteW,
};
use zeroize::Zeroizing;

/// Prefix applied to all Handcraft entries in Windows Credential Manager.
const TARGET_PREFIX: &str = "Handcraft/";

/// RAII guard for a `CREDENTIALW` pointer allocated by `CredReadW`.
struct CredGuard(*mut CREDENTIALW);

impl Drop for CredGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was allocated by `CredReadW` and has not been freed yet.
            unsafe {
                CredFree(self.0.cast());
            }
        }
    }
}

/// [`SecretVault`] backed by Windows Credential Manager (`CredReadW` / `CredWriteW` / `CredDeleteW`).
#[derive(Debug, Default)]
pub struct WindowsSecretVault;

impl WindowsSecretVault {
    /// Creates a new Windows Credential Manager vault adapter.
    pub fn new() -> Self {
        Self
    }

    fn target_name(name: &str) -> Vec<u16> {
        let full = format!("{TARGET_PREFIX}{name}");
        full.encode_utf16().chain(std::iter::once(0)).collect()
    }
}

impl SecretVault for WindowsSecretVault {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, VaultError> {
        let target = Self::target_name(name);
        let mut cred_ptr: *mut CREDENTIALW = null_mut();

        // SAFETY: `target` is null-terminated UTF-16 and `cred_ptr` is a valid out-pointer.
        let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred_ptr) };
        if ok == 0 {
            // SAFETY: `GetLastError` reads the calling thread's last-error code.
            let err = unsafe { GetLastError() };
            if err == ERROR_NOT_FOUND {
                return Ok(None);
            }
            return Err(VaultError::Read(format!("CredReadW failed (error {err})")));
        }

        let guard = CredGuard(cred_ptr);
        // SAFETY: `CredReadW` succeeded so `guard.0` points to a valid `CREDENTIALW`.
        let cred = unsafe { &*guard.0 };
        if cred.CredentialBlob.is_null() || cred.CredentialBlobSize == 0 {
            return Ok(Some(Zeroizing::new(Vec::new())));
        }

        // SAFETY: `CredentialBlob` is valid for `CredentialBlobSize` bytes for the lifetime of `guard`.
        let bytes = unsafe {
            std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize)
        };
        Ok(Some(Zeroizing::new(bytes.to_vec())))
    }

    fn set(&self, name: &str, secret: &[u8]) -> Result<(), VaultError> {
        let blob_len = u32::try_from(secret.len())
            .map_err(|_| VaultError::Write("secret exceeds maximum credential size".to_owned()))?;
        let mut target = Self::target_name(name);
        let mut buf = Zeroizing::new(secret.to_vec());

        let cred = CREDENTIALW {
            Flags: 0,
            Type: CRED_TYPE_GENERIC,
            TargetName: target.as_mut_ptr(),
            Comment: null_mut(),
            LastWritten: FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            },
            CredentialBlobSize: blob_len,
            CredentialBlob: if buf.is_empty() {
                null_mut()
            } else {
                buf.as_mut_ptr()
            },
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: null_mut(),
            TargetAlias: null_mut(),
            UserName: null_mut(),
        };

        // SAFETY: `cred` and its `TargetName` / `CredentialBlob` buffers remain valid for the call.
        let ok = unsafe { CredWriteW(&cred, 0) };
        if ok == 0 {
            // SAFETY: `GetLastError` reads the calling thread's last-error code.
            let err = unsafe { GetLastError() };
            return Err(VaultError::Write(format!(
                "CredWriteW failed (error {err})"
            )));
        }

        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), VaultError> {
        let target = Self::target_name(name);

        // SAFETY: `target` is a null-terminated UTF-16 string.
        let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok == 0 {
            // SAFETY: `GetLastError` reads the calling thread's last-error code.
            let err = unsafe { GetLastError() };
            if err == ERROR_NOT_FOUND {
                return Ok(());
            }
            return Err(VaultError::Delete(format!(
                "CredDeleteW failed (error {err})"
            )));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "reads and writes real Windows Credential Manager"]
    fn windows_credential_manager_round_trip() {
        const TEST_KEY_NAME: &str = "handcraft.test.vault_roundtrip";
        let vault = WindowsSecretVault::new();

        vault.delete(TEST_KEY_NAME).expect("pre-cleanup");
        assert!(vault.get(TEST_KEY_NAME).expect("read absent").is_none());

        let secret = [0xABu8; 32];
        vault.set(TEST_KEY_NAME, &secret).expect("write");

        let loaded = vault
            .get(TEST_KEY_NAME)
            .expect("read present")
            .expect("entry should exist");
        assert_eq!(loaded.as_slice(), &secret);

        vault.delete(TEST_KEY_NAME).expect("cleanup");
        assert!(vault.get(TEST_KEY_NAME).expect("read deleted").is_none());
    }
}
