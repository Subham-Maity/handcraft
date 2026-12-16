//! Asynchronous inference engine trait and request/event types (plan §6).

use std::path::PathBuf;

use tokio::sync::mpsc;

use crate::BoxFuture;
use crate::catalog::PromptFormat;
use crate::prompt::PromptAction;

use super::error::InferenceError;
use super::protocol::{SamplingConfig, TextSegment};

/// Default context window size (`N_CTX`, plan §8.4).
pub const DEFAULT_N_CTX: u32 = 1024;

/// Model metadata required by [`InferenceEngine::ensure_loaded`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelConfig {
    /// Stable model identifier (e.g. `qwen3.5-0.8b-q4km`).
    pub id: String,
    /// Path to the `.gguf` file on disk.
    pub path: PathBuf,
    /// Lowercase hex SHA-256 digest of the model file (first 8 chars used for prefix `file_id`).
    pub sha256: String,
    /// Prompt format markers used to assemble action prefixes.
    pub prompt_format: PromptFormat,
    /// Minimum available RAM (MiB) required before loading; `0` skips the pre-check.
    pub ram_required_mb: u64,
}

/// Runtime parameters passed to [`InferenceEngine::ensure_loaded`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeParams {
    /// Context window size (`N_CTX`).
    pub n_ctx: u32,
    /// Decode thread count.
    pub n_threads: i32,
    /// Prefill batch thread count.
    pub n_threads_batch: i32,
    /// Whether to memory-map the model file.
    pub use_mmap: bool,
    /// Directory for serialized prefix-state `.bin` files.
    pub prefix_dir: PathBuf,
}

impl Default for RuntimeParams {
    fn default() -> Self {
        Self {
            n_ctx: DEFAULT_N_CTX,
            n_threads: 2,
            n_threads_batch: 2,
            use_mmap: true,
            prefix_dir: PathBuf::new(),
        }
    }
}

/// Metadata returned when a model is loaded (or reused if already loaded).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadInfo {
    /// Load duration in milliseconds (`0` when already loaded).
    pub load_ms: u64,
    /// Model's native training context length (`n_ctx_train`).
    pub n_ctx_train: u32,
    /// Peak resident set size in bytes.
    pub peak_rss_bytes: u64,
    /// `true` when the engine was already loaded with this model and did not reload.
    pub already_loaded: bool,
}

/// Current lifecycle status of an [`InferenceEngine`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineStatus {
    /// No worker process is running.
    Unloaded,
    /// Worker is starting or loading a model.
    Loading,
    /// Worker is loaded and idle.
    Ready {
        /// Loaded model ID.
        model_id: String,
    },
    /// Worker is currently running a generation or benchmark.
    Busy,
    /// Worker entered an error state.
    Failed(String),
}

/// Request to generate one or more suggestions from a prepared prefix.
#[derive(Debug, Clone, PartialEq)]
pub struct GenerateRequest {
    /// Monotonically increasing request ID.
    pub id: u64,
    /// Writing action whose prefix is used.
    pub action: PromptAction,
    /// Request-specific prompt segments (user turn + generation prefix).
    pub segments: Vec<TextSegment>,
    /// First suggestion index to generate.
    pub start_index: u8,
    /// Number of suggestions to generate.
    pub count: u8,
    /// Maximum tokens per suggestion.
    pub max_tokens: u32,
    /// Stop strings.
    pub stop: Vec<String>,
    /// Sampling parameters.
    pub sampling: SamplingConfig,
}

/// Streaming event emitted by [`InferenceEngine::generate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InferenceEvent {
    /// One decoded UTF-8 piece streamed during generation.
    Token {
        /// Request ID.
        request_id: u64,
        /// Suggestion index.
        index: u8,
        /// Decoded piece.
        piece: String,
    },
    /// One suggestion finished generating.
    Done {
        /// Request ID.
        request_id: u64,
        /// Suggestion index.
        index: u8,
        /// Full generated text.
        text: String,
        /// Number of tokens generated.
        tokens: u32,
        /// Elapsed milliseconds for this suggestion.
        ms: u32,
        /// `true` if `max_tokens` was reached without EOG or stop string.
        truncated: bool,
    },
    /// Generation was cancelled.
    Cancelled {
        /// Request ID.
        request_id: u64,
    },
}

/// Alias matching plan §6 naming.
pub type GenerateEvent = InferenceEvent;

/// Request for a prefill/decode benchmark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchRequest {
    /// Writing action whose prefix is used.
    pub action: PromptAction,
    /// Input segments.
    pub segments: Vec<TextSegment>,
    /// Number of tokens to decode.
    pub decode_tokens: u32,
}

/// Result of a prefill/decode benchmark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchResult {
    /// Prefill token count.
    pub prefill_tokens: usize,
    /// Prefill duration in milliseconds.
    pub prefill_ms: u64,
    /// Decode token count.
    pub decode_tokens: u32,
    /// Decode duration in milliseconds.
    pub decode_ms: u64,
    /// Peak resident set size in bytes.
    pub peak_rss_bytes: u64,
}

/// Asynchronous inference engine abstraction (plan §6).
pub trait InferenceEngine: Send + Sync {
    /// Ensures `model` is loaded with `params` (no-op if the same model is already loaded).
    fn ensure_loaded<'a>(
        &'a self,
        model: &'a ModelConfig,
        params: RuntimeParams,
    ) -> BoxFuture<'a, Result<LoadInfo, InferenceError>>;

    /// Streams [`InferenceEvent`]s for suggestions `start_index..start_index+count` into `events`.
    fn generate<'a>(
        &'a self,
        req: GenerateRequest,
        events: mpsc::Sender<InferenceEvent>,
    ) -> BoxFuture<'a, Result<(), InferenceError>>;

    /// Cancels an in-flight generation request.
    fn cancel(&self, request_id: u64);

    /// Gracefully unloads the model and stops the worker process.
    fn unload(&self) -> BoxFuture<'_, Result<(), InferenceError>>;

    /// Unloads the model if it has been idle for at least `WORKER_IDLE_TIMEOUT`.
    ///
    /// Returns `true` if a loaded model was unloaded.
    fn unload_if_idle(&self) -> BoxFuture<'_, bool> {
        Box::pin(async { false })
    }

    /// Runs a prefill/decode benchmark on the loaded model.
    fn bench(&self, req: BenchRequest) -> BoxFuture<'_, Result<BenchResult, InferenceError>>;

    /// Returns the current engine status.
    fn status(&self) -> EngineStatus;
}
