//! Typed domain constants for Handcraft.

use std::time::Duration;

// ---------------------------------------------------------------------------
// Input & validation limits
// ---------------------------------------------------------------------------

/// Maximum allowed character count for user input text.
pub const MAX_INPUT_CHARS: usize = 2_000;

/// Maximum allowed character count for inputs sent to the LLM.
pub const LLM_MAX_INPUT_CHARS: usize = 600;

/// Default number of suggestions generated per assist request.
pub const BATCH_SIZE: usize = 3;

/// Maximum allowed character count for a rewrite instruction.
pub const MAX_INSTRUCTION_CHARS: usize = 300;

// ---------------------------------------------------------------------------
// Prompt & sampling defaults
// ---------------------------------------------------------------------------

/// Bumped whenever any prompt text, few-shot, or sampling default changes.
pub const TEMPLATE_VERSION: u32 = 4;

/// Maximum allowed token count for any action's prefix (system + few-shots).
pub const MAX_PREFIX_TOKENS: usize = 200;

/// Maximum normalized Levenshtein edit ratio allowed for Fix suggestion 1.
pub const FIX_MAX_EDIT_RATIO: f64 = 0.5;

/// Default sampling temperature for variant suggestions.
pub const DEFAULT_TEMP: f32 = 0.8;

/// Default top-k sampling cutoff.
pub const DEFAULT_TOP_K: i32 = 20;

/// Default top-p nucleus sampling threshold.
pub const DEFAULT_TOP_P: f32 = 0.95;

/// Default min-p sampling threshold.
pub const DEFAULT_MIN_P: f32 = 0.05;

/// Default base RNG seed (`seed = DEFAULT_SEED_BASE + index`).
pub const DEFAULT_SEED_BASE: u32 = 20_261_215;

/// Maximum number of suggestions generated per request.
pub const MAX_SUGGESTIONS: usize = 10;

// ---------------------------------------------------------------------------
// Inference & worker
// ---------------------------------------------------------------------------

/// Whether variant generation runs in parallel sequences.
pub const PARALLEL_VARIANTS: bool = true;

/// Whether opening the popup automatically starts Fix.
pub const AUTO_FIX_ON_OPEN: bool = true;

/// Idle duration after which the inference worker unloads the model.
pub const WORKER_IDLE_TIMEOUT: Duration = Duration::from_secs(300);

/// Maximum duration allowed for a single inference request.
pub const WORKER_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

// ---------------------------------------------------------------------------
// Cache & storage
// ---------------------------------------------------------------------------

/// Maximum number of cached suggestion entries retained in SQLite.
pub const CACHE_MAX_ENTRIES: usize = 10_000;

/// Time-to-live for cached suggestion entries (30 days).
pub const CACHE_TTL: Duration = Duration::from_secs(30 * 24 * 60 * 60);

// ---------------------------------------------------------------------------
// OS text bridge & UI
// ---------------------------------------------------------------------------

/// Delay after simulating paste/copy to let the target app settle.
pub const PASTE_SETTLE: Duration = Duration::from_millis(150);

/// Timeout for UI Automation / accessibility calls.
pub const UIA_TIMEOUT: Duration = Duration::from_millis(500);

/// Auto-dismiss duration for UI toast notifications.
pub const TOAST_DURATION: Duration = Duration::from_millis(3_800);

// ---------------------------------------------------------------------------
// Hardware estimation & model recommendation
// ---------------------------------------------------------------------------

/// Memory-bandwidth to decode tokens/s scaling factor.
pub const K_DECODE: f64 = 0.30;

/// Prefill-to-decode throughput ratio used in first-token latency estimation.
pub const PREFILL_DECODE_RATIO: f64 = 3.5;

/// Throughput multiplier applied on CPUs without AVX2.
pub const NO_AVX2_FACTOR: f64 = 0.4;

/// Maximum share of total system RAM a recommended model may require.
pub const RAM_SHARE_MAX: f64 = 0.25;

/// Minimum acceptable decode speed in tokens per second for recommendation.
pub const MIN_DECODE_TPS: f64 = 12.0;

/// Maximum acceptable time to first token in milliseconds for recommendation.
pub const MAX_FIRST_TOKEN_MS: u32 = 1_500;

// ---------------------------------------------------------------------------
// Language gate
// ---------------------------------------------------------------------------

/// Minimum share of Latin-script letters required for English text.
pub const LATIN_MIN_SHARE: f64 = 0.95;

/// Minimum share of known English word tokens required for English text.
pub const ENGLISH_MIN_KNOWN: f64 = 0.75;

/// Maximum token count considered a short input in the language gate.
pub const SHORT_TEXT_MAX_TOKENS: usize = 2;
