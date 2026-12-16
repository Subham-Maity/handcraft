//! JSON-lines protocol shared between `handcraft-core` and `handcraft-worker` (plan §8.2).

use serde::{Deserialize, Serialize};

/// A piece of prompt text with explicit special-token parsing control.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextSegment {
    /// `true` for chat template markers (`parse_special = true`); `false` for user/prompt text.
    pub special: bool,
    /// Segment text.
    pub s: String,
}

/// Sampling parameters sent with a `generate` command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SamplingConfig {
    /// Whether index 0 uses greedy decoding.
    pub greedy_first: bool,
    /// Temperature for sampled suggestions.
    pub temp: f32,
    /// Top-k cutoff.
    pub top_k: i32,
    /// Top-p nucleus threshold.
    pub top_p: f32,
    /// Min-p threshold.
    pub min_p: f32,
    /// Base RNG seed (`seed = seed_base + index`).
    pub seed_base: u32,
}

impl Default for SamplingConfig {
    fn default() -> Self {
        Self {
            greedy_first: true,
            temp: 0.8,
            top_k: 20,
            top_p: 0.95,
            min_p: 0.05,
            seed_base: 20_261_215,
        }
    }
}

/// Commands sent from the app/devtools to `handcraft-worker` over stdin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkerCommand {
    /// Load a GGUF model and create its inference context.
    Load {
        /// Path to the `.gguf` file.
        model_path: String,
        /// Context window size (`N_CTX`).
        n_ctx: u32,
        /// Decode thread count.
        n_threads: i32,
        /// Prefill batch thread count.
        n_threads_batch: i32,
        /// Whether to memory-map the model file.
        use_mmap: bool,
        /// Directory for prefix-state `.bin` files.
        prefix_dir: String,
    },
    /// Prefill (or load from disk) a system-prompt + few-shot prefix state.
    Prefix {
        /// Prefix key (`"fix"`, `"rewrite"`, `"improve_prompt"`).
        key: String,
        /// Prefix file identifier (`"<sha8>-t<TEMPLATE_VERSION>-<key>"`).
        file_id: String,
        /// Segments comprising the prefix.
        text_segments: Vec<TextSegment>,
    },
    /// Generate one or more suggestions from a prepared prefix.
    Generate {
        /// Request ID.
        id: u64,
        /// Prefix key prepared earlier.
        prefix_key: String,
        /// Request-specific segments (user turn + generation prefix).
        segments: Vec<TextSegment>,
        /// First suggestion index to generate.
        start_index: u8,
        /// Number of suggestions to generate.
        count: u8,
        /// Maximum tokens per suggestion.
        max_tokens: u32,
        /// Stop strings.
        stop: Vec<String>,
        /// Sampling parameters.
        sampling: SamplingConfig,
    },
    /// Tokenize segments using the loaded model's vocabulary (used by `hc-formatcheck`).
    Tokenize {
        /// Segments to tokenize with per-segment `parse_special`.
        segments: Vec<TextSegment>,
    },
    /// Cancel an in-flight generation request.
    Cancel {
        /// Request ID to cancel.
        id: u64,
    },
    /// Run a prefill/decode benchmark.
    Bench {
        /// Prefix key.
        prefix_key: String,
        /// Input segments.
        segments: Vec<TextSegment>,
        /// Number of tokens to decode.
        decode_tokens: u32,
    },
    /// Gracefully exit the worker process.
    Shutdown,
}

/// Events emitted by `handcraft-worker` over stdout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkerEvent {
    /// Initial handshake emitted on startup.
    Hello {
        /// Worker crate version.
        version: String,
        /// `llama_print_system_info()` output.
        system_info: String,
    },
    /// Model loaded successfully.
    Loaded {
        /// Load duration in milliseconds.
        load_ms: u64,
        /// Model's native training context length (`n_ctx_train`).
        n_ctx_train: u32,
        /// Peak resident set size in bytes.
        peak_rss_bytes: u64,
    },
    /// Prefix state prepared and cached in memory (and optionally disk).
    PrefixReady {
        /// Prefix key.
        key: String,
        /// Token count in the prefix.
        tokens: usize,
        /// Time taken in milliseconds.
        ms: u64,
        /// Serialized state size in bytes.
        state_bytes: usize,
        /// Whether the state was loaded from disk instead of prefilled.
        from_file: bool,
    },
    /// One decoded piece streamed during generation.
    Token {
        /// Request ID.
        id: u64,
        /// Suggestion index.
        index: u8,
        /// Decoded UTF-8 piece.
        piece: String,
    },
    /// One suggestion finished generating.
    Done {
        /// Request ID.
        id: u64,
        /// Suggestion index.
        index: u8,
        /// Full generated text (before stop-string stripping/postprocessing if any).
        text: String,
        /// Number of tokens generated.
        tokens: u32,
        /// Elapsed milliseconds for this suggestion.
        ms: u32,
        /// `true` if `max_tokens` was reached without EOG or stop string.
        truncated: bool,
    },
    /// Request was cancelled.
    Cancelled {
        /// Request ID.
        id: u64,
    },
    /// Tokenization result for `WorkerCommand::Tokenize`.
    Tokens {
        /// Token IDs produced by the loaded model's tokenizer.
        ids: Vec<i32>,
    },
    /// Benchmark result.
    BenchResult {
        /// Prefill token count.
        prefill_tokens: usize,
        /// Prefill duration in milliseconds.
        prefill_ms: u64,
        /// Decode token count.
        decode_tokens: u32,
        /// Decode duration in milliseconds.
        decode_ms: u64,
        /// Peak resident set size in bytes.
        peak_rss_bytes: u64,
    },
    /// Error from the worker.
    Error {
        /// Optional request ID associated with the error.
        #[serde(default)]
        id: Option<u64>,
        /// Error code string.
        code: String,
        /// Error description.
        message: String,
    },
}
