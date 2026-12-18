//! Detects "the person stopped typing" from nothing but the time since their last input.
//!
//! No keystrokes are ever observed, only how long ago the last input happened.

use std::time::Duration;

/// Default pause before a check (600-900 ms range; this is the middle).
pub const DEFAULT_PAUSE: Duration = Duration::from_millis(750);

/// Shorter pause when the text just before the caret ends a sentence.
pub const SENTENCE_END_PAUSE: Duration = Duration::from_millis(450);

/// What the poller learned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseEvent {
    /// Input happened recently; nothing to do.
    Active,
    /// Input stopped for long enough: check the text now (fires once per burst).
    Paused,
    /// Nothing has happened and nothing is pending.
    Quiet,
}

/// Fires [`PauseEvent::Paused`] once after each burst of input.
#[derive(Debug, Default)]
pub struct PauseDetector {
    pending: bool,
}

impl PauseDetector {
    /// Feeds the time since the last input. `pause` is the quiet time required.
    pub fn observe(&mut self, idle: Duration, pause: Duration) -> PauseEvent {
        if idle < pause {
            self.pending = true;
            return PauseEvent::Active;
        }
        if self.pending {
            self.pending = false;
            return PauseEvent::Paused;
        }
        PauseEvent::Quiet
    }

    /// Whether a burst is waiting for its pause.
    pub fn is_pending(&self) -> bool {
        self.pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fires_once_per_burst() {
        let mut d = PauseDetector::default();
        let p = DEFAULT_PAUSE;
        assert_eq!(d.observe(Duration::from_secs(30), p), PauseEvent::Quiet);
        assert_eq!(d.observe(Duration::from_millis(100), p), PauseEvent::Active);
        assert_eq!(d.observe(Duration::from_millis(500), p), PauseEvent::Active);
        assert_eq!(d.observe(Duration::from_millis(800), p), PauseEvent::Paused);
        assert_eq!(
            d.observe(Duration::from_millis(1_050), p),
            PauseEvent::Quiet
        );
        assert_eq!(d.observe(Duration::from_millis(50), p), PauseEvent::Active);
        assert!(d.is_pending());
    }
}
