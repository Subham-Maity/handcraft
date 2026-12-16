//! Pure-Rust memory bandwidth benchmark and model bench text (plan §13.2, §13.3).

use std::hint::black_box;
use std::time::Instant;

const MEMBENCH_BYTES: usize = 256 * 1024 * 1024;
const MEMBENCH_THREADS: usize = 4;
const MEMBENCH_PASSES: usize = 3;

/// Fixed ~60-token English bench text (first 40 words of eval case `E05`, plan §13.3).
pub const BENCH_TEXT: &str = "Hi everyone, here is a quick update on the website project. The design team finished the new home page last week, and the developers have started building it. We found a few problems with the old databse that slowed things";

/// Allocates 256 MiB, initializes it once, and measures sustained 4-thread read bandwidth in GB/s.
pub fn measure_memory_bandwidth_gbps() -> f64 {
    let total_u64 = MEMBENCH_BYTES / std::mem::size_of::<u64>();
    let mut buf = vec![0u64; total_u64];
    for (i, slot) in buf.iter_mut().enumerate() {
        *slot = (i as u64)
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
    }

    let chunk_len = total_u64 / MEMBENCH_THREADS;
    let mut best_secs = f64::MAX;

    for _ in 0..MEMBENCH_PASSES {
        let t0 = Instant::now();
        std::thread::scope(|s| {
            for t in 0..MEMBENCH_THREADS {
                let start = t * chunk_len;
                let end = if t + 1 == MEMBENCH_THREADS {
                    total_u64
                } else {
                    start + chunk_len
                };
                let slice = &buf[start..end];
                s.spawn(move || {
                    let mut sum = 0u64;
                    for &v in slice {
                        sum = sum.wrapping_add(v);
                    }
                    black_box(sum);
                });
            }
        });
        let secs = t0.elapsed().as_secs_f64();
        if secs > 0.0 && secs < best_secs {
            best_secs = secs;
        }
    }

    if best_secs == f64::MAX || best_secs <= 0.0 {
        0.0
    } else {
        (MEMBENCH_BYTES as f64) / best_secs / 1e9
    }
}

#[cfg(test)]
mod tests {
    use super::BENCH_TEXT;

    #[test]
    fn bench_text_has_forty_words() {
        assert_eq!(BENCH_TEXT.split_whitespace().count(), 40);
    }
}
