//! Inference worker process for Handcraft.
//!
//! Communicates with the main app over stdin/stdout using JSON lines.

mod prefix_file;
mod sampling;
mod session;
mod snapshot;

use std::ffi::CStr;
use std::io::{self, BufReader, BufWriter, Write};
use std::process::ExitCode;

use handcraft_core::inference::WorkerEvent;
use llama_cpp_2::llama_backend::LlamaBackend;

fn llama_system_info() -> String {
    // SAFETY: `llama_print_system_info` returns a pointer to a static, null-terminated C string.
    let ptr = unsafe { llama_cpp_sys_2::llama_print_system_info() };
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: `ptr` is non-null and points to a valid C string for the process lifetime.
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .trim()
        .to_string()
}

fn main() -> ExitCode {
    let mut backend = match LlamaBackend::init() {
        Ok(backend) => backend,
        Err(err) => {
            eprintln!("failed to initialize llama backend: {err}");
            return ExitCode::FAILURE;
        }
    };
    backend.void_logs();

    let system_info = llama_system_info();
    let hello = WorkerEvent::Hello {
        version: env!("CARGO_PKG_VERSION").to_string(),
        system_info,
    };

    let mut stdout = BufWriter::new(io::stdout().lock());
    match serde_json::to_string(&hello) {
        Ok(line) => {
            if writeln!(stdout, "{line}").is_err() || stdout.flush().is_err() {
                return ExitCode::FAILURE;
            }
        }
        Err(err) => {
            eprintln!("failed to serialize hello event: {err}");
            return ExitCode::FAILURE;
        }
    }

    let stdin = BufReader::new(io::stdin());
    if let Err(err) = session::run_session(&backend, stdin, &mut stdout) {
        eprintln!("worker session error: {err}");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
