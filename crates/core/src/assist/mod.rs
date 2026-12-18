//! End-to-end writing assist orchestration.

pub mod service;

pub use service::{AssistEvent, AssistRequestId, AssistService, DefaultAssistService, QuickFixer};
