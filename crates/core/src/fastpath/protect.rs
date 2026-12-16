//! Protected-span scanners (plan §15.3) used by both Quick fix and Fix post-processing.

/// Half-open character-index span `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharSpan {
    /// Inclusive start character offset.
    pub start: usize,
    /// Exclusive end character offset.
    pub end: usize,
}

impl CharSpan {
    /// Returns `true` if `self` and `other` share at least one character index.
    pub fn overlaps(self, other: Self) -> bool {
        self.start < other.end && other.start < self.end
    }
}

/// Finds protected spans (URLs, emails, `@mentions`, `#tags`, `` `code` ``,
/// numbers with units, file paths, and emoji sequences).
pub fn find_protected_spans(text: &str) -> Vec<CharSpan> {
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut i = 0;

    while i < len {
        // 1. Backtick code spans (`...`)
        if chars[i] == '`'
            && let Some(close_rel) = chars[i + 1..].iter().position(|&c| c == '`')
        {
            let end = i + 1 + close_rel + 1;
            spans.push(CharSpan { start: i, end });
            i = end;
            continue;
        }

        // 2. URLs (scheme://... or www....)
        if is_token_start(&chars, i) {
            let token_end = scan_non_whitespace(&chars, i);
            let token: String = chars[i..token_end].iter().collect();
            let trimmed_end = trim_trailing_punct_end(&chars, i, token_end);

            if is_url(&token)
                || is_email(&token)
                || is_file_path(&token)
                || is_number_with_unit(&chars[i..trimmed_end])
            {
                if trimmed_end > i {
                    spans.push(CharSpan {
                        start: i,
                        end: trimmed_end,
                    });
                }
                i = token_end;
                continue;
            }
        }

        // 3. @mentions and #tags
        if (chars[i] == '@' || chars[i] == '#')
            && (i == 0 || !chars[i - 1].is_alphanumeric())
            && i + 1 < len
            && is_ident_char(chars[i + 1])
        {
            let mut end = i + 1;
            while end < len && (is_ident_char(chars[end]) || chars[end] == '-' || chars[end] == '.')
            {
                end += 1;
            }
            let end = trim_trailing_dots(&chars, i, end);
            spans.push(CharSpan { start: i, end });
            i = end;
            continue;
        }

        // 4. Emoji / symbol sequences (non-ASCII symbols outside normal punctuation/letters)
        if is_emoji_start(chars[i]) {
            let mut end = i + 1;
            while end < len && (is_emoji_cont(chars[end]) || is_emoji_start(chars[end])) {
                end += 1;
            }
            spans.push(CharSpan { start: i, end });
            i = end;
            continue;
        }

        i += 1;
    }

    spans
}

/// Returns `true` if every protected span substring in `input` still appears in `output`.
pub fn contains_all_protected_spans(input: &str, output: &str) -> bool {
    let chars: Vec<char> = input.chars().collect();
    for span in find_protected_spans(input) {
        let sub: String = chars[span.start..span.end].iter().collect();
        if !output.contains(&sub) {
            return false;
        }
    }
    true
}

/// Strips protected spans from `text`, replacing them with spaces so adjacent words stay separate.
pub fn strip_protected_spans(text: &str) -> String {
    let spans = find_protected_spans(text);
    if spans.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    for (idx, ch) in text.chars().enumerate() {
        if spans.iter().any(|s| idx >= s.start && idx < s.end) {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}

fn is_token_start(chars: &[char], i: usize) -> bool {
    !chars[i].is_whitespace() && (i == 0 || chars[i - 1].is_whitespace())
}

fn scan_non_whitespace(chars: &[char], start: usize) -> usize {
    let mut end = start;
    while end < chars.len() && !chars[end].is_whitespace() {
        end += 1;
    }
    end
}

fn trim_trailing_punct_end(chars: &[char], start: usize, mut end: usize) -> usize {
    while end > start
        && matches!(
            chars[end - 1],
            '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']'
        )
    {
        end -= 1;
    }
    end
}

fn trim_trailing_dots(chars: &[char], start: usize, mut end: usize) -> usize {
    while end > start && chars[end - 1] == '.' {
        end -= 1;
    }
    end
}

fn is_url(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("www.")
}

fn is_email(token: &str) -> bool {
    let Some((local, domain)) = token.split_once('@') else {
        return false;
    };
    !local.is_empty() && !domain.is_empty() && domain.contains('.') && !domain.ends_with('.')
}

fn is_file_path(token: &str) -> bool {
    let bytes = token.as_bytes();
    let is_win_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    is_win_drive
        || token.starts_with("~/")
        || token.starts_with("./")
        || (token.starts_with('/') && token.len() > 1 && token[1..].contains('/'))
}

fn is_number_with_unit(chars: &[char]) -> bool {
    if chars.len() < 2 || !chars[0].is_ascii_digit() {
        return false;
    }
    let mut seen_alpha = false;
    for &c in chars {
        if c.is_ascii_alphabetic() {
            seen_alpha = true;
        } else if !(c.is_ascii_digit() || c == '.' || c == ',') {
            return false;
        }
    }
    seen_alpha
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_emoji_start(c: char) -> bool {
    let cp = c as u32;
    (0x1F300..=0x1FAFF).contains(&cp) || (0x2600..=0x27BF).contains(&cp)
}

fn is_emoji_cont(c: char) -> bool {
    let cp = c as u32;
    cp == 0x200D
        || cp == 0xFE0F
        || cp == 0xFE0E
        || (0x1F3FB..=0x1F3FF).contains(&cp)
        || (0x1F300..=0x1FAFF).contains(&cp)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extract(text: &str) -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        find_protected_spans(text)
            .into_iter()
            .map(|s| chars[s.start..s.end].iter().collect())
            .collect()
    }

    #[test]
    fn protect_finds_urls_emails_mentions_code_units_and_emojis() {
        let text = "Check https://example.com/a, www.test.org, user@example.com, @alice, #rust, `fn main()`, 5pm, C:\\work\\a.rs, and 🚀!";
        let found = extract(text);
        assert!(found.contains(&"https://example.com/a".to_string()));
        assert!(found.contains(&"www.test.org".to_string()));
        assert!(found.contains(&"user@example.com".to_string()));
        assert!(found.contains(&"@alice".to_string()));
        assert!(found.contains(&"#rust".to_string()));
        assert!(found.contains(&"`fn main()`".to_string()));
        assert!(found.contains(&"5pm".to_string()));
        assert!(found.contains(&"C:\\work\\a.rs".to_string()));
        assert!(found.contains(&"🚀".to_string()));
    }

    #[test]
    fn protect_checks_all_spans_preserved() {
        assert!(contains_all_protected_spans(
            "Email user@example.com at 5pm",
            "Please email user@example.com at 5pm."
        ));
        assert!(!contains_all_protected_spans(
            "Email user@example.com at 5pm",
            "Please email someone at 5pm."
        ));
    }
}
