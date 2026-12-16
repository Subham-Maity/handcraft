//! Errors from the inference worker and protocol client.

use thiserror::Error;

/// Failure while starting, communicating with, or running the model worker.
#[derive(Debug, Error)]
pub enum InferenceError {
    /// The worker executable was not found.
    #[error("Inference worker executable not found.")]
    WorkerMissing,

    /// The model file does not exist or failed to load.
    #[error("Model file not found or couldn't be loaded: {0}")]
    LoadFailed(String),

    /// The worker exited unexpectedly or closed its pipe.
    #[error("The model stopped unexpectedly. Try again.")]
    WorkerExited,

    /// The worker exited unexpectedly or closed its pipe.
    #[error("The model stopped unexpectedly. Try again.")]
    WorkerCrashed(String),

    /// The worker reported an execution error.
    #[error("Inference error ({code}): {message}")]
    WorkerError {
        /// Machine-readable error code from the worker.
        code: String,
        /// Human-readable error message.
        message: String,
    },

    /// Protocol serialization or I/O failure.
    #[error("Worker communication error: {0}")]
    Io(#[from] std::io::Error),

    /// Malformed JSON line from the worker.
    #[error("Malformed worker message: {0}")]
    Protocol(String),
}
