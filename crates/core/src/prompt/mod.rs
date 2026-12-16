//! Prompt templates, segment assembly, and post-processing.

pub mod format;
pub mod postprocess;
pub mod templates;

pub use format::{
    assemble_fix_variant_request, assemble_prefix, assemble_request, max_tokens,
    seed_base_from_hash, segments_to_string,
};
pub use postprocess::{
    FIX_MAX_EDIT_RATIO, PostprocessOutcome, introduces_new_script, is_duplicate_suggestion,
    levenshtein_chars, normalize_whitespace, postprocess_output,
};
pub use templates::{
    FIX_FEW_SHOTS, FIX_SYSTEM_PROMPT, FIX_VARIANT_INSTRUCTION, IMPROVE_FEW_SHOTS,
    IMPROVE_SYSTEM_PROMPT, MAX_PREFIX_TOKENS, PromptAction, REWRITE_FEW_SHOTS,
    REWRITE_SYSTEM_PROMPT, TEMPLATE_VERSION,
};
