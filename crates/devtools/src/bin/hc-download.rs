//! T0.4 resumable download verification binary.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use handcraft_core::CancelFlag;
use handcraft_core::models::{CurlDownloader, Downloader, verify_sha256_and_finalize};

struct CliArgs {
    url: String,
    sha256: String,
    size: u64,
    out_dir: PathBuf,
    kill_after_secs: Option<u64>,
}

fn parse_args() -> Result<CliArgs, String> {
    let mut args = std::env::args().skip(1);
    let mut url = None;
    let mut sha256 = None;
    let mut size = None;
    let mut out_dir = None;
    let mut kill_after_secs = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--url" => url = Some(args.next().ok_or("missing --url value")?),
            "--sha256" => sha256 = Some(args.next().ok_or("missing --sha256 value")?),
            "--size" => {
                let raw = args.next().ok_or("missing --size value")?;
                size = Some(
                    raw.parse::<u64>()
                        .map_err(|_| format!("invalid --size: {raw}"))?,
                );
            }
            "--out" => out_dir = Some(PathBuf::from(args.next().ok_or("missing --out value")?)),
            "--kill-after-secs" => {
                let raw = args.next().ok_or("missing --kill-after-secs value")?;
                kill_after_secs = Some(
                    raw.parse::<u64>()
                        .map_err(|_| format!("invalid --kill-after-secs: {raw}"))?,
                );
            }
            "--help" | "-h" => {
                return Err("Usage: hc-download --url <u> --sha256 <h> --size <n> --out <dir> [--kill-after-secs S]".to_string());
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    Ok(CliArgs {
        url: url.ok_or("missing --url")?,
        sha256: sha256.ok_or("missing --sha256")?,
        size: size.ok_or("missing --size")?,
        out_dir: out_dir.ok_or("missing --out")?,
        kill_after_secs,
    })
}

fn main() -> ExitCode {
    let cli = match parse_args() {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };

    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("failed to create tokio runtime: {err}");
            return ExitCode::FAILURE;
        }
    };

    rt.block_on(run_download(cli))
}

async fn run_download(cli: CliArgs) -> ExitCode {
    let file_name = cli
        .url
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("model.gguf");
    let final_path = cli.out_dir.join(file_name);
    let part_path = PathBuf::from(format!("{}.part", final_path.display()));

    let starting_offset = std::fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
    println!(
        "Starting download: starting_offset={starting_offset} bytes, target={}",
        final_path.display()
    );

    let cancel = CancelFlag::new();
    if let Some(secs) = cli.kill_after_secs {
        let cancel_clone = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(secs)).await;
            println!("--kill-after-secs {secs} reached; cancelling curl...");
            cancel_clone.cancel();
        });
    }

    let part_for_progress = part_path.clone();
    let total = cli.size;
    let progress_task = tokio::spawn(async move {
        let mut last_bytes = starting_offset;
        let mut last_tick = Instant::now();
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let bytes = tokio::fs::metadata(&part_for_progress)
                .await
                .map(|m| m.len())
                .unwrap_or(0);
            let dt = last_tick.elapsed().as_secs_f64().max(0.001);
            let bps = ((bytes.saturating_sub(last_bytes)) as f64 / dt) as u64;
            let pct = if total > 0 {
                (bytes as f64 / total as f64) * 100.0
            } else {
                0.0
            };
            println!(
                "Progress: {bytes}/{total} bytes ({pct:.1}%), {:.1} KiB/s",
                bps as f64 / 1024.0
            );
            last_bytes = bytes;
            last_tick = Instant::now();
        }
    });

    let downloader = CurlDownloader::default();
    let fetch_res = downloader.fetch(&cli.url, &part_path, cancel).await;
    progress_task.abort();

    match fetch_res {
        Ok(()) => {
            println!("Download finished; verifying SHA-256...");
            if let Err(err) =
                verify_sha256_and_finalize(&part_path, &final_path, cli.size, &cli.sha256).await
            {
                eprintln!("Verification failed: {err}");
                return ExitCode::FAILURE;
            }
            println!("Verified and saved to {}", Path::new(&final_path).display());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Download stopped: {err}");
            ExitCode::FAILURE
        }
    }
}
