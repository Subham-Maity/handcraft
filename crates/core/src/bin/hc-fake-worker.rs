//! Scripted fake worker binary for `WorkerEngine` integration tests.

use std::fs::OpenOptions;
use std::io::{self, BufRead, Write};
use std::thread;
use std::time::Duration;

use handcraft_core::inference::{WorkerCommand, WorkerEvent};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum ScriptStep {
    Emit { event: WorkerEvent },
    Expect { cmd: String },
    WaitCancelThenEmitCancelled,
    Sleep { ms: u64 },
    Crash { code: i32 },
}

fn main() {
    let script_json = std::env::var("HC_FAKE_WORKER_SCRIPT")
        .expect("HC_FAKE_WORKER_SCRIPT must be set for hc-fake-worker");
    let steps: Vec<ScriptStep> =
        serde_json::from_str(&script_json).expect("valid HC_FAKE_WORKER_SCRIPT JSON");
    let record_path = std::env::var("HC_FAKE_WORKER_RECORD").ok();

    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    for step in steps {
        match step {
            ScriptStep::Emit { event } => {
                emit(&mut out, &event);
            }
            ScriptStep::Expect { cmd } => {
                let line = lines
                    .next()
                    .expect("expected stdin line")
                    .expect("read stdin");
                record_line(record_path.as_deref(), &line);
                let parsed: WorkerCommand =
                    serde_json::from_str(&line).expect("valid WorkerCommand JSON");
                let actual = command_name(&parsed);
                assert_eq!(actual, cmd, "expected command {cmd}, got {actual}");
            }
            ScriptStep::WaitCancelThenEmitCancelled => {
                let mut cancelled_id = None;
                for line_res in &mut lines {
                    let line = line_res.expect("read stdin");
                    record_line(record_path.as_deref(), &line);
                    let parsed: WorkerCommand =
                        serde_json::from_str(&line).expect("valid WorkerCommand JSON");
                    if let WorkerCommand::Cancel { id } = parsed {
                        cancelled_id = Some(id);
                        break;
                    }
                }
                let id = cancelled_id.expect("expected cancel command before EOF");
                emit(&mut out, &WorkerEvent::Cancelled { id });
            }
            ScriptStep::Sleep { ms } => {
                thread::sleep(Duration::from_millis(ms));
            }
            ScriptStep::Crash { code } => {
                std::process::exit(code);
            }
        }
    }

    for line_res in lines {
        let Ok(line) = line_res else {
            break;
        };
        record_line(record_path.as_deref(), &line);
        if let Ok(WorkerCommand::Shutdown) = serde_json::from_str::<WorkerCommand>(&line) {
            break;
        }
    }
}

fn emit(out: &mut impl Write, event: &WorkerEvent) {
    let json = serde_json::to_string(event).expect("serialize WorkerEvent");
    writeln!(out, "{json}").expect("write stdout");
    out.flush().expect("flush stdout");
}

fn record_line(path: Option<&str>, line: &str) {
    let Some(path) = path else {
        return;
    };
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .expect("open HC_FAKE_WORKER_RECORD");
    writeln!(file, "{line}").expect("write HC_FAKE_WORKER_RECORD");
}

fn command_name(cmd: &WorkerCommand) -> &'static str {
    match cmd {
        WorkerCommand::Load { .. } => "load",
        WorkerCommand::Prefix { .. } => "prefix",
        WorkerCommand::Generate { .. } => "generate",
        WorkerCommand::Tokenize { .. } => "tokenize",
        WorkerCommand::Cancel { .. } => "cancel",
        WorkerCommand::Bench { .. } => "bench",
        WorkerCommand::Shutdown => "shutdown",
    }
}
