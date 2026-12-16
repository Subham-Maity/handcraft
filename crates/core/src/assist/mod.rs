//! End-to-end writing assist orchestration (plan §4.2, §6, §8.5).

pub mod service;

pub use service::{AssistEvent, AssistRequestId, AssistService, DefaultAssistService, QuickFixer};
