//! Linux secret vault adapter using `secret-tool` (libsecret) with sealed-file fallback.

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use handcraft_core::secret_vault::{SecretVault, VaultError};
use zeroize::Zeroizing;

const VAULT_SERVICE: &str = "handcraft";
const FALLBACK_DIR_NAME: &str = "vault";

/// Linux [`SecretVault`] backed by `secret-tool` (Secret Service), falling back to
/// `0600` files in `data_dir/vault` when no Secret Service daemon is available.
#[derive(Debug, Clone)]
pub struct LinuxSecretVault {
    fallback_dir: PathBuf,
}

impl LinuxSecretVault {
    /// Creates a new [`LinuxSecretVault`] with a sealed-file fallback under `data_dir`.
    pub fn new(data_dir: &Path) -> Self {
        Self {
            fallback_dir: data_dir.join(FALLBACK_DIR_NAME),
        }
    }

    fn fallback_path(&self, name: &str) -> PathBuf {
        let safe_name: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        self.fallback_dir.join(format!("{safe_name}.key"))
    }

    fn secret_tool_available() -> bool {
        Command::new("secret-tool")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }

    fn read_fallback(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, VaultError> {
        let path = self.fallback_path(name);
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&path).map_err(|err| VaultError::Read(err.to_string()))?;
        Ok(Some(Zeroizing::new(bytes)))
    }

    fn write_fallback(&self, name: &str, secret: &[u8]) -> Result<(), VaultError> {
        fs::create_dir_all(&self.fallback_dir).map_err(|err| VaultError::Write(err.to_string()))?;
        let path = self.fallback_path(name);
        fs::write(&path, secret).map_err(|err| VaultError::Write(err.to_string()))?;
        let perms = fs::Permissions::from_mode(0o600);
        fs::set_permissions(&path, perms).map_err(|err| VaultError::Write(err.to_string()))?;
        Ok(())
    }

    fn delete_fallback(&self, name: &str) -> Result<(), VaultError> {
        let path = self.fallback_path(name);
        if path.exists() {
            fs::remove_file(&path).map_err(|err| VaultError::Delete(err.to_string()))?;
        }
        Ok(())
    }
}

impl SecretVault for LinuxSecretVault {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, VaultError> {
        if Self::secret_tool_available() {
            let output = Command::new("secret-tool")
                .args(["lookup", "service", VAULT_SERVICE, "account", name])
                .output();
            if let Ok(out) = output {
                if out.status.success() {
                    let hex_str = String::from_utf8_lossy(&out.stdout);
                    let trimmed = hex_str.trim();
                    if !trimmed.is_empty() {
                        let decoded =
                            decode_hex(trimmed).map_err(|err| VaultError::Read(err.to_string()))?;
                        return Ok(Some(Zeroizing::new(decoded)));
                    }
                }
            }
        }
        self.read_fallback(name)
    }

    fn set(&self, name: &str, secret: &[u8]) -> Result<(), VaultError> {
        if Self::secret_tool_available() {
            let encoded = encode_hex(secret);
            let mut child = Command::new("secret-tool")
                .args([
                    "store",
                    "--label=Handcraft Cache Key",
                    "service",
                    VAULT_SERVICE,
                    "account",
                    name,
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|err| VaultError::Write(err.to_string()))?;

            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(encoded.as_bytes());
            }
            if let Ok(status) = child.wait() {
                if status.success() {
                    return Ok(());
                }
            }
        }
        self.write_fallback(name, secret)
    }

    fn delete(&self, name: &str) -> Result<(), VaultError> {
        if Self::secret_tool_available() {
            let _ = Command::new("secret-tool")
                .args(["clear", "service", VAULT_SERVICE, "account", name])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        self.delete_fallback(name)
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn decode_hex(s: &str) -> Result<Vec<u8>, &'static str> {
    if !s.len().is_multiple_of(2) {
        return Err("odd hex length");
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let bytes = s.as_bytes();
    for chunk in bytes.chunks_exact(2) {
        let pair = std::str::from_utf8(chunk).map_err(|_| "invalid utf-8 in hex")?;
        let val = u8::from_str_radix(pair, 16).map_err(|_| "invalid hex digit")?;
        out.push(val);
    }
    Ok(out)
}
