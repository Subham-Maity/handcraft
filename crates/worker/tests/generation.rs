//! Integration tests for T1.9: streaming generation, sampling, stop strings,
//! `max_tokens` truncation, and `AtomicBool` cancellation.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use handcraft_core::catalog::Catalog;
use handcraft_core::inference::{SamplingConfig, WorkerCommand, WorkerEvent};
use handcraft_core::prompt::{PromptAction, TEMPLATE_VERSION, assemble_prefix, assemble_request};

struct TestWorker {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl TestWorker {
    fn spawn() -> Self {
        let exe = Path::new(env!("CARGO_BIN_EXE_handcraft-worker"));
        let mut child = Command::new(exe)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn handcraft-worker");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        let mut worker = Self {
            child,
            stdin,
            stdout,
        };
        let hello = worker.read_event();
        assert!(
            matches!(hello, WorkerEvent::Hello { .. }),
            "expected hello, got {hello:?}"
        );
        worker
    }

    fn send(&mut self, cmd: &WorkerCommand) {
        let line = serde_json::to_string(cmd).expect("serialize cmd");
        writeln!(self.stdin, "{line}").expect("write stdin");
        self.stdin.flush().expect("flush stdin");
    }

    fn read_event(&mut self) -> WorkerEvent {
        let mut line = String::new();
        let n = self.stdout.read_line(&mut line).expect("read stdout");
        assert!(n > 0, "unexpected EOF from worker");
        serde_json::from_str(line.trim()).expect("parse WorkerEvent")
    }

    fn load_and_prepare_fix(&mut self, model_path: &Path, prefix_dir: &Path) -> Vec<String> {
        let catalog_raw = fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/models.json"),
        )
        .expect("read catalog");
        let catalog = Catalog::from_json_str(&catalog_raw).expect("parse catalog");
        let format_id = detect_format_id(model_path);
        let fmt = catalog
            .prompt_format(&format_id)
            .expect("format in catalog")
            .clone();

        self.send(&WorkerCommand::Load {
            model_path: model_path.to_string_lossy().into_owned(),
            n_ctx: 1024,
            n_threads: 2,
            n_threads_batch: 4,
            use_mmap: true,
            prefix_dir: prefix_dir.to_string_lossy().into_owned(),
        });
        let loaded = self.read_event();
        assert!(
            matches!(loaded, WorkerEvent::Loaded { .. }),
            "expected loaded, got {loaded:?}"
        );

        let prefix_segments = assemble_prefix(&fmt, PromptAction::Fix);
        self.send(&WorkerCommand::Prefix {
            key: "fix".to_string(),
            file_id: format!("gen-test-t{TEMPLATE_VERSION}-fix"),
            text_segments: prefix_segments,
        });
        let ready = self.read_event();
        assert!(
            matches!(ready, WorkerEvent::PrefixReady { .. }),
            "expected prefix_ready, got {ready:?}"
        );

        fmt.stop
    }

    fn shutdown(mut self) {
        self.send(&WorkerCommand::Shutdown);
        let _ = self.child.wait();
    }
}

impl Drop for TestWorker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn test_model_path() -> PathBuf {
    let raw = std::env::var("HC_TEST_MODEL")
        .expect("HC_TEST_MODEL must point to a local GGUF file for ignored generation tests");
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

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("handcraft-t19-{tag}-{nanos}"))
}

#[test]
#[ignore = "requires HC_TEST_MODEL pointing to a local GGUF"]
fn three_suggestions_stream_in_order() {
    let model_path = test_model_path();
    let prefix_dir = temp_dir("stream-order");
    let catalog_raw =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/models.json"))
            .expect("read catalog");
    let catalog = Catalog::from_json_str(&catalog_raw).expect("parse catalog");
    let fmt = catalog
        .prompt_format(&detect_format_id(&model_path))
        .expect("format in catalog")
        .clone();

    let mut worker = TestWorker::spawn();
    let stop = worker.load_and_prepare_fix(&model_path, &prefix_dir);
    let req_segments = assemble_request(
        &fmt,
        PromptAction::Fix,
        "i cant beleive we missed the bus again this morning.",
        None,
    );

    worker.send(&WorkerCommand::Generate {
        id: 1,
        prefix_key: "fix".to_string(),
        segments: req_segments,
        start_index: 0,
        count: 3,
        max_tokens: 48,
        stop,
        sampling: SamplingConfig::default(),
    });

    let mut done_indices = Vec::new();
    let mut expected_index = 0_u8;
    while done_indices.len() < 3 {
        match worker.read_event() {
            WorkerEvent::Token { id, index, .. } => {
                assert_eq!(id, 1);
                assert_eq!(index, expected_index, "tokens streamed out of order");
            }
            WorkerEvent::Done {
                id, index, text, ..
            } => {
                assert_eq!(id, 1);
                assert_eq!(index, expected_index, "done arrived out of order");
                assert!(!text.is_empty(), "suggestion {index} was empty");
                done_indices.push(index);
                expected_index += 1;
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
    assert_eq!(done_indices, vec![0, 1, 2]);
    worker.shutdown();
    let _ = fs::remove_dir_all(&prefix_dir);
}

#[test]
#[ignore = "requires HC_TEST_MODEL pointing to a local GGUF"]
fn cancel_stops_within_300ms() {
    let model_path = test_model_path();
    let prefix_dir = temp_dir("cancel");
    let catalog_raw =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/models.json"))
            .expect("read catalog");
    let catalog = Catalog::from_json_str(&catalog_raw).expect("parse catalog");
    let fmt = catalog
        .prompt_format(&detect_format_id(&model_path))
        .expect("format in catalog")
        .clone();

    let mut worker = TestWorker::spawn();
    let stop = worker.load_and_prepare_fix(&model_path, &prefix_dir);
    let req_segments = assemble_request(
        &fmt,
        PromptAction::Fix,
        "i cant beleive we missed the bus again this morning and now we are going to be late for the whole day.",
        None,
    );

    worker.send(&WorkerCommand::Generate {
        id: 42,
        prefix_key: "fix".to_string(),
        segments: req_segments,
        start_index: 0,
        count: 3,
        max_tokens: 128,
        stop,
        sampling: SamplingConfig::default(),
    });

    // Wait for generation to start streaming before sending cancel.
    loop {
        match worker.read_event() {
            WorkerEvent::Token { id: 42, .. } => break,
            WorkerEvent::Done { .. } => continue,
            other => panic!("unexpected event before first token: {other:?}"),
        }
    }

    let cancel_started = Instant::now();
    worker.send(&WorkerCommand::Cancel { id: 42 });

    loop {
        match worker.read_event() {
            WorkerEvent::Cancelled { id: 42 } => break,
            WorkerEvent::Token { id: 42, .. } | WorkerEvent::Done { id: 42, .. } => continue,
            other => panic!("unexpected event while cancelling: {other:?}"),
        }
    }

    let elapsed = cancel_started.elapsed();
    assert!(
        elapsed < Duration::from_millis(300),
        "cancel took {elapsed:?} (>= 300ms)"
    );
    worker.shutdown();
    let _ = fs::remove_dir_all(&prefix_dir);
}

#[test]
#[ignore = "requires HC_TEST_MODEL pointing to a local GGUF"]
fn stop_string_is_not_in_output() {
    let model_path = test_model_path();
    let prefix_dir = temp_dir("stop-str");
    let catalog_raw =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/models.json"))
            .expect("read catalog");
    let catalog = Catalog::from_json_str(&catalog_raw).expect("parse catalog");
    let fmt = catalog
        .prompt_format(&detect_format_id(&model_path))
        .expect("format in catalog")
        .clone();

    let mut worker = TestWorker::spawn();
    let mut stop = worker.load_and_prepare_fix(&model_path, &prefix_dir);
    stop.push(" ".to_string());
    let req_segments = assemble_request(
        &fmt,
        PromptAction::Fix,
        "i cant beleive we missed the bus again this morning.",
        None,
    );

    worker.send(&WorkerCommand::Generate {
        id: 7,
        prefix_key: "fix".to_string(),
        segments: req_segments,
        start_index: 0,
        count: 1,
        max_tokens: 64,
        stop,
        sampling: SamplingConfig::default(),
    });

    loop {
        match worker.read_event() {
            WorkerEvent::Token { .. } => {}
            WorkerEvent::Done {
                text, truncated, ..
            } => {
                assert!(
                    !text.contains(' '),
                    "stop string leaked into output: {text:?}"
                );
                assert!(!truncated, "expected stop string before max_tokens");
                break;
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    worker.shutdown();
    let _ = fs::remove_dir_all(&prefix_dir);
}

#[test]
#[ignore = "requires HC_TEST_MODEL pointing to a local GGUF"]
fn max_tokens_sets_truncated() {
    let model_path = test_model_path();
    let prefix_dir = temp_dir("max-tokens");
    let catalog_raw =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog/models.json"))
            .expect("read catalog");
    let catalog = Catalog::from_json_str(&catalog_raw).expect("parse catalog");
    let fmt = catalog
        .prompt_format(&detect_format_id(&model_path))
        .expect("format in catalog")
        .clone();

    let mut worker = TestWorker::spawn();
    let stop = worker.load_and_prepare_fix(&model_path, &prefix_dir);
    let req_segments = assemble_request(
        &fmt,
        PromptAction::Fix,
        "i cant beleive we missed the bus again this morning.",
        None,
    );

    worker.send(&WorkerCommand::Generate {
        id: 8,
        prefix_key: "fix".to_string(),
        segments: req_segments,
        start_index: 0,
        count: 1,
        max_tokens: 2,
        stop,
        sampling: SamplingConfig::default(),
    });

    loop {
        match worker.read_event() {
            WorkerEvent::Token { .. } => {}
            WorkerEvent::Done {
                tokens, truncated, ..
            } => {
                assert_eq!(tokens, 2);
                assert!(truncated, "expected truncated=true at max_tokens=2");
                break;
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    worker.shutdown();
    let _ = fs::remove_dir_all(&prefix_dir);
}
