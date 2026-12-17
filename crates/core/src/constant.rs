//! Typed domain constants for Handcraft (plan §7.4, §8.4, §10.1–§10.5, §11.3, §13.2, §13.4, §15, §23).

use std::time::Duration;

// ---------------------------------------------------------------------------
// Input & validation limits (§10.1, §11)
// ---------------------------------------------------------------------------

/// Maximum allowed character count for user input text.
pub const MAX_INPUT_CHARS: usize = 2_000;

/// Maximum allowed character count for inputs sent to the LLM (plan §8.4).
pub const LLM_MAX_INPUT_CHARS: usize = 600;

/// Default number of suggestions generated per assist request (plan §8.4).
pub const BATCH_SIZE: usize = 3;

/// Maximum allowed character count for a rewrite instruction.
pub const MAX_INSTRUCTION_CHARS: usize = 300;

// ---------------------------------------------------------------------------
// Prompt & sampling defaults (§10.1–§10.5, §23)
// ---------------------------------------------------------------------------

/// Bumped whenever any prompt text, few-shot, or sampling default changes (§23).
pub const TEMPLATE_VERSION: u32 = 4;

/// Maximum allowed token count for any action's prefix (system + few-shots; §10.1).
pub const MAX_PREFIX_TOKENS: usize = 200;

/// Maximum normalized Levenshtein edit ratio allowed for Fix suggestion 1 (§10.5).
pub const FIX_MAX_EDIT_RATIO: f64 = 0.5;

/// Default sampling temperature for variant suggestions (§10.4).
pub const DEFAULT_TEMP: f32 = 0.8;

/// Default top-k sampling cutoff (§10.4).
pub const DEFAULT_TOP_K: i32 = 20;

/// Default top-p nucleus sampling threshold (§10.4).
pub const DEFAULT_TOP_P: f32 = 0.95;

/// Default min-p sampling threshold (§10.4).
pub const DEFAULT_MIN_P: f32 = 0.05;

/// Default base RNG seed (`seed = DEFAULT_SEED_BASE + index`; §10.4).
pub const DEFAULT_SEED_BASE: u32 = 20_261_215;

/// Maximum number of suggestions generated per request (§10.4).
pub const MAX_SUGGESTIONS: usize = 10;

// ---------------------------------------------------------------------------
// Inference & worker (§8.4, §23)
// ---------------------------------------------------------------------------

/// Whether variant generation runs in parallel sequences (§23).
pub const PARALLEL_VARIANTS: bool = true;

/// Whether opening the popup automatically starts Fix (§8.4, Q8).
pub const AUTO_FIX_ON_OPEN: bool = true;

/// Idle duration after which the inference worker unloads the model (§8.4).
pub const WORKER_IDLE_TIMEOUT: Duration = Duration::from_secs(300);

/// Maximum duration allowed for a single inference request (§8.4).
pub const WORKER_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

// ---------------------------------------------------------------------------
// Cache & storage (§7.4)
// ---------------------------------------------------------------------------

/// Maximum number of cached suggestion entries retained in SQLite (§7.4).
pub const CACHE_MAX_ENTRIES: usize = 10_000;

/// Time-to-live for cached suggestion entries (30 days; §7.4).
pub const CACHE_TTL: Duration = Duration::from_secs(30 * 24 * 60 * 60);

// ---------------------------------------------------------------------------
// OS text bridge & UI (§11.3, §23)
// ---------------------------------------------------------------------------

/// Delay after simulating paste/copy to let the target app settle (T0.3 / §11.3 / §23).
pub const PASTE_SETTLE: Duration = Duration::from_millis(150);

/// Timeout for UI Automation / accessibility calls (§11.3).
pub const UIA_TIMEOUT: Duration = Duration::from_millis(500);

/// Auto-dismiss duration for UI toast notifications.
pub const TOAST_DURATION: Duration = Duration::from_millis(3_800);

// ---------------------------------------------------------------------------
// Hardware estimation & model recommendation (§13.2, §13.4, §23)
// ---------------------------------------------------------------------------

/// Memory-bandwidth to decode tokens/s scaling factor (T0.6 / §13.2 / §23).
pub const K_DECODE: f64 = 0.30;

/// Prefill-to-decode throughput ratio used in first-token latency estimation (§13.2).
pub const PREFILL_DECODE_RATIO: f64 = 3.5;

/// Throughput multiplier applied on CPUs without AVX2 (§13.2).
pub const NO_AVX2_FACTOR: f64 = 0.4;

/// Maximum share of total system RAM a recommended model may require (§13.4).
pub const RAM_SHARE_MAX: f64 = 0.25;

/// Minimum acceptable decode speed in tokens per second for recommendation (§13.4).
pub const MIN_DECODE_TPS: f64 = 12.0;

/// Maximum acceptable time to first token in milliseconds for recommendation (§13.4).
pub const MAX_FIRST_TOKEN_MS: u32 = 1_500;

// ---------------------------------------------------------------------------
// Language gate (§15)
// ---------------------------------------------------------------------------

/// Minimum share of Latin-script letters required for English text (§15.2).
pub const LATIN_MIN_SHARE: f64 = 0.95;

/// Minimum share of known English word tokens required for English text (§15.2).
pub const ENGLISH_MIN_KNOWN: f64 = 0.75;

/// Maximum token count considered a short input in the language gate (§15.2).
pub const SHORT_TEXT_MAX_TOKENS: usize = 2;
