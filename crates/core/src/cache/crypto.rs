//! Payload encryption and key derivation for the suggestion cache (plan §7.2).

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Domain-separation prefix for deriving the cache encryption key.
const ENC_KEY_DOMAIN: &[u8] = b"handcraft-enc-v1";

/// Length in bytes of the derived encryption key.
pub const KEY_LEN: usize = 32;

/// Length in bytes of the XChaCha20-Poly1305 random nonce.
pub const NONCE_LEN: usize = 24;

/// Length in bytes of the Poly1305 authentication tag.
const TAG_LEN: usize = 16;

/// Errors raised during cache payload encryption or decryption.
#[derive(Debug, Error)]
pub enum CryptoError {
    /// OS random number generation failed.
    #[error("Random nonce generation failed: {0}")]
    Random(String),

    /// AEAD encryption failed.
    #[error("Payload encryption failed")]
    Encrypt,

    /// AEAD authentication or decryption failed.
    #[error("Payload decryption failed")]
    Decrypt,

    /// Ciphertext blob is shorter than the minimum nonce + tag length.
    #[error("Encrypted payload is malformed or truncated")]
    InvalidBlob,
}

/// Derives the 32-byte payload encryption key from the vault `master_key`.
pub fn derive_enc_key(master_key: &[u8; KEY_LEN]) -> [u8; KEY_LEN] {
    let mut hasher = Sha256::new();
    hasher.update(ENC_KEY_DOMAIN);
    hasher.update(master_key);
    hasher.finalize().into()
}

/// Encrypts `payload` with XChaCha20-Poly1305 using `lookup_hash` as AAD.
///
/// Output format: `nonce (24 bytes) || ciphertext || tag (16 bytes)`.
pub fn seal(
    enc_key: &[u8; KEY_LEN],
    payload: &[u8],
    lookup_hash: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce).map_err(|err| CryptoError::Random(err.to_string()))?;

    let cipher = XChaCha20Poly1305::new(enc_key.into());
    let ciphertext = cipher
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: payload,
                aad: lookup_hash,
            },
        )
        .map_err(|_| CryptoError::Encrypt)?;

    let mut blob = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ciphertext);
    Ok(blob)
}

/// Decrypts a `blob` produced by [`seal`] and verifies `lookup_hash` as AAD.
pub fn open(
    enc_key: &[u8; KEY_LEN],
    blob: &[u8],
    lookup_hash: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    if blob.len() < NONCE_LEN + TAG_LEN {
        return Err(CryptoError::InvalidBlob);
    }

    let (nonce_bytes, ciphertext) = blob.split_at(NONCE_LEN);
    let nonce = XNonce::try_from(nonce_bytes).map_err(|_| CryptoError::InvalidBlob)?;
    let cipher = XChaCha20Poly1305::new(enc_key.into());
    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: ciphertext,
                aad: lookup_hash,
            },
        )
        .map_err(|_| CryptoError::Decrypt)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_key() -> [u8; KEY_LEN] {
        derive_enc_key(&[0x42; KEY_LEN])
    }

    #[test]
    fn round_trip() {
        let key = test_key();
        let aad = b"lookup-hash-001";
        let plaintext = b"hello handcraft cache payload";

        let blob = seal(&key, plaintext, aad).expect("seal");
        let decrypted = open(&key, &blob, aad).expect("open");
        assert_eq!(decrypted, plaintext);
    }

    #[test]
    fn tampered_ciphertext_fails() {
        let key = test_key();
        let aad = b"lookup-hash-001";
        let mut blob = seal(&key, b"sensitive suggestion", aad).expect("seal");

        let last = blob.len() - 1;
        blob[last] ^= 0x01;

        let err = open(&key, &blob, aad).expect_err("tampered blob must fail");
        assert!(matches!(err, CryptoError::Decrypt));
    }

    #[test]
    fn wrong_lookup_hash_fails() {
        let key = test_key();
        let blob = seal(&key, b"sensitive suggestion", b"hash-a").expect("seal");

        let err = open(&key, &blob, b"hash-b").expect_err("wrong AAD must fail");
        assert!(matches!(err, CryptoError::Decrypt));
    }

    #[test]
    fn nonce_differs_each_seal() {
        let key = test_key();
        let aad = b"lookup-hash-001";
        let payload = b"identical payload";

        let blob1 = seal(&key, payload, aad).expect("seal 1");
        let blob2 = seal(&key, payload, aad).expect("seal 2");

        assert_ne!(&blob1[..NONCE_LEN], &blob2[..NONCE_LEN]);
        assert_ne!(blob1, blob2);
    }

    #[test]
    fn truncated_blob_fails() {
        let key = test_key();
        let err = open(&key, &[0u8; NONCE_LEN + TAG_LEN - 1], b"aad")
            .expect_err("truncated blob must fail");
        assert!(matches!(err, CryptoError::InvalidBlob));
    }
}
