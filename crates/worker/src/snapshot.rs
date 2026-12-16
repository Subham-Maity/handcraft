//! In-memory KV/recurrent state snapshots for prompt prefix and request reuse.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use llama_cpp_2::LlamaStateSeqFlags;
use llama_cpp_2::SeqState;
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::token::LlamaToken;

const REQ_STATE_TTL: Duration = Duration::from_secs(120);

/// Cached prefix state for one action (`fix`, `rewrite`, `improve_prompt`).
pub struct PrefixEntry {
    pub state: SeqState,
    pub tokens: usize,
}

/// Cached post-prefill state for the active request, kept for `More` pagination.
pub struct RequestState {
    pub id: u64,
    pub prefix_key: String,
    pub state: SeqState,
    pub last_token: Option<LlamaToken>,
    pub last_pos: i32,
    pub start_pos: i32,
    pub saved_at: Instant,
}

/// Holds up to 3 prefix snapshots and the most recent request snapshot.
#[derive(Default)]
pub struct SnapshotStore {
    prefixes: HashMap<String, PrefixEntry>,
    req_state: Option<RequestState>,
}

impl SnapshotStore {
    /// Returns a cached prefix state by key, if present.
    pub fn get_prefix(&self, key: &str) -> Option<&PrefixEntry> {
        self.prefixes.get(key)
    }

    /// Inserts or replaces a prefix snapshot and clears any stale request state.
    pub fn insert_prefix(&mut self, key: String, entry: PrefixEntry) {
        self.req_state = None;
        self.prefixes.insert(key, entry);
    }

    /// Returns a reusable request state if it matches `(id, prefix_key)` and is within TTL.
    pub fn get_request(&mut self, id: u64, prefix_key: &str) -> Option<&RequestState> {
        let valid = self.req_state.as_ref().is_some_and(|r| {
            r.id == id && r.prefix_key == prefix_key && r.saved_at.elapsed() <= REQ_STATE_TTL
        });
        if !valid {
            self.req_state = None;
        }
        self.req_state.as_ref()
    }

    /// Stores the active request snapshot for `More` pagination.
    pub fn set_request(&mut self, req: RequestState) {
        self.req_state = Some(req);
    }
}

/// Restores `state` into sequence 0 after clearing the KV cache.
pub fn restore_seq0(ctx: &mut LlamaContext<'_>, state: &SeqState) -> Result<(), String> {
    ctx.clear_kv_cache();
    ctx.state_seq_set(state, 0)
        .map_err(|e| format!("state_seq_set: {e}"))
}

/// Captures sequence 0's state into a `SeqState` buffer.
pub fn capture_seq0(ctx: &LlamaContext<'_>) -> Result<SeqState, String> {
    ctx.state_seq_get(0, LlamaStateSeqFlags::empty())
        .map_err(|e| format!("state_seq_get: {e}"))
}

/// Decodes the final request token with `logits = true` so sampling at `-1` is fresh.
pub fn decode_last_token(
    ctx: &mut LlamaContext<'_>,
    last_token: Option<LlamaToken>,
    last_pos: i32,
) -> Result<(), String> {
    if let Some(tok) = last_token {
        let mut batch = LlamaBatch::new(1, 1);
        batch
            .add(tok, last_pos, &[0], true)
            .map_err(|e| format!("batch add last_tok: {e}"))?;
        ctx.decode(&mut batch)
            .map_err(|e| format!("decode last_tok: {e}"))?;
    }
    Ok(())
}
