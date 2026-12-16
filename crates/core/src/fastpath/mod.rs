//! English-dominance language gate and protected spans (plan §15.2, §15.3).
//!
//! Rule-based Quick fix was evaluated in T0.10 and marked NO-GO; Fix relies on the model only.

pub mod gate;
pub mod protect;

pub use gate::{
    ENGLISH_MIN_KNOWN, LATIN_MIN_SHARE, SpellbookWordLookup, TextLanguage, WordLookup,
    language_gate,
};
pub use protect::{CharSpan, contains_all_protected_spans, find_protected_spans};
