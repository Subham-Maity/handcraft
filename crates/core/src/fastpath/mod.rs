//! English-dominance language gate and protected spans.
//!
//! Rule-based dictionary Quick fix is available for obvious one-typo words; the model handles everything else.

pub mod gate;
pub mod protect;

pub use gate::{
    ENGLISH_MIN_KNOWN, LATIN_MIN_SHARE, SpellbookWordLookup, TextLanguage, WordLookup,
    language_gate,
};
pub use protect::{CharSpan, contains_all_protected_spans, find_protected_spans};
