//! Integration tests for model catalog loading and validation (plan §9.1).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use handcraft_core::catalog::{Catalog, ModelStatus, QualityEval};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("handcraft-catalog-test-{label}-{nanos}-{seq}"));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn minimal_catalog_json(models_json: &str) -> String {
    format!(
        r#"{{
  "schema_version": 2,
  "prompt_formats": {{
    "chatml_plain": {{
      "bos": "",
      "system": ["<|im_start|>system\n", "<|im_end|>\n"],
      "user": ["<|im_start|>user\n", "<|im_end|>\n"],
      "assistant_history": ["<|im_start|>assistant\n", "<|im_end|>\n"],
      "generation_prefix": "<|im_start|>assistant\n",
      "stop": ["<|im_end|>"]
    }}
  }},
  "models": {models_json}
}}"#
    )
}

#[test]
fn embedded_catalog_is_valid() {
    let catalog = Catalog::load_embedded().expect("embedded catalog should parse");
    assert_eq!(catalog.schema_version, 2);
    assert!(!catalog.models.is_empty());

    let approved: Vec<_> = catalog.approved().collect();
    assert!(
        !approved.is_empty(),
        "embedded catalog should have at least one approved model"
    );
    for model in &approved {
        assert_eq!(model.status, ModelStatus::Approved);
        assert_eq!(model.quality_eval, QualityEval::Pass);
        assert!(catalog.prompt_format(&model.prompt_format).is_some());
    }

    assert!(catalog.by_id("qwen3-0.6b-q4km").is_some());
    assert!(catalog.by_id("qwen3.5-2b-q4km").is_some());
    assert!(catalog.by_id("does-not-exist").is_none());
}

#[test]
fn invalid_url_entry_is_skipped() {
    let json = minimal_catalog_json(
        r#"[
    {
      "id": "valid-model",
      "display_name": "Valid Model",
      "family": "Test",
      "params": "0.5B",
      "quant": "Q4_K_M",
      "file_name": "valid.gguf",
      "url": "https://huggingface.co/test/repo/resolve/0123456789abcdef0123456789abcdef01234567/valid.gguf",
      "size_bytes": 1024,
      "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      "ram_required_mb": 512,
      "ram_source": "measured",
      "languages": "English",
      "license": { "name": "Apache-2.0", "url": "https://example.com/license", "commercial_use": true, "note": "" },
      "context_length": 4096,
      "prompt_format": "chatml_plain",
      "architecture_note": "Dense",
      "quality_eval": "pass",
      "quality_rank": 1,
      "status": "approved"
    },
    {
      "id": "bad-url-model",
      "display_name": "Bad URL Model",
      "family": "Test",
      "params": "0.5B",
      "quant": "Q4_K_M",
      "file_name": "bad.gguf",
      "url": "https://example.com/not-huggingface/bad.gguf",
      "size_bytes": 1024,
      "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      "ram_required_mb": 512,
      "ram_source": "measured",
      "languages": "English",
      "license": { "name": "Apache-2.0", "url": "https://example.com/license", "commercial_use": true, "note": "" },
      "context_length": 4096,
      "prompt_format": "chatml_plain",
      "architecture_note": "Dense",
      "quality_eval": "pass",
      "quality_rank": 2,
      "status": "approved"
    }
  ]"#,
    );

    let catalog = Catalog::from_json_str(&json).expect("catalog should parse");
    assert_eq!(catalog.models.len(), 1);
    assert!(catalog.by_id("valid-model").is_some());
    assert!(catalog.by_id("bad-url-model").is_none());
}

#[test]
fn unknown_prompt_format_is_skipped() {
    let json = minimal_catalog_json(
        r#"[
    {
      "id": "valid-model",
      "display_name": "Valid Model",
      "family": "Test",
      "params": "0.5B",
      "quant": "Q4_K_M",
      "file_name": "valid.gguf",
      "url": "https://huggingface.co/test/repo/resolve/0123456789abcdef0123456789abcdef01234567/valid.gguf",
      "size_bytes": 1024,
      "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      "ram_required_mb": 512,
      "ram_source": "measured",
      "languages": "English",
      "license": { "name": "Apache-2.0", "url": "https://example.com/license", "commercial_use": true, "note": "" },
      "context_length": 4096,
      "prompt_format": "chatml_plain",
      "architecture_note": "Dense",
      "quality_eval": "pass",
      "quality_rank": 1,
      "status": "approved"
    },
    {
      "id": "unknown-format-model",
      "display_name": "Unknown Format Model",
      "family": "Test",
      "params": "0.5B",
      "quant": "Q4_K_M",
      "file_name": "unknown.gguf",
      "url": "https://huggingface.co/test/repo/resolve/0123456789abcdef0123456789abcdef01234567/unknown.gguf",
      "size_bytes": 1024,
      "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      "ram_required_mb": 512,
      "ram_source": "measured",
      "languages": "English",
      "license": { "name": "Apache-2.0", "url": "https://example.com/license", "commercial_use": true, "note": "" },
      "context_length": 4096,
      "prompt_format": "missing_format",
      "architecture_note": "Dense",
      "quality_eval": "pass",
      "quality_rank": 2,
      "status": "approved"
    }
  ]"#,
    );

    let catalog = Catalog::from_json_str(&json).expect("catalog should parse");
    assert_eq!(catalog.models.len(), 1);
    assert!(catalog.by_id("valid-model").is_some());
    assert!(catalog.by_id("unknown-format-model").is_none());
}

#[test]
fn load_from_path_falls_back_to_embedded_when_missing() {
    let missing = Path::new("nonexistent-dir-for-handcraft-test/models.json");
    let loaded =
        Catalog::load_from_path_or_embedded(missing).expect("should fall back to embedded");
    let embedded = Catalog::load_embedded().expect("embedded catalog should parse");
    assert_eq!(loaded, embedded);
}

#[test]
fn load_from_path_uses_disk_catalog_when_valid() {
    let dir = temp_dir("disk-override");
    let path = dir.join("models.json");
    let json = minimal_catalog_json(
        r#"[
    {
      "id": "disk-only-model",
      "display_name": "Disk Model",
      "family": "Test",
      "params": "0.5B",
      "quant": "Q4_K_M",
      "file_name": "disk.gguf",
      "url": "https://huggingface.co/test/repo/resolve/0123456789abcdef0123456789abcdef01234567/disk.gguf",
      "size_bytes": 2048,
      "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      "ram_required_mb": 512,
      "ram_source": "measured",
      "languages": "English",
      "license": { "name": "Apache-2.0", "url": "https://example.com/license", "commercial_use": true, "note": "" },
      "context_length": 4096,
      "prompt_format": "chatml_plain",
      "architecture_note": "Dense",
      "quality_eval": "pass",
      "quality_rank": 1,
      "status": "approved"
    }
  ]"#,
    );
    std::fs::write(&path, json).expect("write temp catalog");

    let loaded = Catalog::load_from_path_or_embedded(&path).expect("should load from disk");
    assert_eq!(loaded.models.len(), 1);
    assert!(loaded.by_id("disk-only-model").is_some());

    let _ = std::fs::remove_dir_all(&dir);
}
