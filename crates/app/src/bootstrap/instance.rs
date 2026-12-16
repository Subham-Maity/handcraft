//! Single-instance advisory file lock on `<data_dir>/handcraft.lock`.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

use fs4::FileExt;

/// Filename of the single-instance lock file inside `data_dir`.
const LOCK_FILE_NAME: &str = "handcraft.lock";

/// Exclusive advisory lock ensuring only one Handcraft instance uses a data directory.
#[derive(Debug)]
pub struct SingleInstanceLock {
    file: File,
}

impl SingleInstanceLock {
    /// Attempts to acquire an exclusive advisory lock on `<data_dir>/handcraft.lock`.
    ///
    /// Returns `Ok(None)` if another running Handcraft instance already holds the lock.
    pub fn try_acquire(data_dir: &Path) -> Result<Option<Self>, io::Error> {
        std::fs::create_dir_all(data_dir)?;
        let lock_path = data_dir.join(LOCK_FILE_NAME);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)?;

        match FileExt::try_lock(&file) {
            Ok(()) => Ok(Some(Self { file })),
            Err(fs4::TryLockError::WouldBlock) => Ok(None),
            Err(fs4::TryLockError::Error(err)) if is_lock_contended(&err) => Ok(None),
            Err(err) => Err(err.into()),
        }
    }
}

impl Drop for SingleInstanceLock {
    fn drop(&mut self) {
        // Intentionally ignore: releasing an advisory lock during shutdown is best-effort.
        let _ = FileExt::unlock(&self.file);
    }
}

fn is_lock_contended(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::WouldBlock
        || err.to_string().contains("lock")
        || err.raw_os_error() == Some(33)
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::SingleInstanceLock;

    fn temp_lock_dir(label: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "handcraft-test-{label}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn second_instance_lock_returns_none_until_first_is_dropped() {
        let dir = temp_lock_dir("single-instance");

        let first = SingleInstanceLock::try_acquire(&dir)
            .expect("acquire first lock")
            .expect("first lock should succeed");

        let second = SingleInstanceLock::try_acquire(&dir).expect("try second lock");
        assert!(second.is_none(), "second lock must report contention");

        drop(first);

        let third = SingleInstanceLock::try_acquire(&dir)
            .expect("acquire after drop")
            .expect("lock should succeed after previous holder drops");
        drop(third);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
