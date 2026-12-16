//! Prefix-state file persistence (`state_seq_save_file` / `state_seq_load_file`).

use std::fs;
use std::path::{Path, PathBuf};

use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::token::LlamaToken;

/// Returns `true` if `file_id` is a safe single filename component.
pub fn is_valid_file_id(file_id: &str) -> bool {
    !file_id.is_empty()
        && file_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Resolves `<prefix_dir>/<file_id>.bin` when `file_id` is valid.
pub fn prefix_file_path(prefix_dir: &Path, file_id: &str) -> Option<PathBuf> {
    if !is_valid_file_id(file_id) {
        return None;
    }
    Some(prefix_dir.join(format!("{file_id}.bin")))
}

/// Attempts to load a prefix state file into sequence 0 and verify its token list.
///
/// Deletes the file and clears the KV cache on any mismatch or load error so the caller
/// can rebuild it cleanly.
pub fn try_load_prefix_file(
    ctx: &mut LlamaContext<'_>,
    path: &Path,
    expected_tokens: &[LlamaToken],
) -> bool {
    if !path.is_file() {
        return false;
    }

    ctx.clear_kv_cache();
    let max_tokens = expected_tokens.len().max(1);
    match ctx.state_seq_load_file(path, 0, max_tokens) {
        Ok((loaded_tokens, _bytes)) if loaded_tokens == expected_tokens => true,
        Ok(_) | Err(_) => {
            // Intentionally ignore: deleting a corrupt or stale prefix file is best-effort.
            let _ = fs::remove_file(path);
            ctx.clear_kv_cache();
            false
        }
    }
}

/// Atomically writes sequence 0's state to `path` using a `.tmp` sibling and rename.
pub fn save_prefix_file(
    ctx: &LlamaContext<'_>,
    path: &Path,
    tokens: &[LlamaToken],
) -> Result<usize, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create prefix_dir: {e}"))?;
    }

    let tmp_path = path.with_extension("bin.tmp");
    // Intentionally ignore: stale temp file may not exist yet.
    let _ = fs::remove_file(&tmp_path);

    let bytes = ctx.state_seq_save_file(&tmp_path, 0, tokens).map_err(|e| {
        // Intentionally ignore: best-effort cleanup on failed save.
        let _ = fs::remove_file(&tmp_path);
        format!("state_seq_save_file: {e}")
    })?;

    fs::rename(&tmp_path, path).map_err(|e| {
        // Intentionally ignore: best-effort cleanup on failed rename.
        let _ = fs::remove_file(&tmp_path);
        format!("rename prefix file: {e}")
    })?;

    Ok(bytes)
}
