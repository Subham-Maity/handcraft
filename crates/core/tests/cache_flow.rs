//! Integration tests for the encrypted suggestion cache service (plan §7).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use handcraft_core::action::{Action, AssistRequest};
use handcraft_core::cache::{
    CacheService, CacheStore, DefaultCacheService, NewCacheEntry, SqliteCacheStore,
};
use handcraft_core::constant::{MAX_SUGGESTIONS, TEMPLATE_VERSION};
use handcraft_core::db::Db;
use handcraft_core::secret_vault::{SecretVault, VaultError};
use handcraft_core::text::UserText;
use zeroize::Zeroizing;

#[derive(Default)]
struct MemoryVault {
    entries: Mutex<HashMap<String, Vec<u8>>>,
}

impl SecretVault for MemoryVault {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, VaultError> {
        let guard = self.entries.lock().expect("lock memory vault");
        Ok(guard.get(name).cloned().map(Zeroizing::new))
    }

    fn set(&self, name: &str, secret: &[u8]) -> Result<(), VaultError> {
        let mut guard = self.entries.lock().expect("lock memory vault");
        guard.insert(name.to_owned(), secret.to_vec());
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), VaultError> {
        let mut guard = self.entries.lock().expect("lock memory vault");
        guard.remove(name);
        Ok(())
    }
}

fn setup() -> (Arc<SqliteCacheStore>, Arc<MemoryVault>, DefaultCacheService) {
    let db = Arc::new(Db::open_in_memory().expect("open in-memory db"));
    let store = Arc::new(SqliteCacheStore::new(db));
    let vault = Arc::new(MemoryVault::default());
    let service = DefaultCacheService::new(
        Arc::clone(&store) as Arc<dyn CacheStore>,
        Arc::clone(&vault) as Arc<dyn SecretVault>,
    );
    (store, vault, service)
}

#[test]
fn same_request_is_a_hit_after_one_suggestion() {
    let (store, _vault, service) = setup();
    let req = AssistRequest::new(Action::Fix, UserText::new("Teh quick brown fox."), None)
        .expect("valid request");
    let model_id = "qwen3-0.6b-q4km";

    assert_eq!(
        service.lookup(&req, model_id).expect("initial lookup"),
        None
    );

    service
        .add_suggestion(&req, model_id, "The quick brown fox.")
        .expect("add suggestion");

    let hit = service
        .lookup(&req, model_id)
        .expect("lookup after add")
        .expect("expected cache hit");
    assert_eq!(hit, vec!["The quick brown fox."]);

    // Normalization-equivalent request also hits and increments hit_count.
    let equivalent = AssistRequest::new(
        Action::Fix,
        UserText::new("  Teh quick brown fox.\r\n"),
        None,
    )
    .expect("valid equivalent request");
    let hit2 = service
        .lookup(&equivalent, model_id)
        .expect("equivalent lookup")
        .expect("expected cache hit");
    assert_eq!(hit2, vec!["The quick brown fox."]);

    let usage = service.usage().expect("usage");
    assert_eq!(usage.entry_count, 1);

    let rows = service.list_page(0, 10).expect("list page");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].action, "fix");
    assert_eq!(rows[0].model_id, model_id);

    // Verify touch updated hit_count to 2.
    let raw = store.list_page(0, 1).expect("raw list");
    assert_eq!(raw[0].hit_count, 2);
}

#[test]
fn eleventh_suggestion_is_ignored() {
    let (_store, _vault, service) = setup();
    let req = AssistRequest::new(
        Action::Rewrite,
        UserText::new("Please send me the report by Friday."),
        Some(UserText::new("more concise")),
    )
    .expect("valid request");
    let model_id = "qwen3.5-2b-q4km";

    // Duplicate suggestions are deduplicated and do not consume slots.
    service
        .add_suggestion(&req, model_id, "Suggestion 1")
        .expect("add 1");
    service
        .add_suggestion(&req, model_id, "Suggestion 1")
        .expect("add duplicate 1");

    for i in 2..=MAX_SUGGESTIONS {
        service
            .add_suggestion(&req, model_id, &format!("Suggestion {i}"))
            .expect("add suggestion");
    }

    // 11th distinct suggestion must be ignored.
    service
        .add_suggestion(&req, model_id, "Suggestion 11")
        .expect("add 11th");

    let hit = service
        .lookup(&req, model_id)
        .expect("lookup")
        .expect("cache hit");
    assert_eq!(hit.len(), MAX_SUGGESTIONS);
    assert!(!hit.iter().any(|s| s == "Suggestion 11"));
    assert_eq!(hit[0], "Suggestion 1");
    assert_eq!(
        hit[MAX_SUGGESTIONS - 1],
        format!("Suggestion {MAX_SUGGESTIONS}")
    );
}

#[test]
fn undecryptable_row_becomes_miss() {
    let (store, _vault, service) = setup();
    let req = AssistRequest::new(Action::Fix, UserText::new("Some user text."), None)
        .expect("valid request");
    let model_id = "qwen3-0.6b-q4km";

    // Seed a valid entry first so we know its exact cache_key, then overwrite
    // its payload with undecryptable bytes in the store.
    service
        .add_suggestion(&req, model_id, "Initial suggestion")
        .expect("seed entry");
    let seeded = store.list_page(0, 1).expect("list seeded");
    assert_eq!(seeded.len(), 1);
    let cache_key = seeded[0].cache_key.clone();

    store
        .upsert(&NewCacheEntry {
            cache_key: &cache_key,
            action: "fix",
            model_id,
            template_version: TEMPLATE_VERSION,
            payload: b"corrupt-or-wrong-key-ciphertext",
            input_chars: 15,
            now: 1_000,
        })
        .expect("overwrite with corrupt payload");

    // Lookup must treat undecryptable row as a miss and delete it.
    let result = service.lookup(&req, model_id).expect("lookup corrupt row");
    assert_eq!(result, None);
    assert_eq!(service.usage().expect("usage after miss").entry_count, 0);

    // Also verify list_page deletes & skips undecryptable rows.
    store
        .upsert(&NewCacheEntry {
            cache_key: "unreadable-row-key",
            action: "fix",
            model_id,
            template_version: TEMPLATE_VERSION,
            payload: b"bad-blob",
            input_chars: 8,
            now: 2_000,
        })
        .expect("insert corrupt row");
    let listed = service.list_page(0, 10).expect("list_page");
    assert!(listed.is_empty());
    assert_eq!(service.usage().expect("usage after list").entry_count, 0);
}

#[test]
fn preview_is_60_chars_max() {
    let (_store, _vault, service) = setup();
    let req = AssistRequest::new(Action::ImprovePrompt, UserText::new("write email"), None)
        .expect("valid request");
    let model_id = "qwen3-0.6b-q4km";

    let long_suggestion = "a]".repeat(50); // 100 chars
    service
        .add_suggestion(&req, model_id, &long_suggestion)
        .expect("add long suggestion");

    let rows = service.list_page(0, 10).expect("list_page");
    assert_eq!(rows.len(), 1);
    assert!(
        rows[0].preview_60.chars().count() <= 60,
        "preview was {} chars",
        rows[0].preview_60.chars().count()
    );
    assert_eq!(rows[0].preview_60.chars().count(), 60);

    assert!(service.delete(rows[0].id).expect("delete row"));
    assert_eq!(service.usage().expect("usage after delete").entry_count, 0);

    service
        .add_suggestion(&req, model_id, "short")
        .expect("re-add");
    service.clear().expect("clear");
    assert_eq!(service.usage().expect("usage after clear").entry_count, 0);
}

#[test]
fn missing_vault_key_recreates_key_and_treats_old_rows_as_miss() {
    let dir = std::env::temp_dir().join(format!(
        "handcraft_cache_missing_key_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let db =
        std::sync::Arc::new(handcraft_core::db::Db::open(dir.join("handcraft.db")).expect("db"));
    let store = std::sync::Arc::new(handcraft_core::cache::SqliteCacheStore::new(db));
    let vault = std::sync::Arc::new(MemoryVault::default());
    let svc = handcraft_core::cache::DefaultCacheService::new(store.clone(), vault.clone());

    let req = handcraft_core::action::AssistRequest::new(
        handcraft_core::action::Action::Fix,
        handcraft_core::text::UserText::new("teh test"),
        None,
    )
    .expect("req");
    svc.add_suggestion(&req, "qwen3-0.6b-q4km", "the test")
        .expect("add");
    assert!(
        svc.lookup(&req, "qwen3-0.6b-q4km")
            .expect("lookup")
            .is_some()
    );

    // Simulate the vault key going missing between runs, then restart the service.
    drop(svc);
    vault
        .delete(handcraft_core::secret_vault::CACHE_MASTER_KEY_NAME)
        .expect("delete key");
    let svc = handcraft_core::cache::DefaultCacheService::new(store, vault.clone());
    assert!(
        svc.lookup(&req, "qwen3-0.6b-q4km")
            .expect("lookup")
            .is_none()
    );
    assert_eq!(svc.usage().expect("usage").entry_count, 0);
    assert!(
        vault
            .get(handcraft_core::secret_vault::CACHE_MASTER_KEY_NAME)
            .expect("vault get")
            .is_some()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_db_file_is_renamed_and_recreated_on_open() {
    let dir = std::env::temp_dir().join(format!(
        "handcraft_cache_corrupt_db_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let db_path = dir.join("handcraft.db");
    std::fs::write(&db_path, b"not a sqlite database").expect("write corrupt");

    let db = handcraft_core::db::Db::open(&db_path).expect("recreate");
    drop(db);

    let has_corrupt_backup = std::fs::read_dir(&dir)
        .expect("read_dir")
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().contains(".corrupt."));
    assert!(has_corrupt_backup, "expected .corrupt.* backup file");

    let _ = std::fs::remove_dir_all(&dir);
}
