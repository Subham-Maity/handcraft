//! T0.10 (fastpath language gate) & T0.6 (model mode) benchmark binary.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use handcraft_core::catalog::Catalog;
use handcraft_core::fastpath::{SpellbookWordLookup, TextLanguage, language_gate};
use handcraft_core::hardware::BENCH_TEXT;
use handcraft_core::inference::{SamplingConfig, WorkerClient};
use handcraft_core::prompt::{
    FIX_VARIANT_INSTRUCTION, PromptAction, assemble_prefix, assemble_request,
};
use handcraft_core::text::UserText;
use serde::Deserialize;

#[derive(Deserialize)]
struct EvalFile {
    cases: Vec<EvalCase>,
}

#[derive(Deserialize)]
struct EvalCase {
    id: String,
    group: String,
    input: String,
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(mode) = args.next() else {
        eprintln!(
            "Usage:\n  hc-bench fastpath --cases <eval_cases.json> [--repeat 20] [--affinity-mask 0xF]\n  hc-bench model --model <gguf> --format <id> --threads T --threads-batch TB [--no-mmap] [--affinity-mask 0xF] [--hog-pid PID]"
        );
        return ExitCode::from(2);
    };

    match mode.as_str() {
        "fastpath" => run_fastpath(args),
        "model" => run_model(args),
        other => {
            eprintln!("unknown mode '{other}' (expected 'fastpath' or 'model')");
            ExitCode::from(2)
        }
    }
}

fn run_model(mut args: impl Iterator<Item = String>) -> ExitCode {
    let mut model_path = None;
    let mut format_id = None;
    let mut threads: i32 = 2;
    let mut threads_batch: i32 = 4;
    let mut use_mmap = true;
    let mut affinity_mask: Option<usize> = None;
    let mut hog_pid: Option<u32> = None;
    let mut worker_exe = default_worker_path();

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--model" => model_path = args.next().map(PathBuf::from),
            "--format" => format_id = args.next(),
            "--threads" => {
                let Some(v) = args.next() else {
                    eprintln!("missing --threads");
                    return ExitCode::from(2);
                };
                threads = v.parse().unwrap_or(2);
            }
            "--threads-batch" => {
                let Some(v) = args.next() else {
                    eprintln!("missing --threads-batch");
                    return ExitCode::from(2);
                };
                threads_batch = v.parse().unwrap_or(4);
            }
            "--no-mmap" => use_mmap = false,
            "--affinity-mask" => {
                let Some(v) = args.next() else {
                    eprintln!("missing --affinity-mask");
                    return ExitCode::from(2);
                };
                let trimmed = v.trim_start_matches("0x").trim_start_matches("0X");
                affinity_mask = usize::from_str_radix(trimmed, 16).ok();
            }
            "--hog-pid" => {
                let Some(v) = args.next() else {
                    eprintln!("missing --hog-pid");
                    return ExitCode::from(2);
                };
                hog_pid = v.parse().ok();
            }
            "--worker" => {
                let Some(v) = args.next() else {
                    eprintln!("missing --worker");
                    return ExitCode::from(2);
                };
                worker_exe = PathBuf::from(v);
            }
            other => {
                eprintln!("unknown argument: {other}");
                return ExitCode::from(2);
            }
        }
    }

    let (Some(model_path), Some(format_id)) = (model_path, format_id) else {
        eprintln!("--model and --format are required");
        return ExitCode::from(2);
    };

    let catalog = match Catalog::from_json_str(include_str!("../../../../catalog/models.json")) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("catalog load: {err}");
            return ExitCode::FAILURE;
        }
    };
    let Some(fmt) = catalog.prompt_format(&format_id) else {
        eprintln!("unknown format '{format_id}'");
        return ExitCode::FAILURE;
    };

    let mut worker = match WorkerClient::spawn(&worker_exe) {
        Ok(w) => w,
        Err(err) => {
            eprintln!("spawn worker: {err}");
            return ExitCode::FAILURE;
        }
    };

    if let Some(mask) = affinity_mask {
        set_pid_affinity(worker.pid(), mask);
    }

    let (load_ms, _n_ctx_train, load_peak_rss) = match worker.load(
        &model_path,
        1024,
        threads,
        threads_batch,
        use_mmap,
        Path::new("."),
    ) {
        Ok(res) => res,
        Err(err) => {
            eprintln!("load failed: {err}");
            return ExitCode::FAILURE;
        }
    };

    let idle_mem = process_memory(worker.pid());

    let fix_prefix = assemble_prefix(fmt, PromptAction::Fix);
    let (_p_toks, prefix_ms, _state_bytes, _) = match worker.prefix("fix", "fix", fix_prefix) {
        Ok(res) => res,
        Err(err) => {
            eprintln!("prefix fix failed: {err}");
            return ExitCode::FAILURE;
        }
    };
    let rw_prefix = assemble_prefix(fmt, PromptAction::Rewrite);
    if let Err(err) = worker.prefix("rewrite", "rewrite", rw_prefix) {
        eprintln!("prefix rewrite failed: {err}");
        return ExitCode::FAILURE;
    }

    let hog_faults_before = hog_pid.map(process_page_faults).unwrap_or(0);

    let bench_segs = assemble_request(fmt, PromptAction::Fix, BENCH_TEXT, None);
    let (prefill_toks, prefill_ms, decode_toks, decode_ms, bench_peak_rss) =
        match worker.bench("fix", bench_segs, 48) {
            Ok(res) => res,
            Err(err) => {
                eprintln!("bench failed: {err}");
                return ExitCode::FAILURE;
            }
        };

    let hog_faults_after = hog_pid.map(process_page_faults).unwrap_or(0);
    let hog_fault_delta = hog_faults_after.saturating_sub(hog_faults_before);

    let prefill_tps = if prefill_ms > 0 {
        (prefill_toks as f64) / (prefill_ms as f64 / 1000.0)
    } else {
        0.0
    };
    let decode_tps = if decode_ms > 0 {
        f64::from(decode_toks) / (decode_ms as f64 / 1000.0)
    } else {
        0.0
    };

    // Latency rows from plan §14.4:
    let t20_start = Instant::now();
    let _ = worker.generate(
        1,
        "fix",
        assemble_request(
            fmt,
            PromptAction::Fix,
            "Please send me the updated project report by tomorrow morning so we can review it before the client meeting.",
            None,
        ),
        0,
        1,
        64,
        fmt.stop.clone(),
        SamplingConfig::default(),
    );
    let fix_20w_ms = t20_start.elapsed().as_millis();

    let t40_start = Instant::now();
    let _ = worker.generate(
        2,
        "fix",
        assemble_request(fmt, PromptAction::Fix, BENCH_TEXT, None),
        0,
        1,
        96,
        fmt.stop.clone(),
        SamplingConfig::default(),
    );
    let fix_40w_ms = t40_start.elapsed().as_millis();

    let tvar_start = Instant::now();
    let _ = worker.generate(
        3,
        "rewrite",
        assemble_request(
            fmt,
            PromptAction::Rewrite,
            "Please send me the updated project report by tomorrow morning so we can review it before the client meeting.",
            Some(FIX_VARIANT_INSTRUCTION),
        ),
        1,
        1,
        64,
        fmt.stop.clone(),
        SamplingConfig {
            greedy_first: false,
            ..Default::default()
        },
    );
    let var_20w_ms = tvar_start.elapsed().as_millis();

    let trw_start = Instant::now();
    let _ = worker.generate(
        4,
        "rewrite",
        assemble_request(
            fmt,
            PromptAction::Rewrite,
            "Please send me the updated project report by tomorrow morning so we can review it before the client meeting.",
            Some("make it shorter and more direct"),
        ),
        0,
        1,
        64,
        fmt.stop.clone(),
        SamplingConfig::default(),
    );
    let rw_6w_ms = trw_start.elapsed().as_millis();

    let peak_rss = bench_peak_rss.max(load_peak_rss);
    let _ = worker.shutdown();

    println!(
        "model={} mmap={} T={} TB={} load_ms={} prefix_ms={} prefill_tps={:.1} decode_tps={:.1} peak_rss_mb={:.1} idle_ws_mb={:.1} idle_priv_mb={:.1} idle_shared_mb={:.1} hog_faults_delta={} fix20w_ms={} fix40w_ms={} var20w_ms={} rw6w_ms={}",
        model_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("model"),
        use_mmap,
        threads,
        threads_batch,
        load_ms,
        prefix_ms,
        prefill_tps,
        decode_tps,
        peak_rss as f64 / (1024.0 * 1024.0),
        idle_mem.working_set_bytes as f64 / (1024.0 * 1024.0),
        idle_mem.private_bytes as f64 / (1024.0 * 1024.0),
        idle_mem
            .working_set_bytes
            .saturating_sub(idle_mem.private_bytes) as f64
            / (1024.0 * 1024.0),
        hog_fault_delta,
        fix_20w_ms,
        fix_40w_ms,
        var_20w_ms,
        rw_6w_ms,
    );

    ExitCode::SUCCESS
}

fn default_worker_path() -> PathBuf {
    let release = PathBuf::from("target/release/handcraft-worker.exe");
    if release.exists() {
        release
    } else {
        PathBuf::from("target/debug/handcraft-worker.exe")
    }
}

fn run_fastpath(mut args: impl Iterator<Item = String>) -> ExitCode {
    let mut cases_path = PathBuf::from("fixtures/eval_cases.json");
    let mut repeat: usize = 20;
    let mut affinity_mask: Option<usize> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--cases" => {
                let Some(p) = args.next() else {
                    eprintln!("missing --cases path");
                    return ExitCode::from(2);
                };
                cases_path = PathBuf::from(p);
            }
            "--repeat" => {
                let Some(v) = args.next() else {
                    eprintln!("missing --repeat value");
                    return ExitCode::from(2);
                };
                repeat = match v.parse() {
                    Ok(n) if n > 0 => n,
                    _ => {
                        eprintln!("invalid --repeat: {v}");
                        return ExitCode::from(2);
                    }
                };
            }
            "--affinity-mask" => {
                let Some(v) = args.next() else {
                    eprintln!("missing --affinity-mask value");
                    return ExitCode::from(2);
                };
                let trimmed = v.trim_start_matches("0x").trim_start_matches("0X");
                affinity_mask = match usize::from_str_radix(trimmed, 16) {
                    Ok(m) if m > 0 => Some(m),
                    _ => {
                        eprintln!("invalid --affinity-mask: {v}");
                        return ExitCode::from(2);
                    }
                };
            }
            other => {
                eprintln!("unknown argument: {other}");
                return ExitCode::from(2);
            }
        }
    }

    if let Some(mask) = affinity_mask {
        set_process_affinity(mask);
    }

    let raw = match fs::read_to_string(&cases_path) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("failed to read {}: {err}", cases_path.display());
            return ExitCode::FAILURE;
        }
    };
    let eval: EvalFile = match serde_json::from_str(&raw) {
        Ok(e) => e,
        Err(err) => {
            eprintln!("failed to parse {}: {err}", cases_path.display());
            return ExitCode::FAILURE;
        }
    };

    let rss_before = private_bytes();
    let load_start = Instant::now();
    let words = match SpellbookWordLookup::load() {
        Ok(w) => w,
        Err(err) => {
            eprintln!("failed to load word lookup: {err}");
            return ExitCode::FAILURE;
        }
    };
    let load_ms = load_start.elapsed().as_secs_f64() * 1000.0;
    let rss_after = private_bytes();

    println!(
        "WordLookup load: {load_ms:.2} ms | Private bytes before: {:.2} MB | after: {:.2} MB | delta: {:.2} MB",
        rss_before as f64 / (1024.0 * 1024.0),
        rss_after as f64 / (1024.0 * 1024.0),
        rss_after.saturating_sub(rss_before) as f64 / (1024.0 * 1024.0),
    );

    let mut case_times_ms = Vec::with_capacity(eval.cases.len() * repeat);
    let mut n_misclassified = 0usize;

    for case in &eval.cases {
        let user_text = UserText::new(&case.input);
        let mut last_lang = TextLanguage::NotEnglish;
        for _ in 0..repeat {
            let t0 = Instant::now();
            last_lang = language_gate(&user_text, &words);
            case_times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        if case.group == "N" && last_lang != TextLanguage::NotEnglish {
            n_misclassified += 1;
            println!(
                "FAIL [N classified as English] {}: {:?}",
                case.id, case.input
            );
        }
    }

    let (p50, p95) = percentiles(&mut case_times_ms);
    println!("N misclassified as English: {n_misclassified} (must be 0)");
    println!("LanguageGate time (repeat={repeat}): P50={p50:.3} ms | P95={p95:.3} ms");

    ExitCode::SUCCESS
}

fn percentiles(values: &mut [f64]) -> (f64, f64) {
    if values.is_empty() {
        return (0.0, 0.0);
    }
    values.sort_by(|a, b| a.total_cmp(b));
    let p50 = values[(values.len() - 1) * 50 / 100];
    let p95 = values[(values.len() - 1) * 95 / 100];
    (p50, p95)
}

#[derive(Default)]
struct ProcMem {
    working_set_bytes: u64,
    private_bytes: u64,
    page_faults: u32,
}

#[cfg(target_os = "windows")]
fn process_memory(pid: u32) -> ProcMem {
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
    };

    let handle =
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, pid) };
    if handle.is_null() {
        return ProcMem::default();
    }
    let mut pmc = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    let ok = unsafe {
        K32GetProcessMemoryInfo(
            handle,
            (&raw mut pmc).cast(),
            size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        )
    };
    unsafe {
        CloseHandle(handle);
    }
    if ok == 0 {
        ProcMem::default()
    } else {
        ProcMem {
            working_set_bytes: pmc.WorkingSetSize as u64,
            private_bytes: pmc.PrivateUsage as u64,
            page_faults: pmc.PageFaultCount,
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn process_memory(_pid: u32) -> ProcMem {
    ProcMem::default()
}

fn process_page_faults(pid: u32) -> u32 {
    process_memory(pid).page_faults
}

#[cfg(target_os = "windows")]
fn private_bytes() -> u64 {
    process_memory(unsafe { windows_sys::Win32::System::Threading::GetCurrentProcessId() })
        .private_bytes
}

#[cfg(not(target_os = "windows"))]
fn private_bytes() -> u64 {
    0
}

#[cfg(target_os = "windows")]
fn set_process_affinity(mask: usize) {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessAffinityMask};
    unsafe {
        SetProcessAffinityMask(GetCurrentProcess(), mask);
    }
}

#[cfg(not(target_os = "windows"))]
fn set_process_affinity(_mask: usize) {}

#[cfg(target_os = "windows")]
fn set_pid_affinity(pid: u32, mask: usize) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SET_INFORMATION, SetProcessAffinityMask,
    };
    let handle = unsafe { OpenProcess(PROCESS_SET_INFORMATION, 0, pid) };
    if !handle.is_null() {
        unsafe {
            SetProcessAffinityMask(handle, mask);
            CloseHandle(handle);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn set_pid_affinity(_pid: u32, _mask: usize) {}
