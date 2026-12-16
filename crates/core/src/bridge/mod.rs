//! Text bridge trait, types, and errors.

pub mod error;
pub mod model;

pub use error::BridgeError;
pub use model::{
    CaptureMethod, CaptureTarget, CapturedText, CopyReason, ReplaceOutcome, ScreenRect, TextBridge,
};
