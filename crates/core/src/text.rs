//! User-provided text wrapper that prevents accidental logging and zeroizes on drop.

use std::fmt;

use zeroize::{Zeroize, ZeroizeOnDrop};

/// User-provided text.
///
/// `Debug` prints `[REDACTED]`. Never implements `Display` or `Serialize`.
/// Memory is zeroized on drop.
///
/// ```compile_fail
/// use handcraft_core::text::UserText;
/// let user_text = UserText::new("secret");
/// let _ = format!("{}", user_text);
/// ```
#[derive(Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct UserText(String);

impl UserText {
    /// Wraps a user-provided string.
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// Exposes the underlying string slice for processing or UI display.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Returns the number of Unicode scalar values (`char`s).
    pub fn char_len(&self) -> usize {
        self.0.chars().count()
    }

    /// Returns `true` if the text is empty or contains only whitespace.
    pub fn is_blank(&self) -> bool {
        self.0.trim().is_empty()
    }
}

impl fmt::Debug for UserText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

#[cfg(test)]
mod tests {
    use super::UserText;

    #[test]
    fn user_text_debug_never_prints_content() {
        let secret = "super-secret-user-sentence";
        let text = UserText::new(secret);
        let debug = format!("{text:?}");
        assert!(!debug.contains(secret));
        assert_eq!(debug, "[REDACTED]");
        assert_eq!(text.expose(), secret);
        assert_eq!(text.char_len(), 26);
        assert!(!text.is_blank());
    }

    #[test]
    fn blank_user_text_is_detected() {
        assert!(UserText::new("   \t\n  ").is_blank());
        assert!(!UserText::new(" hello ").is_blank());
    }
}
