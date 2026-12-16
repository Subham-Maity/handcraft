//! Application data directory resolution.

use std::ffi::OsStr;
use std::path::PathBuf;

use directories::ProjectDirs;

use crate::error::OsError;

const ENV_HOME: &str = "HANDCRAFT_HOME";

/// Resolves the Handcraft data directory.
///
/// Checks `HANDCRAFT_HOME` first (ignoring empty values), then falls back to
/// the OS-standard per-user data directory via `ProjectDirs`.
pub fn resolve_data_dir() -> Result<PathBuf, OsError> {
    let env_val = std::env::var_os(ENV_HOME);
    resolve_data_dir_from(env_val.as_deref())
}

fn resolve_data_dir_from(env_home: Option<&OsStr>) -> Result<PathBuf, OsError> {
    if let Some(val) = env_home
        && !val.is_empty()
    {
        return Ok(PathBuf::from(val));
    }

    let dirs = ProjectDirs::from("com", "handcraft", "Handcraft")
        .ok_or_else(|| OsError::DataDir("could not determine user data directory".to_string()))?;

    Ok(dirs.data_dir().to_path_buf())
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::path::PathBuf;

    use super::resolve_data_dir_from;

    #[test]
    fn data_dir_env_override_wins() {
        let custom = PathBuf::from("handcraft-custom-home");
        let resolved =
            resolve_data_dir_from(Some(custom.as_os_str())).expect("env override should resolve");
        assert_eq!(resolved, custom);
    }

    #[test]
    fn empty_env_override_falls_back_to_project_dirs() {
        let fallback = resolve_data_dir_from(None).expect("default project dir should resolve");
        let from_empty =
            resolve_data_dir_from(Some(OsStr::new(""))).expect("empty env should fall back");
        assert_eq!(from_empty, fallback);
    }
}
