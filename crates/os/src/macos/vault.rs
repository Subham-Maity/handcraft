//! macOS Keychain secret vault adapter via `/usr/bin/security`.

use std::process::Command;

use handcraft_core::secret_vault::{SecretVault, VaultError};
use zeroize::Zeroizing;

const KEYCHAIN_SERVICE: &str = "com.handcraft.app";
const SECURITY_BIN: &str = "/usr/bin/security";

/// Stores and retrieves secrets in the macOS login Keychain.
#[derive(Debug, Default, Clone)]
pub struct MacosSecretVault;

impl MacosSecretVault {
    /// Creates a new [`MacosSecretVault`].
    pub fn new() -> Self {
        Self
    }
}

impl SecretVault for MacosSecretVault {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, VaultError> {
        let output = Command::new(SECURITY_BIN)
            .args([
                "find-generic-password",
                "-s",
                KEYCHAIN_SERVICE,
                "-a",
                name,
                "-w",
            ])
            .output()
            .map_err(|err| VaultError::Read(err.to_string()))?;

        if !output.status.success() {
            // Exit code 44 is errSecItemNotFound in `/usr/bin/security`.
            if output.status.code() == Some(44) {
                return Ok(None);
            }
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("could not be found") {
                return Ok(None);
            }
            return Err(VaultError::Read(stderr.trim().to_owned()));
        }

        let hex_str = String::from_utf8_lossy(&output.stdout);
        let bytes = decode_hex(hex_str.trim())
            .map_err(|err| VaultError::Read(format!("Invalid keychain hex payload: {err}")))?;
        Ok(Some(Zeroizing::new(bytes)))
    }

    fn set(&self, name: &str, secret: &[u8]) -> Result<(), VaultError> {
        let hex_secret = encode_hex(secret);
        let output = Command::new(SECURITY_BIN)
            .args([
                "add-generic-password",
                "-U",
                "-s",
                KEYCHAIN_SERVICE,
                "-a",
                name,
                "-w",
                &hex_secret,
            ])
            .output()
            .map_err(|err| VaultError::Write(err.to_string()))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(VaultError::Write(stderr.trim().to_owned()));
        }
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), VaultError> {
        let output = Command::new(SECURITY_BIN)
            .args([
                "delete-generic-password",
                "-s",
                KEYCHAIN_SERVICE,
                "-a",
                name,
            ])
            .output()
            .map_err(|err| VaultError::Delete(err.to_string()))?;

        if !output.status.success() {
            if output.status.code() == Some(44) {
                return Ok(());
            }
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("could not be found") {
                return Ok(());
            }
            return Err(VaultError::Delete(stderr.trim().to_owned()));
        }
        Ok(())
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn decode_hex(hex: &str) -> Result<Vec<u8>, &'static str> {
    if !hex.len().is_multiple_of(2) {
        return Err("odd hex length");
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let bytes = hex.as_bytes();
    for pair in bytes.as_chunks::<2>().0 {
        let s = std::str::from_utf8(pair).map_err(|_| "non-utf8 hex")?;
        let byte = u8::from_str_radix(s, 16).map_err(|_| "invalid hex digit")?;
        out.push(byte);
    }
    Ok(out)
}
