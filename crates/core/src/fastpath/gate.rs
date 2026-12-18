//! English-dominance language gate.

use unicode_script::{Script, UnicodeScript};

use crate::text::UserText;

use super::protect::strip_protected_spans;

const EN_AFF: &str = include_str!("../../assets/dict/en/index.aff");
const EN_DIC: &str = include_str!("../../assets/dict/en/index.dic");

pub use crate::constant::{ENGLISH_MIN_KNOWN, LATIN_MIN_SHARE};

/// Classification result of [`language_gate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextLanguage {
    /// Text is predominantly English and eligible for Quick fix / Fix.
    English,
    /// Text is not English (e.g., Hinglish, Devanagari, other script); leave untouched.
    NotEnglish,
}

/// Dictionary lookup interface used by the language gate.
pub trait WordLookup: Send + Sync {
    /// Returns `true` if `lowercase_word` is a known English word.
    fn is_known(&self, lowercase_word: &str) -> bool;

    /// Returns the first spelling suggestion for `word`, if any (used for short inputs < 3 tokens).
    fn first_suggestion(&self, _word: &str) -> Option<String> {
        None
    }
}

/// `WordLookup` backed by `spellbook 0.4.2` and the SCOWL-based wooorm `en` dictionary.
pub struct SpellbookWordLookup {
    dict: spellbook::Dictionary,
}

impl SpellbookWordLookup {
    /// Loads the embedded `en` Hunspell dictionary into memory.
    pub fn load() -> Result<Self, String> {
        let dict = spellbook::Dictionary::new(EN_AFF, EN_DIC)
            .map_err(|e| format!("failed to load embedded en dictionary: {e}"))?;
        Ok(Self { dict })
    }
}

impl WordLookup for SpellbookWordLookup {
    fn is_known(&self, lowercase_word: &str) -> bool {
        if self.dict.check(lowercase_word) {
            return true;
        }
        let mut chars = lowercase_word.chars();
        if let Some(first) = chars.next() {
            let titled: String = first.to_uppercase().chain(chars).collect();
            return self.dict.check(&titled);
        }
        false
    }

    fn first_suggestion(&self, word: &str) -> Option<String> {
        let mut suggestions = Vec::new();
        self.dict.suggest(word, &mut suggestions);
        suggestions.into_iter().next()
    }
}

/// Pure English-dominance gate.
pub fn language_gate(text: &UserText, words: &dyn WordLookup) -> TextLanguage {
    let raw = text.expose();
    if !has_enough_latin_letters(raw) {
        return TextLanguage::NotEnglish;
    }

    let cleaned = strip_protected_spans(raw);
    let tokens = extract_word_tokens(&cleaned);
    if tokens.is_empty() {
        return TextLanguage::NotEnglish;
    }

    if tokens.len() < 3 {
        let all_ok = tokens.iter().all(|tok| is_english_or_typo(tok, words));
        return if all_ok {
            TextLanguage::English
        } else {
            TextLanguage::NotEnglish
        };
    }

    let known = tokens
        .iter()
        .filter(|t| is_english_or_typo(t, words))
        .count();
    let share = (known as f64) / (tokens.len() as f64);
    if share >= ENGLISH_MIN_KNOWN {
        TextLanguage::English
    } else {
        TextLanguage::NotEnglish
    }
}

fn is_english_or_typo(tok: &str, words: &dyn WordLookup) -> bool {
    words.is_known(tok)
        || words
            .first_suggestion(tok)
            .is_some_and(|sug| is_one_typo_away(tok, &sug.to_ascii_lowercase()))
}

/// Fast offline spelling fix for clear 1-typo words, skipping protected spans.
pub fn quick_fix_text(text: &str, words: &dyn WordLookup) -> Option<String> {
    let protected = super::protect::find_protected_spans(text);
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    let mut i = 0;
    let bytes = text.as_bytes();

    while i < bytes.len() {
        if let Some(span) = protected.iter().find(|s| s.start == i) {
            out.push_str(&text[span.start..span.end]);
            i = span.end;
            continue;
        }
        let ch = text[i..].chars().next()?;
        if ch.is_ascii_alphabetic() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            let word = &text[start..i];
            let lower = word.to_ascii_lowercase();
            if lower.len() >= 3
                && !words.is_known(&lower)
                && let Some(sug) = words.first_suggestion(&lower)
                && is_one_typo_away(&lower, &sug.to_ascii_lowercase())
            {
                let replacement = match_case(word, &sug);
                if replacement != word {
                    changed = true;
                }
                out.push_str(&replacement);
            } else {
                out.push_str(word);
            }
        } else {
            out.push(ch);
            i += ch.len_utf8();
        }
    }

    changed.then_some(out)
}

fn match_case(original: &str, suggestion: &str) -> String {
    if original.chars().all(|c| c.is_ascii_uppercase()) {
        suggestion.to_ascii_uppercase()
    } else if original
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_uppercase())
    {
        let mut chars = suggestion.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => String::new(),
        }
    } else {
        suggestion.to_ascii_lowercase()
    }
}

fn has_enough_latin_letters(text: &str) -> bool {
    let mut total_letters = 0usize;
    let mut latin_letters = 0usize;
    for ch in text.chars() {
        if ch.is_alphabetic() {
            total_letters += 1;
            if ch.script() == Script::Latin {
                latin_letters += 1;
            }
        }
    }
    if total_letters == 0 {
        return false;
    }
    (latin_letters as f64) / (total_letters as f64) >= LATIN_MIN_SHARE
}

fn extract_word_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();

    for ch in text.chars() {
        if ch.is_alphabetic() || (ch == '\'' && !cur.is_empty()) {
            for lc in ch.to_lowercase() {
                cur.push(lc);
            }
        } else if !cur.is_empty() {
            let trimmed = cur.trim_matches('\'');
            if trimmed.chars().count() >= 2 {
                tokens.push(trimmed.to_string());
            }
            cur.clear();
        }
    }
    if !cur.is_empty() {
        let trimmed = cur.trim_matches('\'');
        if trimmed.chars().count() >= 2 {
            tokens.push(trimmed.to_string());
        }
    }

    tokens
}

/// Returns `true` if `suggestion` differs from `word` only by two swapped adjacent letters
/// or one missing letter.
fn is_one_typo_away(word: &str, suggestion: &str) -> bool {
    let a: Vec<char> = word.chars().collect();
    let b: Vec<char> = suggestion.chars().collect();
    if a == b {
        return true;
    }

    // Two swapped adjacent letters: same length, differ at i and i+1 with a[i]==b[i+1], a[i+1]==b[i].
    if a.len() == b.len() && a.len() >= 2 {
        let diffs: Vec<usize> = (0..a.len()).filter(|&i| a[i] != b[i]).collect();
        if diffs.len() == 2 && diffs[1] == diffs[0] + 1 {
            let i = diffs[0];
            return a[i] == b[i + 1] && a[i + 1] == b[i];
        }
        return false;
    }

    // One missing letter in `word` compared to `suggestion` (e.g. "occured" -> "occurred").
    if a.len() + 1 == b.len() {
        let mut i = 0;
        let mut j = 0;
        let mut skipped = false;
        while i < a.len() && j < b.len() {
            if a[i] == b[j] {
                i += 1;
                j += 1;
            } else if !skipped {
                skipped = true;
                j += 1;
            } else {
                return false;
            }
        }
        return true;
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StubWords;

    impl WordLookup for StubWords {
        fn is_known(&self, w: &str) -> bool {
            matches!(
                w,
                "hi" | "the" | "meeting" | "is" | "at" | "noon" | "she" | "likes" | "coffee"
            )
        }

        fn first_suggestion(&self, w: &str) -> Option<String> {
            match w {
                "teh" => Some("the".to_string()),
                "occured" => Some("occurred".to_string()),
                _ => None,
            }
        }
    }

    #[test]
    fn gate_rejects_non_latin_and_hinglish_words() {
        let words = StubWords;
        assert_eq!(
            language_gate(&UserText::new("नमस्ते दोस्त"), &words),
            TextLanguage::NotEnglish
        );
        for w in ["acha", "haan", "nahi", "theek"] {
            assert_eq!(
                language_gate(&UserText::new(w), &words),
                TextLanguage::NotEnglish,
                "expected NotEnglish for {w}"
            );
        }
    }

    #[test]
    fn gate_accepts_english_and_single_typo_words() {
        let words = StubWords;
        assert_eq!(
            language_gate(&UserText::new("hi"), &words),
            TextLanguage::English
        );
        assert_eq!(
            language_gate(&UserText::new("teh"), &words),
            TextLanguage::English
        );
        assert_eq!(
            language_gate(&UserText::new("occured"), &words),
            TextLanguage::English
        );
        assert_eq!(
            language_gate(&UserText::new("the meeting is at noon"), &words),
            TextLanguage::English
        );
    }

    #[test]
    fn non_english_cases_are_never_changed() {
        let words = SpellbookWordLookup::load().expect("dict load");
        let cases = [
            "bhai kal milte hai",
            "yaar ye kaam abhi karna hai",
            "नमस्ते दोस्त",
            "acha",
            "haan",
            "nahi",
            "theek",
        ];
        for raw in cases {
            assert_eq!(
                language_gate(&UserText::new(raw), &words),
                TextLanguage::NotEnglish,
                "expected NotEnglish for: {raw}"
            );
        }
    }

    #[test]
    fn english_with_multiple_typos_is_english() {
        let words = SpellbookWordLookup::load().expect("dict load");
        assert_eq!(
            language_gate(&UserText::new("is there somee spelling mistae"), &words),
            TextLanguage::English
        );
    }

    #[test]
    fn quick_fix_fixes_clear_typos() {
        let words = SpellbookWordLookup::load().expect("dict load");
        let fixed = quick_fix_text("is there somee spelling mistae", &words);
        assert_eq!(fixed.as_deref(), Some("is there somee spelling mistake"));
    }
}
