//! Post-processing and rejection rules for model outputs (plan §10.5).

use std::collections::HashSet;

use unicode_script::{Script, UnicodeScript};

use crate::fastpath::contains_all_protected_spans;

use super::templates::PromptAction;
pub use crate::constant::FIX_MAX_EDIT_RATIO;

/// 40 language names that allow a new script when mentioned in a Rewrite instruction.
pub const LANGUAGE_NAMES: &[&str] = &[
    "arabic",
    "bengali",
    "bulgarian",
    "chinese",
    "croatian",
    "czech",
    "danish",
    "dutch",
    "english",
    "estonian",
    "finnish",
    "french",
    "german",
    "greek",
    "gujarati",
    "hebrew",
    "hindi",
    "hinglish",
    "hungarian",
    "indonesian",
    "italian",
    "japanese",
    "kannada",
    "korean",
    "malayalam",
    "marathi",
    "norwegian",
    "persian",
    "polish",
    "portuguese",
    "punjabi",
    "romanian",
    "russian",
    "spanish",
    "swedish",
    "tamil",
    "telugu",
    "thai",
    "turkish",
    "ukrainian",
    "urdu",
    "vietnamese",
];

/// Result of post-processing a raw model completion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostprocessOutcome {
    /// Cleaned output that passed all §10.5 checks.
    Accepted(String),
    /// Output failed a §10.5 check with a short reason.
    Rejected(&'static str),
}

/// Cleans and validates a raw completion according to plan §10.5.
pub fn postprocess_output(
    action: PromptAction,
    is_fix_variant: bool,
    input: &str,
    instruction: Option<&str>,
    raw_output: &str,
    stops: &[String],
) -> PostprocessOutcome {
    // 1. Stop at first stop string and trim.
    let mut text = raw_output;
    if let Some(pos) = stops
        .iter()
        .filter(|s| !s.is_empty())
        .filter_map(|s| text.find(s.as_str()))
        .min()
    {
        text = &text[..pos];
    }
    let mut cleaned = text.trim().to_string();

    // 2. Drop leading label line if followed by a newline.
    if let Some((first_line, rest)) = cleaned.split_once('\n') {
        let lower = first_line.trim().to_ascii_lowercase();
        if lower.starts_with("corrected text:")
            || lower.starts_with("rewritten text:")
            || lower.starts_with("improved prompt:")
            || lower.starts_with("here is")
            || lower.starts_with("here's")
        {
            cleaned = rest.trim().to_string();
        }
    }

    // 3. Strip wrapping quotes when input did not start with a quote.
    let trimmed_in = input.trim();
    if !trimmed_in.starts_with('"') && !trimmed_in.starts_with('\'') && !trimmed_in.starts_with('“')
    {
        cleaned = strip_wrapping_quotes(&cleaned).trim().to_string();
    }

    // 4. Rejections.
    if cleaned.is_empty() {
        return PostprocessOutcome::Rejected("empty");
    }

    if !instruction_allows_new_script(instruction) && introduces_new_script(trimmed_in, &cleaned) {
        return PostprocessOutcome::Rejected("new_script");
    }

    let in_len = trimmed_in.chars().count().max(1);
    let out_len = cleaned.chars().count();
    let len_ratio = (out_len as f64) / (in_len as f64);

    if action == PromptAction::Fix && !is_fix_variant {
        if !(0.5..=1.6).contains(&len_ratio) {
            return PostprocessOutcome::Rejected("fix_length_ratio");
        }
        let max_len = in_len.max(out_len);
        let edit_ratio = (levenshtein_chars(trimmed_in, &cleaned) as f64) / (max_len as f64);
        if edit_ratio > FIX_MAX_EDIT_RATIO {
            return PostprocessOutcome::Rejected("fix_edit_ratio");
        }
    } else if is_fix_variant && !(0.5..=1.8).contains(&len_ratio) {
        return PostprocessOutcome::Rejected("variant_length_ratio");
    }

    if (action == PromptAction::Fix || is_fix_variant)
        && !contains_all_protected_spans(trimmed_in, &cleaned)
    {
        return PostprocessOutcome::Rejected("missing_protected_span");
    }

    PostprocessOutcome::Accepted(cleaned)
}

/// Normalizes outer and internal whitespace for suggestion deduplication (plan §10.5).
pub fn normalize_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Returns `true` if `candidate` equals `quick_fix` or any item in `earlier_suggestions`
/// after whitespace normalization (plan §10.5).
pub fn is_duplicate_suggestion(
    candidate: &str,
    quick_fix: Option<&str>,
    earlier_suggestions: &[String],
) -> bool {
    let norm_candidate = normalize_whitespace(candidate);
    if let Some(qf) = quick_fix
        && normalize_whitespace(qf) == norm_candidate
    {
        return true;
    }
    earlier_suggestions
        .iter()
        .any(|prev| normalize_whitespace(prev) == norm_candidate)
}

/// Returns `true` if `output` contains letters of a Unicode script absent from `input`.
pub fn introduces_new_script(input: &str, output: &str) -> bool {
    let in_scripts = letter_scripts(input);
    for ch in output.chars() {
        if ch.is_alphabetic() {
            let s = ch.script();
            if s != Script::Common && s != Script::Inherited && !in_scripts.contains(&s) {
                return true;
            }
        }
    }
    false
}

/// Computes character-level Levenshtein distance between two strings.
pub fn levenshtein_chars(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    if a_chars.is_empty() {
        return b_chars.len();
    }
    if b_chars.is_empty() {
        return a_chars.len();
    }
    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut cur = vec![0usize; b_chars.len() + 1];
    for (i, &ca) in a_chars.iter().enumerate() {
        cur[0] = i + 1;
        for (j, &cb) in b_chars.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b_chars.len()]
}

fn letter_scripts(text: &str) -> HashSet<Script> {
    let mut set = HashSet::new();
    for ch in text.chars() {
        if ch.is_alphabetic() {
            let s = ch.script();
            if s != Script::Common && s != Script::Inherited {
                set.insert(s);
            }
        }
    }
    set
}

fn instruction_allows_new_script(instruction: Option<&str>) -> bool {
    let Some(inst) = instruction else {
        return false;
    };
    let lower = inst.to_ascii_lowercase();
    if lower.contains("translate") || lower.contains("script") {
        return true;
    }
    LANGUAGE_NAMES.iter().any(|lang| lower.contains(lang))
}

fn strip_wrapping_quotes(s: &str) -> &str {
    for (open, close) in [('"', '"'), ('\'', '\''), ('“', '”')] {
        if let Some(rest) = s.strip_prefix(open)
            && let Some(inner) = rest.strip_suffix(close)
        {
            return inner;
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postprocess_strips_label_and_wrapping_quotes() {
        let out = postprocess_output(
            PromptAction::Fix,
            false,
            "she dont like it",
            None,
            "Corrected text:\n\"She doesn't like it.\"<|im_end|>",
            &["<|im_end|>".to_string()],
        );
        assert_eq!(
            out,
            PostprocessOutcome::Accepted("She doesn't like it.".to_string())
        );
    }

    #[test]
    fn postprocess_rejects_new_script_unless_requested() {
        let rejected = postprocess_output(
            PromptAction::Fix,
            false,
            "hello world",
            None,
            "नमस्ते दुनिया",
            &[],
        );
        assert_eq!(rejected, PostprocessOutcome::Rejected("new_script"));

        let allowed = postprocess_output(
            PromptAction::Rewrite,
            false,
            "hello world",
            Some("translate to Hindi"),
            "नमस्ते दुनिया",
            &[],
        );
        assert_eq!(
            allowed,
            PostprocessOutcome::Accepted("नमस्ते दुनिया".to_string())
        );
    }

    #[test]
    fn postprocess_table_rules() {
        struct Case {
            name: &'static str,
            action: PromptAction,
            is_fix_variant: bool,
            input: &'static str,
            instruction: Option<&'static str>,
            raw_output: &'static str,
            stops: &'static [&'static str],
            expected: PostprocessOutcome,
        }

        let cases = [
            Case {
                name: "truncates_at_earliest_stop",
                action: PromptAction::Fix,
                is_fix_variant: false,
                input: "hello wrld",
                instruction: None,
                raw_output: "Hello world.<|im_end|>extra<|endoftext|>",
                stops: &["<|endoftext|>", "<|im_end|>", ""],
                expected: PostprocessOutcome::Accepted("Hello world.".to_string()),
            },
            Case {
                name: "drops_label_line_only_with_newline",
                action: PromptAction::ImprovePrompt,
                is_fix_variant: false,
                input: "write poem",
                instruction: None,
                raw_output: "Improved prompt:\nWrite a short poem.",
                stops: &[],
                expected: PostprocessOutcome::Accepted("Write a short poem.".to_string()),
            },
            Case {
                name: "preserves_wrapping_quotes_if_input_started_with_quote",
                action: PromptAction::Fix,
                is_fix_variant: false,
                input: "\"helo\"",
                instruction: None,
                raw_output: "\"hello\"",
                stops: &[],
                expected: PostprocessOutcome::Accepted("\"hello\"".to_string()),
            },
            Case {
                name: "rejects_empty_after_quote_strip",
                action: PromptAction::Fix,
                is_fix_variant: false,
                input: "hello",
                instruction: None,
                raw_output: "\"   \"",
                stops: &[],
                expected: PostprocessOutcome::Rejected("empty"),
            },
            Case {
                name: "rejects_fix_length_ratio_too_long",
                action: PromptAction::Fix,
                is_fix_variant: false,
                input: "hi there",
                instruction: None,
                raw_output: "hi there everyone in the whole room",
                stops: &[],
                expected: PostprocessOutcome::Rejected("fix_length_ratio"),
            },
            Case {
                name: "rejects_fix_edit_ratio_over_half",
                action: PromptAction::Fix,
                is_fix_variant: false,
                input: "abcdefghij",
                instruction: None,
                raw_output: "klmnopqrst",
                stops: &[],
                expected: PostprocessOutcome::Rejected("fix_edit_ratio"),
            },
            Case {
                name: "rejects_variant_length_ratio_out_of_range",
                action: PromptAction::Rewrite,
                is_fix_variant: true,
                input: "hello world",
                instruction: Some("Fix any mistakes and say it in a different way."),
                raw_output: "hi",
                stops: &[],
                expected: PostprocessOutcome::Rejected("variant_length_ratio"),
            },
            Case {
                name: "allows_variant_with_high_edit_ratio_within_length_bounds",
                action: PromptAction::Rewrite,
                is_fix_variant: true,
                input: "we was late",
                instruction: Some("Fix any mistakes and say it in a different way."),
                raw_output: "We arrived late.",
                stops: &[],
                expected: PostprocessOutcome::Accepted("We arrived late.".to_string()),
            },
            Case {
                name: "rejects_missing_protected_span_for_fix",
                action: PromptAction::Fix,
                is_fix_variant: false,
                input: "please send the updated report to raj@example.com before friday",
                instruction: None,
                raw_output: "Please send the updated report to Raj before Friday.",
                stops: &[],
                expected: PostprocessOutcome::Rejected("missing_protected_span"),
            },
            Case {
                name: "rejects_missing_protected_span_for_fix_variant",
                action: PromptAction::Rewrite,
                is_fix_variant: true,
                input: "check https://example.com/a for info",
                instruction: Some("Fix any mistakes and say it in a different way."),
                raw_output: "Check the website for info.",
                stops: &[],
                expected: PostprocessOutcome::Rejected("missing_protected_span"),
            },
            Case {
                name: "rewrite_non_variant_does_not_enforce_fix_edit_ratio",
                action: PromptAction::Rewrite,
                is_fix_variant: false,
                input: "hello",
                instruction: Some("make it formal"),
                raw_output: "Good morning, how may I assist you today?",
                stops: &[],
                expected: PostprocessOutcome::Accepted(
                    "Good morning, how may I assist you today?".to_string(),
                ),
            },
        ];

        for case in cases {
            let stops: Vec<String> = case.stops.iter().map(|s| (*s).to_string()).collect();
            let got = postprocess_output(
                case.action,
                case.is_fix_variant,
                case.input,
                case.instruction,
                case.raw_output,
                &stops,
            );
            assert_eq!(got, case.expected, "case={}", case.name);
        }
    }

    #[test]
    fn dedupe_normalizes_whitespace_against_quick_fix_and_earlier() {
        let earlier = vec!["Hello   world.".to_string()];
        assert!(is_duplicate_suggestion("  Hello\nworld.  ", None, &earlier));
        assert!(is_duplicate_suggestion(
            "Hello world!",
            Some("Hello   world!"),
            &earlier
        ));
        assert!(!is_duplicate_suggestion(
            "Hi world.",
            Some("Hello world!"),
            &earlier
        ));
    }
}
