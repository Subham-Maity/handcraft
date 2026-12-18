//! Finds the sentence the user just wrote inside a paragraph.
//!
//! Offsets are UTF-16 code units, because that is what Windows UI Automation counts.

use thiserror::Error;

/// Longest sentence auto mode will send to the engine.
pub const MAX_AUTO_SENTENCE_CHARS: usize = 400;

/// The sentence found around the caret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentenceSpan {
    /// Start offset in the paragraph, UTF-16 code units.
    pub start_utf16: usize,
    /// End offset (exclusive) in the paragraph, UTF-16 code units.
    pub end_utf16: usize,
    /// The sentence text without outer whitespace.
    pub text: String,
}

/// Why no sentence was returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SentenceError {
    /// Nothing but whitespace before the caret.
    #[error("There is no sentence yet.")]
    Empty,
    /// The caret sits in the middle of a word the person is still typing.
    #[error("The last word is not finished.")]
    MidWord,
    /// The sentence is longer than auto mode handles.
    #[error("The sentence is too long for auto mode.")]
    TooLong,
}

fn is_terminator(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '…')
}

/// A character after which the typed word counts as finished.
fn finishes_word(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '.' | '!' | '?' | ',' | ';' | ':' | ')' | '"' | '\'' | '…'
        )
}

/// Returns the sentence the caret is in (or has just finished).
///
/// The caret must sit after whitespace or punctuation, so a half-typed word is never "fixed".
pub fn current_sentence(
    paragraph: &str,
    caret_utf16: usize,
) -> Result<SentenceSpan, SentenceError> {
    // (char, utf16 offset of the char)
    let mut chars: Vec<(char, usize)> = Vec::with_capacity(paragraph.len());
    let mut off = 0usize;
    for c in paragraph.chars() {
        chars.push((c, off));
        off += c.len_utf16();
    }
    let total_utf16 = off;

    // Index of the first char at or after the caret.
    let caret_idx = chars
        .iter()
        .position(|&(_, o)| o >= caret_utf16.min(total_utf16))
        .unwrap_or(chars.len());

    // Last non-whitespace char before the caret.
    let Some(last) = chars[..caret_idx]
        .iter()
        .rposition(|&(c, _)| !c.is_whitespace())
    else {
        return Err(SentenceError::Empty);
    };
    // The char directly before the caret must finish a word.
    if !finishes_word(chars[caret_idx - 1].0) {
        return Err(SentenceError::MidWord);
    }

    // Walk back to the start of this sentence.
    let mut start = 0usize;
    let mut i = last;
    while i > 0 {
        let prev = chars[i - 1].0;
        let here_is_ws = chars[i].0.is_whitespace();
        if prev == '\n' || (is_terminator(prev) && here_is_ws && i - 1 != last) {
            start = i;
            break;
        }
        // Terminator at `last` itself ends this sentence; look further back.
        i -= 1;
    }
    // Skip leading whitespace.
    while start < chars.len() && chars[start].0.is_whitespace() {
        start += 1;
    }
    if start > last {
        return Err(SentenceError::Empty);
    }

    // Walk forward to the end of this sentence.
    let mut end = last + 1;
    if !is_terminator(chars[last].0) {
        let mut j = last + 1;
        while j < chars.len() {
            let c = chars[j].0;
            if c == '\n' {
                break;
            }
            end = j + 1;
            if is_terminator(c) && chars.get(j + 1).is_none_or(|&(n, _)| n.is_whitespace()) {
                break;
            }
            j += 1;
        }
        // Do not keep trailing whitespace.
        while end > start && chars[end - 1].0.is_whitespace() {
            end -= 1;
        }
    }

    let text: String = chars[start..end].iter().map(|&(c, _)| c).collect();
    if text.chars().count() > MAX_AUTO_SENTENCE_CHARS {
        return Err(SentenceError::TooLong);
    }
    let start_utf16 = chars[start].1;
    let end_utf16 = chars.get(end).map_or(total_utf16, |&(_, o)| o);
    Ok(SentenceSpan {
        start_utf16,
        end_utf16,
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_end(s: &str) -> Result<SentenceSpan, SentenceError> {
        current_sentence(s, s.encode_utf16().count())
    }

    #[test]
    fn finds_the_sentence_just_finished() {
        let s = at_end("Hello there. i recieved your mesage yesterday. ").expect("span");
        assert_eq!(s.text, "i recieved your mesage yesterday.");
        assert_eq!(s.start_utf16, 13);
    }

    #[test]
    fn works_without_a_terminator_after_a_space() {
        let s = at_end("we was late becuase the bus ").expect("span");
        assert_eq!(s.text, "we was late becuase the bus");
        assert_eq!(s.start_utf16, 0);
    }

    #[test]
    fn mid_word_is_skipped() {
        assert_eq!(at_end("we was late becua"), Err(SentenceError::MidWord));
    }

    #[test]
    fn empty_and_whitespace_only_have_no_sentence() {
        assert_eq!(at_end(""), Err(SentenceError::Empty));
        assert_eq!(at_end("   \n  "), Err(SentenceError::Empty));
    }

    #[test]
    fn newline_is_a_boundary() {
        let s = at_end("first line\nsecond lien ").expect("span");
        assert_eq!(s.text, "second lien");
    }

    #[test]
    fn caret_in_the_middle_extends_to_the_end_of_that_sentence() {
        let p = "One two. Thre four five. Six.";
        let caret = "One two. Thre ".encode_utf16().count();
        let s = current_sentence(p, caret).expect("span");
        assert_eq!(s.text, "Thre four five.");
    }

    #[test]
    fn utf16_offsets_count_astral_characters_as_two() {
        let p = "😀 teh cat ";
        let s = at_end(p).expect("span");
        assert_eq!(s.start_utf16, 0);
        assert_eq!(s.text, "😀 teh cat");
        assert_eq!(s.end_utf16, "😀 teh cat".encode_utf16().count());
    }

    #[test]
    fn very_long_sentences_are_refused() {
        let long = format!("{} ", "word ".repeat(100));
        assert_eq!(at_end(&long), Err(SentenceError::TooLong));
    }

    #[test]
    fn decimals_do_not_split_sentences() {
        let s = at_end("The value is 3.5 percent ").expect("span");
        assert_eq!(s.text, "The value is 3.5 percent");
    }
}

/// Returns the part of `text` between two UTF-16 offsets, or `None` if either offset is
/// out of range or falls inside a surrogate pair.
pub fn slice_utf16(text: &str, start: usize, end: usize) -> Option<String> {
    if start > end {
        return None;
    }
    let mut off = 0usize;
    let mut out = String::new();
    let mut started = start == 0;
    for c in text.chars() {
        if off == start {
            started = true;
        }
        if off == end {
            return started.then_some(out);
        }
        if started {
            out.push(c);
        }
        off += c.len_utf16();
        if off > end {
            return None;
        }
    }
    if off == start {
        started = true;
    }
    (off == end && started).then_some(out)
}

#[cfg(test)]
mod slice_tests {
    use super::slice_utf16;

    #[test]
    fn slices_by_utf16_offsets() {
        assert_eq!(slice_utf16("ab😀cd", 2, 4).as_deref(), Some("😀"));
        assert_eq!(slice_utf16("abc", 1, 3).as_deref(), Some("bc"));
        assert_eq!(slice_utf16("abc", 3, 3).as_deref(), Some(""));
        assert_eq!(slice_utf16("ab😀", 3, 4), None);
        assert_eq!(slice_utf16("abc", 2, 9), None);
    }
}
