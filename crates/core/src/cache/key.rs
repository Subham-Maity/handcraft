//! Deterministic, privacy-preserving cache key derivation (plan §7.1).

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use unicode_normalization::UnicodeNormalization;

use crate::action::Action;

type HmacSha256 = Hmac<Sha256>;

const CACHE_KEY_PREFIX: &[u8] = b"hc-cache-v1\0";

/// Normalizes text for exact-match cache keying (plan §7.1):
/// 1. Unicode NFC normalization
/// 2. `\r\n` and `\r` normalized to `\n`
/// 3. Leading and trailing whitespace trimmed
///
/// Internal whitespace, case, and punctuation are preserved.
pub fn normalize(s: &str) -> String {
    let nfc: String = s.nfc().collect();
    let lf = nfc.replace("\r\n", "\n").replace('\r', "\n");
    lf.trim().to_owned()
}

/// Builds the length-prefixed canonical byte representation for a cache lookup (plan §7.1).
pub fn canonical(
    action: Action,
    instruction: Option<&str>,
    text: &str,
    model_sha256: &str,
    template_version: u32,
) -> Vec<u8> {
    let action_str = action.as_str();
    let norm_instr = match action {
        Action::Rewrite => normalize(instruction.unwrap_or("")),
        Action::Fix | Action::ImprovePrompt => String::new(),
    };
    let norm_text = normalize(text);

    let capacity = CACHE_KEY_PREFIX.len()
        + 4
        + action_str.len()
        + 4
        + norm_instr.len()
        + 4
        + norm_text.len()
        + 4
        + model_sha256.len()
        + 4;
    let mut buf = Vec::with_capacity(capacity);

    buf.extend_from_slice(CACHE_KEY_PREFIX);
    push_len_prefixed(&mut buf, action_str.as_bytes());
    push_len_prefixed(&mut buf, norm_instr.as_bytes());
    push_len_prefixed(&mut buf, norm_text.as_bytes());
    push_len_prefixed(&mut buf, model_sha256.as_bytes());
    buf.extend_from_slice(&template_version.to_le_bytes());

    buf
}

/// Computes `HMAC-SHA256(key = lookup_key, msg = canonical(...))` (plan §7.1).
pub fn lookup_hash(
    lookup_key: &[u8; 32],
    action: Action,
    instruction: Option<&str>,
    text: &str,
    model_sha256: &str,
    template_version: u32,
) -> [u8; 32] {
    let msg = canonical(action, instruction, text, model_sha256, template_version);

    // RFC 2104: keys shorter than the 64-byte SHA-256 block size are zero-padded on the right.
    // Using a 64-byte array with `KeyInit::new` avoids fallible slice conversion.
    let mut padded_key = [0u8; 64];
    padded_key[..32].copy_from_slice(lookup_key);

    let mut mac = HmacSha256::new(&padded_key.into());
    mac.update(&msg);
    mac.finalize().into_bytes().into()
}

fn push_len_prefixed(buf: &mut Vec<u8>, bytes: &[u8]) {
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    buf.extend_from_slice(&len.to_le_bytes());
    buf.extend_from_slice(bytes);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constant::TEMPLATE_VERSION;

    const TEST_KEY: [u8; 32] = [0x42; 32];
    const TEST_MODEL: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn key_ignores_outer_whitespace_and_crlf() {
        let a = lookup_hash(
            &TEST_KEY,
            Action::Fix,
            None,
            "  hello\r\nworld\rline  \n\t",
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        let b = lookup_hash(
            &TEST_KEY,
            Action::Fix,
            None,
            "hello\nworld\nline",
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        assert_eq!(a, b);
    }

    #[test]
    fn key_changes_with_internal_whitespace() {
        let a = lookup_hash(
            &TEST_KEY,
            Action::Fix,
            None,
            "hello world",
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        let b = lookup_hash(
            &TEST_KEY,
            Action::Fix,
            None,
            "hello  world",
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        assert_ne!(a, b);
    }

    #[test]
    fn key_changes_with_case() {
        let a = lookup_hash(
            &TEST_KEY,
            Action::Fix,
            None,
            "Hello World",
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        let b = lookup_hash(
            &TEST_KEY,
            Action::Fix,
            None,
            "hello world",
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        assert_ne!(a, b);
    }

    #[test]
    fn key_differs_per_action_instruction_model_template() {
        let base = lookup_hash(
            &TEST_KEY,
            Action::Rewrite,
            Some("make it formal"),
            "hey there",
            TEST_MODEL,
            TEMPLATE_VERSION,
        );

        let diff_action_fix = lookup_hash(
            &TEST_KEY,
            Action::Fix,
            Some("make it formal"),
            "hey there",
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        let diff_action_improve = lookup_hash(
            &TEST_KEY,
            Action::ImprovePrompt,
            None,
            "hey there",
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        let diff_instruction = lookup_hash(
            &TEST_KEY,
            Action::Rewrite,
            Some("make it casual"),
            "hey there",
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        let diff_model = lookup_hash(
            &TEST_KEY,
            Action::Rewrite,
            Some("make it formal"),
            "hey there",
            "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
            TEMPLATE_VERSION,
        );
        let diff_template = lookup_hash(
            &TEST_KEY,
            Action::Rewrite,
            Some("make it formal"),
            "hey there",
            TEST_MODEL,
            TEMPLATE_VERSION + 1,
        );

        assert_ne!(base, diff_action_fix);
        assert_ne!(base, diff_action_improve);
        assert_ne!(diff_action_fix, diff_action_improve);
        assert_ne!(base, diff_instruction);
        assert_ne!(base, diff_model);
        assert_ne!(base, diff_template);
    }

    #[test]
    fn nfc_and_nfd_inputs_match() {
        // "café" in NFC (U+00E9) vs NFD (U+0065 U+0301)
        let nfc = "caf\u{00e9}";
        let nfd = "cafe\u{0301}";
        assert_ne!(nfc.as_bytes(), nfd.as_bytes());

        let hash_nfc = lookup_hash(
            &TEST_KEY,
            Action::Fix,
            None,
            nfc,
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        let hash_nfd = lookup_hash(
            &TEST_KEY,
            Action::Fix,
            None,
            nfd,
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        assert_eq!(hash_nfc, hash_nfd);
    }

    #[test]
    fn length_prefix_prevents_field_shift() {
        let ab_c = canonical(
            Action::Rewrite,
            Some("ab"),
            "c",
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        let a_bc = canonical(
            Action::Rewrite,
            Some("a"),
            "bc",
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        assert_ne!(ab_c, a_bc);

        let hash_ab_c = lookup_hash(
            &TEST_KEY,
            Action::Rewrite,
            Some("ab"),
            "c",
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        let hash_a_bc = lookup_hash(
            &TEST_KEY,
            Action::Rewrite,
            Some("a"),
            "bc",
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        assert_ne!(hash_ab_c, hash_a_bc);
    }

    #[test]
    fn lookup_hash_matches_hmac_new_from_slice() {
        let msg = canonical(
            Action::Rewrite,
            Some("concise"),
            "hello world",
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        let mut expected =
            HmacSha256::new_from_slice(&TEST_KEY).expect("32-byte key is valid for HMAC");
        expected.update(&msg);
        let expected_bytes: [u8; 32] = expected.finalize().into_bytes().into();

        let actual = lookup_hash(
            &TEST_KEY,
            Action::Rewrite,
            Some("concise"),
            "hello world",
            TEST_MODEL,
            TEMPLATE_VERSION,
        );
        assert_eq!(actual, expected_bytes);
    }
}
