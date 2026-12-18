//! Decides whether a model result may be applied silently.

use crate::fastpath::contains_all_protected_spans;
use crate::prompt::postprocess::levenshtein_chars;

/// Most characters (as a share of the longer text) auto mode may change on its own.
pub const AUTO_MAX_EDIT_RATIO: f64 = 0.30;

/// Most words auto mode may change on its own.
pub const AUTO_MAX_CHANGED_WORDS: usize = 8;

/// What to do with a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoDecision {
    /// The text is already fine.
    LooksGood,
    /// Safe to replace silently.
    Apply {
        /// Number of words that differ.
        changed_words: usize,
    },
    /// Valid, but too big or risky to apply without the person's say-so.
    Suggest {
        /// Number of words that differ.
        changed_words: usize,
    },
}

/// Counts words that differ between `a` and `b` (longest common subsequence of words).
pub fn changed_words(a: &str, b: &str) -> usize {
    let aw: Vec<&str> = a.split_whitespace().collect();
    let bw: Vec<&str> = b.split_whitespace().collect();
    let mut dp = vec![vec![0usize; bw.len() + 1]; aw.len() + 1];
    for i in 1..=aw.len() {
        for j in 1..=bw.len() {
            dp[i][j] = if aw[i - 1] == bw[j - 1] {
                dp[i - 1][j - 1] + 1
            } else {
                dp[i - 1][j].max(dp[i][j - 1])
            };
        }
    }
    aw.len().max(bw.len()) - dp[aw.len()][bw.len()]
}

/// Compares the original text with the engine's result.
pub fn decide(original: &str, fixed: &str) -> AutoDecision {
    let original = original.trim();
    let fixed = fixed.trim();
    if original == fixed || original.split_whitespace().eq(fixed.split_whitespace()) {
        return AutoDecision::LooksGood;
    }
    let words = changed_words(original, fixed);
    let orig_word_count = original.split_whitespace().count();
    let max_changed_words = AUTO_MAX_CHANGED_WORDS.max(orig_word_count * 35 / 100);
    let longest = original.chars().count().max(fixed.chars().count()).max(1);
    let edit_ratio = levenshtein_chars(original, fixed) as f64 / longest as f64;
    let len_ratio = fixed.chars().count() as f64 / original.chars().count().max(1) as f64;

    let safe = edit_ratio <= AUTO_MAX_EDIT_RATIO
        && words <= max_changed_words
        && (0.85..=1.20).contains(&len_ratio)
        && fixed.matches('\n').count() == original.matches('\n').count()
        && contains_all_protected_spans(original, fixed);

    if safe {
        AutoDecision::Apply {
            changed_words: words.max(1),
        }
    } else {
        AutoDecision::Suggest {
            changed_words: words.max(1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_text_looks_good() {
        assert_eq!(
            decide("Hello there.", " Hello there. "),
            AutoDecision::LooksGood
        );
    }

    #[test]
    fn small_typo_fix_is_applied() {
        assert_eq!(
            decide(
                "i recieved your mesage yesterday",
                "I received your message yesterday"
            ),
            AutoDecision::Apply { changed_words: 3 }
        );
    }

    #[test]
    fn big_rewrite_is_only_suggested() {
        let d = decide(
            "write email to manager asking for 2 days leave next week",
            "Dear Manager, I would like to request two days of leave starting next week. Thank you.",
        );
        assert!(matches!(d, AutoDecision::Suggest { .. }));
    }

    #[test]
    fn dropping_a_url_is_only_suggested() {
        let d = decide(
            "see https://example.com/a?b=1 for detials",
            "see the site for details",
        );
        assert!(matches!(d, AutoDecision::Suggest { .. }), "{d:?}");
    }

    #[test]
    fn word_diff_counts_replacements_and_insertions() {
        assert_eq!(changed_words("a b c", "a x c"), 1);
        assert_eq!(changed_words("a b c", "a b c d"), 1);
        assert_eq!(changed_words("", ""), 0);
    }

    #[test]
    fn long_typo_heavy_paragraph_is_applied() {
        let orig = "The quick brown fox jumps over the lazy dog while typing \
            teh mesage yesterdy becuase recieveing emails from freinds is \
            improtant for everyon working on this projct today and tomorow \
            with careful attention to all the small details we wrote here.";
        let fixed = "The quick brown fox jumps over the lazy dog while typing \
            the message yesterday because receiving emails from friends is \
            important for everyone working on this project today and tomorrow \
            with careful attention to all the small details we wrote here.";
        assert_eq!(
            decide(orig, fixed),
            AutoDecision::Apply { changed_words: 10 }
        );
    }
}
