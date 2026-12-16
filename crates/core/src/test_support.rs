//! Test helpers shared across `handcraft-core` unit tests.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Creates a unique temporary directory under the OS temp dir with a nanosecond suffix.
pub(crate) fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("handcraft-core-{label}-{nanos}-{seq}"));
    std::fs::create_dir_all(&dir).expect("create test temp dir");
    dir
}

#[cfg(test)]
mod tests {
    use super::temp_dir;

    #[test]
    fn temp_dir_creates_unique_directories() {
        let a = temp_dir("smoke");
        let b = temp_dir("smoke");
        assert!(a.is_dir());
        assert!(b.is_dir());
        assert_ne!(a, b);
        let _ = std::fs::remove_dir_all(&a);
        let _ = std::fs::remove_dir_all(&b);
    }
}
