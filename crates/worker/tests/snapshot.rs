//! Integration tests for T0.7: prompt snapshot reuse, prefix-state files, and batched variants.

use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use handcraft_core::catalog::Catalog;
use handcraft_core::hardware::BENCH_TEXT;
use handcraft_core::inference::{SamplingConfig, TextSegment, WorkerClient, WorkerEvent};
use handcraft_core::prompt::{
    FIX_VARIANT_INSTRUCTION, PromptAction, TEMPLATE_VERSION, assemble_prefix, assemble_request,
};
use llama_cpp_2::LlamaStateSeqFlags;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::sampling::LlamaSampler;

const TEST_INPUTS: [&str; 5] = [
    "i cant beleive we missed the bus again this morning.",
    "please send me the report when you got a chance thanks",
    "she dont know where the keys was left yesterday",
    "we was planning to go to the store after lunch",
    "their going to fix the issue before the meeting start",
];

fn shared_backend() -> &'static LlamaBackend {
    static BACKEND: OnceLock<LlamaBackend> = OnceLock::new();
    BACKEND.get_or_init(|| {
        let mut backend = LlamaBackend::init().expect("backend init");
        backend.void_logs();
        backend
    })
}

fn test_model_path() -> PathBuf {
    let raw = std::env::var("HC_TEST_MODEL")
        .expect("HC_TEST_MODEL must point to a local GGUF file for ignored snapshot tests");
    PathBuf::from(raw)
}

fn detect_format_id(model_path: &Path) -> String {
    if let Ok(fmt) = std::env::var("HC_TEST_FORMAT") {
        return fmt;
    }
    let name = model_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name.contains("lfm") {
        "lfm2_chatml".to_string()
    } else if name.contains("smollm2") {
        "chatml_plain".to_string()
    } else {
        "qwen35_chatml".to_string()
    }
}

fn load_catalog() -> Catalog {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let catalog_path = manifest_dir.join("../../catalog/models.json");
    let raw = fs::read_to_string(&catalog_path).expect("read catalog/models.json");
    Catalog::from_json_str(&raw).expect("parse catalog/models.json")
}

fn temp_prefix_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("handcraft-t07-{tag}-{nanos}"))
}

fn greedy_sampling() -> SamplingConfig {
    SamplingConfig {
        greedy_first: true,
        temp: 0.8,
        top_k: 20,
        top_p: 0.95,
        min_p: 0.05,
        seed_base: 12345,
    }
}

fn collect_single_generate(
    client: &mut WorkerClient,
    id: u64,
    prefix_key: &str,
    req_segments: Vec<TextSegment>,
    stop: Vec<String>,
) -> (String, u64) {
    let events = client
        .generate(
            id,
            prefix_key,
            req_segments,
            0,
            1,
            64,
            stop,
            greedy_sampling(),
        )
        .expect("worker generate");

    for ev in events {
        if let WorkerEvent::Done { text, ms, .. } = ev {
            return (text, u64::from(ms));
        }
    }
    panic!("worker generate produced no Done event");
}

fn full_prefill_greedy(
    model: &LlamaModel,
    backend: &LlamaBackend,
    prefix_segments: &[TextSegment],
    req_segments: &[TextSegment],
    stop: &[String],
) -> (String, u64) {
    let ctx_params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(1024))
        .with_n_batch(512)
        .with_n_threads(2)
        .with_n_threads_batch(4);
    let mut ctx = model
        .new_context(backend, ctx_params)
        .expect("new_context full prefill");

    let vocab = model.vocab();
    let mut prefix_tokens = Vec::new();
    for seg in prefix_segments {
        prefix_tokens.extend(vocab.tokenize(seg.s.as_bytes(), false, seg.special));
    }
    let mut req_tokens = Vec::new();
    for seg in req_segments {
        req_tokens.extend(vocab.tokenize(seg.s.as_bytes(), false, seg.special));
    }

    let start = Instant::now();
    let mut pos = 0_i32;
    for chunk in prefix_tokens.chunks(32) {
        let mut batch = LlamaBatch::new(chunk.len(), 1);
        for &tok in chunk {
            batch.add(tok, pos, &[0], false).expect("batch add");
            pos += 1;
        }
        ctx.decode(&mut batch).expect("decode prefix chunk");
    }

    let (last_tok, head_tokens) = req_tokens.split_last().expect("non-empty req");
    for chunk in head_tokens.chunks(32) {
        let mut batch = LlamaBatch::new(chunk.len(), 1);
        for &tok in chunk {
            batch.add(tok, pos, &[0], false).expect("batch add");
            pos += 1;
        }
        ctx.decode(&mut batch).expect("decode req chunk");
    }
    let mut last_batch = LlamaBatch::new(1, 1);
    last_batch
        .add(*last_tok, pos, &[0], true)
        .expect("batch add last");
    ctx.decode(&mut last_batch).expect("decode last");
    pos += 1;

    let mut sampler = LlamaSampler::greedy();
    let mut out = String::new();
    let mut buf = Vec::with_capacity(32);
    let mut first_token_ms = None;

    for step in 0..64_u32 {
        let tok = sampler.sample(&ctx, -1);
        sampler.accept(tok);
        if first_token_ms.is_none() {
            first_token_ms = Some(start.elapsed().as_millis() as u64);
        }
        if vocab.is_eog(tok) {
            break;
        }
        buf.clear();
        vocab.token_to_piece_into(tok, &mut buf, false, None);
        if !buf.is_empty() {
            out.push_str(&String::from_utf8_lossy(&buf));
            if let Some(stop_idx) = stop.iter().filter_map(|s| out.find(s)).min() {
                out.truncate(stop_idx);
                break;
            }
        }
        if step + 1 >= 64 {
            break;
        }
        let mut batch = LlamaBatch::new(1, 1);
        batch.add(tok, pos, &[0], true).expect("batch add");
        ctx.decode(&mut batch).expect("decode step");
        pos += 1;
    }

    (out, first_token_ms.unwrap_or(0))
}

#[test]
#[ignore = "requires HC_TEST_MODEL pointing to a local GGUF"]
fn snapshot_and_prefix_file_match_full_prefill() {
    let model_path = test_model_path();
    let format_id = detect_format_id(&model_path);
    let catalog = load_catalog();
    let fmt = catalog
        .prompt_format(&format_id)
        .expect("format in catalog")
        .clone();
    let worker_exe = Path::new(env!("CARGO_BIN_EXE_handcraft-worker"));

    let prefix_dir = temp_prefix_dir("snapshot");
    fs::create_dir_all(&prefix_dir).expect("create temp prefix_dir");
    let file_id = format!("testmodel-t{TEMPLATE_VERSION}-fix");
    let prefix_segments = assemble_prefix(&fmt, PromptAction::Fix);

    // 1. Worker 1: cold prefix decode + save prefix file + snapshot reuse for 5 inputs.
    let mut w1 = WorkerClient::spawn(worker_exe).expect("spawn worker 1");
    w1.load(&model_path, 1024, 2, 4, true, &prefix_dir)
        .expect("load worker 1");

    let (_toks1, cold_prefix_ms, state_bytes, from_file1) = w1
        .prefix("fix", &file_id, prefix_segments.clone())
        .expect("prepare_prefix worker 1");
    assert!(
        !from_file1,
        "first prepare_prefix should not come from file"
    );

    let bin_path = prefix_dir.join(format!("{file_id}.bin"));
    let file_size = fs::metadata(&bin_path)
        .expect("prefix bin file exists")
        .len();

    let mut snap_outputs = Vec::new();
    let mut snap_gen_ms = Vec::new();
    for (idx, input) in TEST_INPUTS.iter().enumerate() {
        let req_segments = assemble_request(&fmt, PromptAction::Fix, input, None);
        let (out, ms) = collect_single_generate(
            &mut w1,
            (idx + 1) as u64,
            "fix",
            req_segments,
            fmt.stop.clone(),
        );
        snap_outputs.push(out);
        snap_gen_ms.push(ms);
    }
    let _ = w1.shutdown();

    // 2. Worker 2: fresh worker loads prefix file from disk.
    let mut w2 = WorkerClient::spawn(worker_exe).expect("spawn worker 2");
    w2.load(&model_path, 1024, 2, 4, true, &prefix_dir)
        .expect("load worker 2");
    let (_toks2, file_load_ms, _sb2, from_file2) = w2
        .prefix("fix", &file_id, prefix_segments.clone())
        .expect("prepare_prefix worker 2");
    assert!(from_file2, "second worker must load prefix from file");

    for (idx, input) in TEST_INPUTS.iter().enumerate() {
        let req_segments = assemble_request(&fmt, PromptAction::Fix, input, None);
        let (out, _) = collect_single_generate(
            &mut w2,
            (idx + 10) as u64,
            "fix",
            req_segments,
            fmt.stop.clone(),
        );
        assert_eq!(
            out, snap_outputs[idx],
            "prefix-file output mismatch on input {idx}"
        );
    }
    let _ = w2.shutdown();

    // 3. Corrupt prefix file is deleted and rebuilt cleanly.
    fs::write(&bin_path, b"corrupt-prefix-file-bytes").expect("corrupt bin file");
    let mut w3 = WorkerClient::spawn(worker_exe).expect("spawn worker 3");
    w3.load(&model_path, 1024, 2, 4, true, &prefix_dir)
        .expect("load worker 3");
    let (_toks3, _ms3, _sb3, from_file3) = w3
        .prefix("fix", &file_id, prefix_segments.clone())
        .expect("prepare_prefix worker 3");
    assert!(
        !from_file3,
        "corrupt prefix file must be deleted and rebuilt"
    );
    let rebuilt_size = fs::metadata(&bin_path).expect("rebuilt bin exists").len();
    assert_eq!(rebuilt_size, file_size);
    let req0 = assemble_request(&fmt, PromptAction::Fix, TEST_INPUTS[0], None);
    let (rebuilt_out, _) = collect_single_generate(&mut w3, 99, "fix", req0, fmt.stop.clone());
    assert_eq!(rebuilt_out, snap_outputs[0]);
    let _ = w3.shutdown();

    // 4. Full prefill from empty context matches snapshot outputs byte-for-byte.
    let backend = shared_backend();
    let model = LlamaModel::load_from_file(backend, &model_path, &LlamaModelParams::default())
        .expect("load model");
    let mut full_ft_ms = Vec::new();
    for (idx, input) in TEST_INPUTS.iter().enumerate() {
        let req_segments = assemble_request(&fmt, PromptAction::Fix, input, None);
        let (full_out, ft_ms) =
            full_prefill_greedy(&model, backend, &prefix_segments, &req_segments, &fmt.stop);
        full_ft_ms.push(ft_ms);
        assert_eq!(
            full_out, snap_outputs[idx],
            "full prefill mismatch on input {idx}"
        );
    }

    let _ = fs::remove_dir_all(&prefix_dir);
    println!(
        "T0.7_SNAPSHOT model={} format={} state_bytes={} file_bytes={} cold_prefix_ms={} file_load_ms={} snap_gen_ms={:?} full_ft_ms={:?}",
        model_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown"),
        format_id,
        state_bytes,
        file_size,
        cold_prefix_ms,
        file_load_ms,
        snap_gen_ms,
        full_ft_ms
    );
}

#[test]
#[ignore = "requires HC_TEST_MODEL pointing to a local GGUF"]
fn batched_variants_vs_sequential() {
    let model_path = test_model_path();
    let format_id = detect_format_id(&model_path);
    let catalog = load_catalog();
    let fmt = catalog
        .prompt_format(&format_id)
        .expect("format in catalog")
        .clone();

    let prefix_segments = assemble_prefix(&fmt, PromptAction::Rewrite);
    let req_segments = assemble_request(
        &fmt,
        PromptAction::Rewrite,
        BENCH_TEXT,
        Some(FIX_VARIANT_INSTRUCTION),
    );

    let backend = shared_backend();
    let model = LlamaModel::load_from_file(backend, &model_path, &LlamaModelParams::default())
        .expect("load model");
    let vocab = model.vocab();

    let mut all_tokens = Vec::new();
    for seg in prefix_segments.iter().chain(req_segments.iter()) {
        all_tokens.extend(vocab.tokenize(seg.s.as_bytes(), false, seg.special));
    }
    let (last_tok, head_tokens) = all_tokens.split_last().expect("non-empty prompt");
    let last_pos = i32::try_from(head_tokens.len()).unwrap_or(0);
    let start_pos = last_pos + 1;

    // Sequential: 3 variants decoded one after another from saved req_state.
    let seq_ctx_params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(1024))
        .with_n_batch(512)
        .with_n_threads(2)
        .with_n_threads_batch(4);
    let mut seq_ctx = model
        .new_context(backend, seq_ctx_params)
        .expect("seq context");

    for (idx, chunk) in head_tokens.chunks(32).enumerate() {
        let mut batch = LlamaBatch::new(chunk.len(), 1);
        for (j, &tok) in chunk.iter().enumerate() {
            batch
                .add(tok, (idx * 32 + j) as i32, &[0], false)
                .expect("batch add");
        }
        seq_ctx.decode(&mut batch).expect("decode seq head");
    }
    let req_state = seq_ctx
        .state_seq_get(0, LlamaStateSeqFlags::empty())
        .expect("capture req_state");

    let seq_start = Instant::now();
    for i in 0..3_u32 {
        if i > 0 {
            seq_ctx.clear_kv_cache();
            seq_ctx
                .state_seq_set(&req_state, 0)
                .expect("restore req_state");
        }
        let mut batch = LlamaBatch::new(1, 1);
        batch
            .add(*last_tok, last_pos, &[0], true)
            .expect("batch add");
        seq_ctx.decode(&mut batch).expect("decode last");

        let mut sampler = LlamaSampler::chain_simple([
            LlamaSampler::top_k(20),
            LlamaSampler::top_p(0.95, 1),
            LlamaSampler::min_p(0.05, 1),
            LlamaSampler::temp(0.8),
            LlamaSampler::dist(12346 + i),
        ]);
        for (pos, step) in (start_pos..).zip(0..48) {
            let tok = sampler.sample(&seq_ctx, -1);
            sampler.accept(tok);
            if vocab.is_eog(tok) || step + 1 >= 48 {
                break;
            }
            let mut step_batch = LlamaBatch::new(1, 1);
            step_batch.add(tok, pos, &[0], true).expect("batch add");
            seq_ctx.decode(&mut step_batch).expect("decode");
        }
    }
    let seq_ms = seq_start.elapsed().as_millis() as u64;

    // Batched: 3 parallel sequences in one context (n_seq_max = 4, n_ctx = 4096 so each seq gets 1024).
    let batch_ctx_params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(4096))
        .with_n_batch(512)
        .with_n_threads(2)
        .with_n_threads_batch(4)
        .with_n_seq_max(4);
    let mut batch_ctx = model
        .new_context(backend, batch_ctx_params)
        .expect("batch context");
    for (idx, chunk) in head_tokens.chunks(32).enumerate() {
        let mut batch = LlamaBatch::new(chunk.len(), 1);
        for (j, &tok) in chunk.iter().enumerate() {
            batch
                .add(tok, (idx * 32 + j) as i32, &[0], false)
                .expect("batch add");
        }
        if batch_ctx.decode(&mut batch).is_err() {
            println!(
                "T0.7_BATCHED model={} seq_ms={} batched_supported=false_head_decode",
                model_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("unknown"),
                seq_ms
            );
            return;
        }
    }

    let cp1 = batch_ctx.kv_cache_seq_cp(0, 1, None, None);
    let cp2 = batch_ctx.kv_cache_seq_cp(0, 2, None, None);
    if cp1.is_err() || cp2.is_err() {
        println!(
            "T0.7_BATCHED model={} seq_ms={} batched_supported=false",
            model_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown"),
            seq_ms
        );
        return;
    }

    let par_start = Instant::now();
    let mut init_batch = LlamaBatch::new(3, 1);
    for seq_id in 0..3_i32 {
        init_batch
            .add(*last_tok, last_pos, &[seq_id], true)
            .expect("init_batch add");
    }
    if batch_ctx.decode(&mut init_batch).is_err() {
        println!(
            "T0.7_BATCHED model={} seq_ms={} batched_supported=false_on_decode",
            model_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown"),
            seq_ms
        );
        return;
    }

    let mut samplers: Vec<LlamaSampler> = (0..3_u32)
        .map(|i| {
            LlamaSampler::chain_simple([
                LlamaSampler::top_k(20),
                LlamaSampler::top_p(0.95, 1),
                LlamaSampler::min_p(0.05, 1),
                LlamaSampler::temp(0.8),
                LlamaSampler::dist(12346 + i),
            ])
        })
        .collect();
    let mut active = [true; 3];
    let mut pos = start_pos;
    for step in 0..48 {
        let mut step_batch = LlamaBatch::new(3, 1);
        let mut any_next = false;
        let mut batch_idx = 0_i32;
        for seq_id in 0..3_usize {
            if !active[seq_id] {
                continue;
            }
            let tok = samplers[seq_id].sample(&batch_ctx, batch_idx);
            samplers[seq_id].accept(tok);
            batch_idx += 1;
            if vocab.is_eog(tok) || step + 1 >= 48 {
                active[seq_id] = false;
            } else {
                step_batch
                    .add(tok, pos, &[seq_id as i32], true)
                    .expect("step_batch add");
                any_next = true;
            }
        }
        if !any_next {
            break;
        }
        if batch_ctx.decode(&mut step_batch).is_err() {
            println!(
                "T0.7_BATCHED model={} seq_ms={} batched_supported=false_mid_decode",
                model_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("unknown"),
                seq_ms
            );
            return;
        }
        pos += 1;
    }
    let batch_ms = par_start.elapsed().as_millis() as u64;
    let speedup = seq_ms as f64 / (batch_ms.max(1) as f64);
    println!(
        "T0.7_BATCHED model={} seq_ms={} batch_ms={} speedup={:.2}x",
        model_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown"),
        seq_ms,
        batch_ms,
        speedup
    );
}
