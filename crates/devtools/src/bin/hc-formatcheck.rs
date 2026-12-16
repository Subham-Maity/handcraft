//! T0.5 prompt format and tokenization verification against `llama-server`.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use handcraft_core::catalog::Catalog;
use handcraft_core::inference::WorkerClient;
use handcraft_core::prompt::{
    FIX_FEW_SHOTS, FIX_SYSTEM_PROMPT, MAX_PREFIX_TOKENS, PromptAction, assemble_prefix,
    assemble_request, segments_to_string,
};
use serde_json::json;

struct CliArgs {
    server_exe: PathBuf,
    model_path: PathBuf,
    format_id: String,
    worker_exe: PathBuf,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut args = std::env::args().skip(1);
    let mut server_exe = None;
    let mut model_path = None;
    let mut format_id = None;
    let mut worker_exe = default_worker_path();

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--server" => server_exe = Some(PathBuf::from(args.next().ok_or("missing --server")?)),
            "--model" => model_path = Some(PathBuf::from(args.next().ok_or("missing --model")?)),
            "--format" => format_id = Some(args.next().ok_or("missing --format")?),
            "--worker" => worker_exe = PathBuf::from(args.next().ok_or("missing --worker")?),
            "--help" | "-h" => {
                return Err("Usage: hc-formatcheck --server <llama-server.exe> --model <gguf> --format <id> [--worker <exe>]".to_string());
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    Ok(CliArgs {
        server_exe: server_exe.ok_or("missing --server")?,
        model_path: model_path.ok_or("missing --model")?,
        format_id: format_id.ok_or("missing --format")?,
        worker_exe,
    })
}

fn default_worker_path() -> PathBuf {
    let release = PathBuf::from("target/release/handcraft-worker.exe");
    if release.exists() {
        release
    } else {
        PathBuf::from("target/debug/handcraft-worker.exe")
    }
}

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn main() -> ExitCode {
    let cli = match parse_args() {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };

    if let Err(err) = run(&cli) {
        eprintln!("hc-formatcheck failed: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run(cli: &CliArgs) -> Result<(), String> {
    let catalog = Catalog::from_json_str(include_str!("../../../../catalog/models.json"))
        .map_err(|e| format!("catalog load: {e}"))?;
    let fmt = catalog
        .prompt_format(&cli.format_id)
        .ok_or_else(|| format!("unknown format '{}'", cli.format_id))?;

    let prefix_segs = assemble_prefix(fmt, PromptAction::Fix);
    let sample_input = "she dont like the the new desing";
    let request_segs = assemble_request(fmt, PromptAction::Fix, sample_input, None);

    let mut all_segs = prefix_segs.clone();
    all_segs.extend(request_segs.clone());
    let our_prompt = segments_to_string(&all_segs);

    // 1. Start llama-server on 127.0.0.1:18080.
    let server = Command::new(&cli.server_exe)
        .args(["--jinja", "-m"])
        .arg(&cli.model_path)
        .args(["--port", "18080", "--host", "127.0.0.1"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("spawn llama-server: {e}"))?;
    let _server_guard = ChildGuard(server);

    wait_for_server("http://127.0.0.1:18080/health")?;

    // 2. Compare /apply-template byte-for-byte.
    let mut messages = vec![json!({"role": "system", "content": FIX_SYSTEM_PROMPT})];
    for (u, a) in FIX_FEW_SHOTS {
        messages.push(json!({"role": "user", "content": u}));
        messages.push(json!({"role": "assistant", "content": a}));
    }
    messages.push(json!({
        "role": "user",
        "content": format!("Correct this text:\n{sample_input}")
    }));

    let apply_resp = post_json(
        "http://127.0.0.1:18080/apply-template",
        &json!({
            "messages": messages,
            "chat_template_kwargs": {"enable_thinking": false}
        }),
    )?;

    let server_prompt = apply_resp["prompt"]
        .as_str()
        .ok_or("missing 'prompt' in /apply-template response")?;

    let (tokenize_content, tokenize_add_special) = if our_prompt == server_prompt {
        println!("PROMPT TEXT: EXACT MATCH ({} bytes)", our_prompt.len());
        (our_prompt.clone(), false)
    } else if !fmt.bos.is_empty() && our_prompt == format!("{}{server_prompt}", fmt.bos) {
        println!(
            "PROMPT TEXT: EXACT MATCH WITH BOS '{}' ({} bytes)",
            fmt.bos,
            our_prompt.len()
        );
        (server_prompt.to_string(), true)
    } else {
        println!("PROMPT TEXT: MISMATCH!");
        println!("--- OURS ({} bytes) ---\n{our_prompt}", our_prompt.len());
        println!(
            "--- SERVER ({} bytes) ---\n{server_prompt}",
            server_prompt.len()
        );
        return Err("prompt text mismatch".to_string());
    };

    // 3. Compare /tokenize with our worker's parse_special tokenization.
    let tok_resp = post_json(
        "http://127.0.0.1:18080/tokenize",
        &json!({
            "content": tokenize_content,
            "add_special": tokenize_add_special,
            "parse_special": true
        }),
    )?;

    let server_tokens: Vec<i32> = tok_resp["tokens"]
        .as_array()
        .ok_or("missing 'tokens' array in /tokenize response")?
        .iter()
        .filter_map(|v| v.as_i64().map(|n| n as i32))
        .collect();

    let mut worker = WorkerClient::spawn(&cli.worker_exe).map_err(|e| e.to_string())?;
    let (_load_ms, n_ctx_train, _rss) = worker
        .load(&cli.model_path, 1024, 2, 4, true, Path::new("."))
        .map_err(|e| e.to_string())?;
    println!("WORKER LOADED: n_ctx_train={n_ctx_train}");

    let worker_tokens = worker.tokenize(all_segs).map_err(|e| e.to_string())?;
    if worker_tokens == server_tokens {
        println!("TOKEN IDS: EXACT MATCH ({} tokens)", worker_tokens.len());
    } else {
        println!("TOKEN IDS: MISMATCH!");
        println!("ours ({}): {:?}", worker_tokens.len(), worker_tokens);
        println!("server ({}): {:?}", server_tokens.len(), server_tokens);
        return Err("token ID mismatch".to_string());
    }

    // 4. Verify every prefix is <= MAX_PREFIX_TOKENS (200).
    let mut exceeded = false;
    for action in [
        PromptAction::Fix,
        PromptAction::Rewrite,
        PromptAction::ImprovePrompt,
    ] {
        let p_segs = assemble_prefix(fmt, action);
        let p_tokens = worker.tokenize(p_segs).map_err(|e| e.to_string())?;
        let ok = p_tokens.len() <= MAX_PREFIX_TOKENS;
        println!(
            "PREFIX {:?}: {} tokens (limit {MAX_PREFIX_TOKENS}) -> {}",
            action,
            p_tokens.len(),
            if ok { "OK" } else { "EXCEEDED" }
        );
        if !ok {
            exceeded = true;
        }
    }

    let _ = worker.shutdown();
    if exceeded {
        return Err(format!(
            "one or more prefixes exceeded {MAX_PREFIX_TOKENS} tokens"
        ));
    }
    Ok(())
}

fn post_json(url: &str, body: &serde_json::Value) -> Result<serde_json::Value, String> {
    let payload = serde_json::to_vec(body).map_err(|e| format!("serialize json: {e}"))?;
    let mut resp = ureq::post(url)
        .header("Content-Type", "application/json")
        .send(&payload[..])
        .map_err(|e| format!("POST {url}: {e}"))?;
    let bytes = resp
        .body_mut()
        .read_to_vec()
        .map_err(|e| format!("read response {url}: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("parse json {url}: {e}"))
}

fn wait_for_server(health_url: &str) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Ok(resp) = ureq::get(health_url).call()
            && resp.status() == 200
        {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("timed out waiting for llama-server /health".to_string());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}
