//! Integration tests for GGUF header parsing, format detection (plan §9.4), and ModelManager.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use handcraft_core::db::Db;
use handcraft_core::models::{
    DefaultModelManager, ModelError, ModelManager, read_gguf_metadata, sha256_file_hex,
};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("handcraft-gguf-test-{label}-{nanos}-{seq}"));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

enum KvValue<'a> {
    Uint32(u32),
    Float32(f32),
    Bool(bool),
    Str(&'a str),
    StrArray(&'a [&'a str]),
    Uint32Array(&'a [u32]),
}

fn push_gguf_str(buf: &mut Vec<u8>, s: &str) {
    buf.extend_from_slice(&(s.len() as u64).to_le_bytes());
    buf.extend_from_slice(s.as_bytes());
}

fn build_gguf_bytes(version: u32, tensor_count: u64, kvs: &[(&str, KvValue<'_>)]) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"GGUF");
    buf.extend_from_slice(&version.to_le_bytes());
    buf.extend_from_slice(&tensor_count.to_le_bytes());
    buf.extend_from_slice(&(kvs.len() as u64).to_le_bytes());

    for (key, val) in kvs {
        push_gguf_str(&mut buf, key);
        match val {
            KvValue::Uint32(v) => {
                buf.extend_from_slice(&4u32.to_le_bytes());
                buf.extend_from_slice(&v.to_le_bytes());
            }
            KvValue::Float32(v) => {
                buf.extend_from_slice(&6u32.to_le_bytes());
                buf.extend_from_slice(&v.to_le_bytes());
            }
            KvValue::Bool(v) => {
                buf.extend_from_slice(&7u32.to_le_bytes());
                buf.push(u8::from(*v));
            }
            KvValue::Str(s) => {
                buf.extend_from_slice(&8u32.to_le_bytes());
                push_gguf_str(&mut buf, s);
            }
            KvValue::StrArray(items) => {
                buf.extend_from_slice(&9u32.to_le_bytes());
                buf.extend_from_slice(&8u32.to_le_bytes());
                buf.extend_from_slice(&(items.len() as u64).to_le_bytes());
                for item in *items {
                    push_gguf_str(&mut buf, item);
                }
            }
            KvValue::Uint32Array(items) => {
                buf.extend_from_slice(&9u32.to_le_bytes());
                buf.extend_from_slice(&4u32.to_le_bytes());
                buf.extend_from_slice(&(items.len() as u64).to_le_bytes());
                for item in *items {
                    buf.extend_from_slice(&item.to_le_bytes());
                }
            }
        }
    }

    buf
}

#[test]
fn parses_gguf_v3_header_and_skips_unrelated_arrays() {
    let dir = temp_dir("v3-metadata");
    let path = dir.join("model.gguf");
    let bytes = build_gguf_bytes(
        3,
        42,
        &[
            ("qwen3.context_length", KvValue::Uint32(32768)),
            ("general.quantization_version", KvValue::Uint32(2)),
            ("tokenizer.ggml.tokens", KvValue::StrArray(&["<a>", "<b>"])),
            ("tokenizer.ggml.scores", KvValue::Uint32Array(&[1, 2, 3])),
            ("general.flag", KvValue::Bool(true)),
            ("general.scale", KvValue::Float32(1.5)),
            ("general.architecture", KvValue::Str("qwen3")),
            ("general.name", KvValue::Str("Qwen3 Test")),
            (
                "tokenizer.chat_template",
                KvValue::Str("<|im_start|>assistant\n<think>\n\n</think>\n\n"),
            ),
        ],
    );
    std::fs::write(&path, bytes).expect("write fixture");

    let info = read_gguf_metadata(&path).expect("parse gguf");
    assert_eq!(info.version, 3);
    assert_eq!(info.tensor_count, 42);
    assert_eq!(info.metadata_kv_count, 9);
    assert_eq!(info.architecture.as_deref(), Some("qwen3"));
    assert_eq!(info.name.as_deref(), Some("Qwen3 Test"));
    assert_eq!(info.context_length, Some(32768));
    assert_eq!(info.prompt_format, "qwen35_chatml");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parses_gguf_v2_and_detects_all_plan_formats() {
    let dir = temp_dir("formats");

    let cases: &[(&str, Option<&str>, Option<&str>, &str)] = &[
        (
            "lfm2",
            Some("lfm2"),
            Some("<|startoftext|><|im_start|>user\n"),
            "lfm2_chatml",
        ),
        (
            "gemma4",
            Some("gemma4"),
            Some("<bos><|turn>user\n<turn|>\n"),
            "gemma4_turns",
        ),
        (
            "qwen35",
            Some("qwen35"),
            Some("<|im_start|>assistant\n<think>\n\n</think>\n\n"),
            "qwen35_chatml",
        ),
        (
            "lfm3",
            Some("lfm3"),
            Some("<|startoftext|><|im_start|>assistant\n<think></think>"),
            "lfm3_chatml",
        ),
        (
            "granite_by_arch",
            Some("granite"),
            Some("<|im_start|>assistant\n"),
            "granite42_chatml",
        ),
        (
            "granite_by_think_without_qwen",
            Some("llama"),
            Some("<|im_start|>assistant\n<think></think>"),
            "granite42_chatml",
        ),
        (
            "chatml_plain",
            Some("llama"),
            Some("<|im_start|>system\n<|im_end|>\n"),
            "chatml_plain",
        ),
    ];

    for (label, arch, template, expected_format) in cases {
        let mut kvs = Vec::new();
        if let Some(a) = arch {
            kvs.push(("general.architecture", KvValue::Str(a)));
        }
        if let Some(t) = template {
            kvs.push(("tokenizer.chat_template", KvValue::Str(t)));
        }
        let path = dir.join(format!("{label}.gguf"));
        std::fs::write(&path, build_gguf_bytes(2, 1, &kvs)).expect("write fixture");

        let info = read_gguf_metadata(&path).expect("parse gguf");
        assert_eq!(info.version, 2);
        assert_eq!(info.prompt_format, *expected_format, "case {label}");
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rejects_unsupported_format_and_invalid_gguf() {
    let dir = temp_dir("errors");

    let unsupported_path = dir.join("llama3.gguf");
    std::fs::write(
        &unsupported_path,
        build_gguf_bytes(
            3,
            1,
            &[
                ("general.architecture", KvValue::Str("llama")),
                (
                    "tokenizer.chat_template",
                    KvValue::Str("<|begin_of_text|><|start_header_id|>user<|end_header_id|>"),
                ),
            ],
        ),
    )
    .expect("write unsupported");
    let err = read_gguf_metadata(&unsupported_path).expect_err("should reject unsupported format");
    assert!(matches!(err, ModelError::UnsupportedFormat(_)));

    let bad_magic_path = dir.join("bad_magic.gguf");
    std::fs::write(&bad_magic_path, b"NOTG\x03\x00\x00\x00").expect("write bad magic");
    let err = read_gguf_metadata(&bad_magic_path).expect_err("should reject bad magic");
    assert!(matches!(err, ModelError::InvalidGguf(_)));

    let bad_version_path = dir.join("v1.gguf");
    std::fs::write(&bad_version_path, build_gguf_bytes(1, 0, &[])).expect("write v1");
    let err = read_gguf_metadata(&bad_version_path).expect_err("should reject v1");
    assert!(matches!(err, ModelError::InvalidGguf(_)));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn model_manager_imports_and_activates_local_gguf() {
    let dir = temp_dir("manager");
    let model_path = dir.join("local.gguf");
    let bytes = build_gguf_bytes(
        3,
        4,
        &[
            ("general.architecture", KvValue::Str("qwen3")),
            ("qwen3.context_length", KvValue::Uint32(4096)),
            (
                "tokenizer.chat_template",
                KvValue::Str("<|im_start|>assistant\n<think>\n\n</think>\n\n"),
            ),
        ],
    );
    std::fs::write(&model_path, &bytes).expect("write model");
    let expected_sha = sha256_file_hex(&model_path).expect("sha256");

    let db = Arc::new(Db::open_in_memory().expect("open db"));
    let manager = DefaultModelManager::new(db);

    assert_eq!(manager.active().expect("active none"), None);
    assert!(manager.installed().expect("installed empty").is_empty());

    let imported = manager
        .import_local_gguf(&model_path)
        .expect("import local gguf");
    assert_eq!(imported.sha256, expected_sha);
    assert_eq!(imported.size_bytes, bytes.len() as u64);
    assert_eq!(imported.file_path, model_path);
    assert!(!imported.is_active);

    manager
        .set_active(&imported.model_id)
        .expect("set imported model active");
    let active = manager
        .active()
        .expect("get active")
        .expect("active should be set");
    assert_eq!(active.model_id, imported.model_id);
    assert!(active.is_active);
    assert_eq!(manager.installed().expect("list installed").len(), 1);

    let _ = std::fs::remove_dir_all(&dir);
}
