//! T0.10 & T0.6 memory hog tool: allocates and touches RAM until `ullAvailPhys` ≈ N MB.

#[cfg(not(target_os = "windows"))]
fn main() {
    eprintln!("hc-hog is only supported on Windows.");
    std::process::exit(1);
}

#[cfg(target_os = "windows")]
mod win {
    use std::mem::size_of;
    use std::process::ExitCode;
    use std::time::Duration;

    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    const CHUNK_BYTES: usize = 4 * 1024 * 1024;
    const PAGE_STRIDE: usize = 4096;

    pub fn run() -> ExitCode {
        let leave_free_mb = match parse_args() {
            Ok(mb) => mb,
            Err(msg) => {
                eprintln!("{msg}");
                return ExitCode::from(2);
            }
        };

        let target_free_bytes = leave_free_mb * 1024 * 1024;
        let mut slabs: Vec<Vec<u8>> = Vec::new();

        println!(
            "hc-hog: target available physical RAM = {leave_free_mb} MB (initial avail = {} MB)",
            avail_phys_bytes() / (1024 * 1024)
        );

        loop {
            let avail = avail_phys_bytes();
            if avail <= target_free_bytes + (CHUNK_BYTES as u64) {
                break;
            }
            let mut slab = vec![0xA5u8; CHUNK_BYTES];
            // Touch every 4 KiB page so Windows commits it to physical RAM.
            for idx in (0..slab.len()).step_by(PAGE_STRIDE) {
                slab[idx] = (idx as u8).wrapping_add(1);
            }
            slabs.push(slab);
        }

        println!(
            "hc-hog: holding {} MB across {} slabs; avail_phys = {} MB. Press Ctrl+C to release.",
            (slabs.len() * CHUNK_BYTES) / (1024 * 1024),
            slabs.len(),
            avail_phys_bytes() / (1024 * 1024)
        );

        loop {
            std::thread::sleep(Duration::from_secs(10));
            // Keep slabs live and prevent the OS from paging them out easily.
            let mut checksum: u8 = 0;
            for slab in &slabs {
                checksum = checksum.wrapping_add(slab[0]);
            }
            std::hint::black_box(checksum);
        }
    }

    fn parse_args() -> Result<u64, String> {
        let mut args = std::env::args().skip(1);
        let mut leave_free_mb = None;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--leave-free-mb" => {
                    let raw = args.next().ok_or("missing value for --leave-free-mb")?;
                    leave_free_mb = Some(
                        raw.parse::<u64>()
                            .map_err(|_| format!("invalid --leave-free-mb: {raw}"))?,
                    );
                }
                "--help" | "-h" => {
                    return Err("Usage: hc-hog --leave-free-mb N".to_string());
                }
                other => return Err(format!("unknown argument: {other}")),
            }
        }
        leave_free_mb.ok_or_else(|| "missing --leave-free-mb N".to_string())
    }

    fn avail_phys_bytes() -> u64 {
        let mut status = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
            return 0;
        }
        status.ullAvailPhys
    }
}

fn main() -> std::process::ExitCode {
    #[cfg(target_os = "windows")]
    {
        win::run()
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::ExitCode::FAILURE
    }
}
