//! Hardware-based model performance prediction and recommendation (plan §13.2, §13.4).

use std::cmp::Ordering;

use crate::catalog::{CatalogModel, ModelStatus};
use crate::constant::{
    K_DECODE, MAX_FIRST_TOKEN_MS, MIN_DECODE_TPS, NO_AVX2_FACTOR, PREFILL_DECODE_RATIO,
    RAM_SHARE_MAX,
};
use crate::models::InstalledModel;

use super::probe::HardwareProfile;

/// Prompt token count used when estimating time to first token (plan §13.3).
const BENCH_PROMPT_TOKENS: u32 = 60;

/// Maximum character length allowed for [`Recommendation::reason`].
const MAX_REASON_CHARS: usize = 110;

/// Measured inference throughput for a specific model on this machine (plan §13.3).
#[derive(Debug, Clone, PartialEq)]
pub struct ModelBench {
    /// Catalog model identifier.
    pub model_id: String,
    /// Measured prefill throughput in tokens per second.
    pub prefill_tps: f64,
    /// Measured decode throughput in tokens per second.
    pub decode_tps: f64,
}

/// Result of hardware-based model recommendation (plan §13.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recommendation {
    /// Recommended catalog model identifier.
    pub model_id: String,
    /// Short user-facing explanation (`<= 110` characters).
    pub reason: String,
    /// `true` when no approved model meets all minimum hardware thresholds.
    pub below_minimum: bool,
}

/// Predicts decode throughput (tokens/s) from model file size, memory bandwidth, and AVX2 support.
pub fn predicted_decode_tps(size_bytes: u64, mem_bandwidth_gbps: f64, has_avx2: bool) -> f64 {
    if size_bytes == 0 || !mem_bandwidth_gbps.is_finite() || mem_bandwidth_gbps <= 0.0 {
        return 0.0;
    }
    let size_gb = (size_bytes as f64) / 1e9;
    let avx2_factor = if has_avx2 { 1.0 } else { NO_AVX2_FACTOR };
    K_DECODE * (mem_bandwidth_gbps / size_gb) * avx2_factor
}

/// Predicts prefill throughput (tokens/s) from decode throughput.
pub fn predicted_prefill_tps(decode_tps: f64) -> f64 {
    if !decode_tps.is_finite() || decode_tps <= 0.0 {
        return 0.0;
    }
    decode_tps * PREFILL_DECODE_RATIO
}

/// Predicts time to first token (ms) from prefill throughput, decode throughput, and prompt tokens.
pub fn predicted_first_token_ms(prefill_tps: f64, decode_tps: f64, prompt_tokens: u32) -> u32 {
    if !prefill_tps.is_finite()
        || !decode_tps.is_finite()
        || prefill_tps <= 0.0
        || decode_tps <= 0.0
    {
        return u32::MAX;
    }
    let secs = (f64::from(prompt_tokens) / prefill_tps) + (1.0 / decode_tps);
    let ms = (secs * 1_000.0).round();
    if !ms.is_finite() || ms < 0.0 {
        return u32::MAX;
    }
    if ms >= f64::from(u32::MAX) {
        u32::MAX
    } else {
        ms as u32
    }
}

/// Recommends the best approved catalog model for the host hardware (plan §13.4 rules 1–5).
///
/// Returns `None` only when `models` contains no [`ModelStatus::Approved`] entries.
pub fn recommend_model(
    models: &[CatalogModel],
    profile: &HardwareProfile,
    free_disk_bytes: u64,
    installed: &[InstalledModel],
    benches: &[ModelBench],
) -> Option<Recommendation> {
    // Rule 1: only approved catalog models are eligible.
    let approved: Vec<&CatalogModel> = models
        .iter()
        .filter(|m| m.status == ModelStatus::Approved)
        .collect();
    if approved.is_empty() {
        return None;
    }

    let max_ram_mb = (profile.ram_total_mb as f64) * RAM_SHARE_MAX;

    let mut passing: Vec<(&CatalogModel, f64, bool)> = approved
        .iter()
        .copied()
        .filter(|m| {
            // Rule 2: RAM share limit and free disk check for not-installed models.
            if (m.ram_required_mb as f64) > max_ram_mb {
                return false;
            }
            let is_installed = installed.iter().any(|inst| inst.model_id == m.id);
            is_installed || free_disk_bytes >= m.size_bytes
        })
        .filter_map(|m| {
            // Rule 3: measured bench overrides prediction; check speed and first-token limits.
            let bench = benches.iter().find(|b| b.model_id == m.id);
            let (decode_tps, prefill_tps, is_measured) = match bench {
                Some(b) => (b.decode_tps, b.prefill_tps, true),
                None => {
                    let decode = predicted_decode_tps(
                        m.size_bytes,
                        profile.mem_bandwidth_gbps,
                        profile.has_avx2,
                    );
                    (decode, predicted_prefill_tps(decode), false)
                }
            };
            let first_token_ms =
                predicted_first_token_ms(prefill_tps, decode_tps, BENCH_PROMPT_TOKENS);
            if decode_tps >= MIN_DECODE_TPS && first_token_ms <= MAX_FIRST_TOKEN_MS {
                Some((m, decode_tps, is_measured))
            } else {
                None
            }
        })
        .collect();

    // Rule 4: lowest quality_rank (1 = best), then smaller ram_required_mb.
    passing.sort_by(|(a, _, _), (b, _, _)| {
        let rank_a = a.quality_rank.unwrap_or(u32::MAX);
        let rank_b = b.quality_rank.unwrap_or(u32::MAX);
        rank_a
            .cmp(&rank_b)
            .then_with(|| a.ram_required_mb.cmp(&b.ram_required_mb))
            .then_with(|| a.size_bytes.cmp(&b.size_bytes))
            .then_with(|| a.id.cmp(&b.id))
    });

    if let Some((best, decode_tps, is_measured)) = passing.first().copied() {
        let ram_gb = (profile.ram_total_mb as f64) / 1024.0;
        let reason = if is_measured {
            format!(
                "Fits {ram_gb:.0} GB RAM ({decode_tps:.0} tok/s measured); best quality for your PC."
            )
        } else {
            format!("Fits {ram_gb:.0} GB RAM (~{decode_tps:.0} tok/s); best quality for your PC.")
        };
        return Some(Recommendation {
            model_id: best.id.clone(),
            reason: truncate_reason(reason),
            below_minimum: false,
        });
    }

    // Rule 5: nothing fits -> fall back to lightest approved model with below_minimum = true.
    let lightest = approved.into_iter().min_by(|a, b| {
        a.ram_required_mb
            .cmp(&b.ram_required_mb)
            .then_with(|| a.size_bytes.cmp(&b.size_bytes))
            .then_with(|| {
                a.quality_rank
                    .unwrap_or(u32::MAX)
                    .cmp(&b.quality_rank.unwrap_or(u32::MAX))
            })
            .then_with(|| compare_opt_str(&a.id, &b.id))
    })?;

    let reason = format!(
        "Lightest option ({} MB RAM); your PC is below recommended specs.",
        lightest.ram_required_mb
    );
    Some(Recommendation {
        model_id: lightest.id.clone(),
        reason: truncate_reason(reason),
        below_minimum: true,
    })
}

fn compare_opt_str(a: &str, b: &str) -> Ordering {
    a.cmp(b)
}

fn truncate_reason(reason: String) -> String {
    if reason.chars().count() <= MAX_REASON_CHARS {
        return reason;
    }
    let mut out: String = reason.chars().take(MAX_REASON_CHARS - 3).collect();
    out.push_str("...");
    out
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::catalog::{LicenseInfo, QualityEval, RamSource};

    use super::*;

    fn make_model(
        id: &str,
        size_bytes: u64,
        ram_required_mb: u64,
        quality_rank: Option<u32>,
        status: ModelStatus,
    ) -> CatalogModel {
        CatalogModel {
            id: id.to_string(),
            display_name: id.to_string(),
            family: "Test".to_string(),
            params: "0.6B".to_string(),
            quant: "Q4_K_M".to_string(),
            file_name: format!("{id}.gguf"),
            url: format!("https://huggingface.co/test/{id}.gguf"),
            size_bytes,
            sha256: "0".repeat(64),
            ram_required_mb,
            ram_source: RamSource::Measured,
            languages: "English".to_string(),
            license: LicenseInfo {
                name: "Apache-2.0".to_string(),
                url: "https://example.com/license".to_string(),
                commercial_use: true,
                note: String::new(),
            },
            context_length: 4096,
            prompt_format: "qwen35_chatml".to_string(),
            architecture_note: String::new(),
            quality_eval: QualityEval::Pass,
            quality_rank,
            status,
            rejected_reason: None,
            sampling: None,
            notes: None,
        }
    }

    fn catalog_subset() -> Vec<CatalogModel> {
        vec![
            make_model(
                "qwen3.5-0.8b-q4km",
                532_517_120,
                950,
                None,
                ModelStatus::Rejected,
            ),
            make_model(
                "qwen3-0.6b-q4km",
                396_705_472,
                900,
                Some(2),
                ModelStatus::Approved,
            ),
            make_model(
                "qwen3.5-2b-q4km",
                1_280_835_840,
                2100,
                Some(1),
                ModelStatus::Approved,
            ),
        ]
    }

    fn profile(ram_total_mb: u64, has_avx2: bool, mem_bandwidth_gbps: f64) -> HardwareProfile {
        HardwareProfile {
            ram_total_mb,
            cpu_cores: 4,
            has_avx2,
            mem_bandwidth_gbps,
            measured_at: 1_700_000_000,
        }
    }

    fn installed(model_id: &str, size_bytes: u64) -> InstalledModel {
        InstalledModel {
            model_id: model_id.to_string(),
            file_path: PathBuf::from(format!("models/{model_id}.gguf")),
            sha256: "0".repeat(64),
            size_bytes,
            installed_at: 1_700_000_000,
            is_active: false,
        }
    }

    #[test]
    fn prediction_functions_handle_avx2_and_invalid_inputs() {
        let avx2_tps = predicted_decode_tps(396_705_472, 30.0, true);
        let no_avx2_tps = predicted_decode_tps(396_705_472, 30.0, false);
        assert!((no_avx2_tps - avx2_tps * NO_AVX2_FACTOR).abs() < 1e-9);
        assert!(avx2_tps > MIN_DECODE_TPS);
        assert!(no_avx2_tps < MIN_DECODE_TPS);

        let prefill = predicted_prefill_tps(avx2_tps);
        assert!((prefill - avx2_tps * PREFILL_DECODE_RATIO).abs() < 1e-9);
        assert!(predicted_first_token_ms(prefill, avx2_tps, 60) <= MAX_FIRST_TOKEN_MS);

        assert_eq!(predicted_decode_tps(0, 30.0, true), 0.0);
        assert_eq!(predicted_decode_tps(1000, 0.0, true), 0.0);
        assert_eq!(predicted_prefill_tps(0.0), 0.0);
        assert_eq!(predicted_first_token_ms(0.0, 10.0, 60), u32::MAX);
    }

    #[test]
    fn recommends_qwen3_0_6b_on_4gb_and_8gb_avx2_and_falls_back_without_avx2() {
        let models = catalog_subset();
        let disk_ok = 10_000_000_000;

        let cases = [
            (
                "4 GB / AVX2",
                profile(4096, true, 30.0),
                "qwen3-0.6b-q4km",
                false,
            ),
            (
                "8 GB / AVX2 (per T0.9)",
                profile(8192, true, 30.0),
                "qwen3-0.6b-q4km",
                false,
            ),
            (
                "4 GB / no AVX2",
                profile(4096, false, 30.0),
                "qwen3-0.6b-q4km",
                true,
            ),
        ];

        for (label, hw, expected_id, expected_below_min) in cases {
            let rec = recommend_model(&models, &hw, disk_ok, &[], &[])
                .expect("recommendation should exist");
            assert_eq!(rec.model_id, expected_id, "{label}");
            assert_eq!(rec.below_minimum, expected_below_min, "{label}");
            assert!(
                rec.reason.chars().count() <= MAX_REASON_CHARS,
                "{label}: reason too long ({})",
                rec.reason.chars().count()
            );
        }
    }

    #[test]
    fn low_disk_excludes_not_installed_model_but_keeps_installed_one() {
        let models = catalog_subset();
        // 16 GB RAM and fast bandwidth so both approved models fit RAM and speed.
        let hw = profile(16_384, true, 80.0);
        // Only 500 MB free: enough for qwen3-0.6b (397 MB), not enough for qwen3.5-2b (1.28 GB).
        let low_disk = 500_000_000;

        let rec_not_installed = recommend_model(&models, &hw, low_disk, &[], &[])
            .expect("should pick smaller model that fits disk");
        assert_eq!(rec_not_installed.model_id, "qwen3-0.6b-q4km");
        assert!(!rec_not_installed.below_minimum);

        // Once qwen3.5-2b is already installed, low free disk must not exclude it.
        let inst = vec![installed("qwen3.5-2b-q4km", 1_280_835_840)];
        let rec_installed = recommend_model(&models, &hw, low_disk, &inst, &[])
            .expect("installed rank-1 model should be kept");
        assert_eq!(rec_installed.model_id, "qwen3.5-2b-q4km");
        assert!(!rec_installed.below_minimum);
    }

    #[test]
    fn measured_bench_overrides_prediction() {
        let models = catalog_subset();
        // 16 GB RAM, slow predicted bandwidth where qwen3.5-2b would fail prediction.
        let hw = profile(16_384, true, 15.0);
        let disk_ok = 10_000_000_000;

        let rec_predicted = recommend_model(&models, &hw, disk_ok, &[], &[])
            .expect("should pick 0.6b from prediction");
        assert_eq!(rec_predicted.model_id, "qwen3-0.6b-q4km");

        // Measured bench shows qwen3.5-2b actually meets MIN_DECODE_TPS and MAX_FIRST_TOKEN_MS.
        let benches = vec![ModelBench {
            model_id: "qwen3.5-2b-q4km".to_string(),
            prefill_tps: 70.0,
            decode_tps: 16.0,
        }];
        let rec_measured = recommend_model(&models, &hw, disk_ok, &[], &benches)
            .expect("measured bench should promote 2b");
        assert_eq!(rec_measured.model_id, "qwen3.5-2b-q4km");
        assert!(!rec_measured.below_minimum);
        assert!(rec_measured.reason.contains("measured"));
        assert!(rec_measured.reason.chars().count() <= MAX_REASON_CHARS);
    }

    #[test]
    fn nothing_fits_falls_back_to_lightest_with_below_minimum_and_short_reason() {
        let models = catalog_subset();
        // 2 GB RAM: neither 900 MB nor 2100 MB fits RAM_SHARE_MAX (512 MB).
        let hw = profile(2048, false, 10.0);
        let rec = recommend_model(&models, &hw, 100, &[], &[])
            .expect("fallback should still return lightest approved model");
        assert_eq!(rec.model_id, "qwen3-0.6b-q4km");
        assert!(rec.below_minimum);
        assert!(rec.reason.chars().count() <= MAX_REASON_CHARS);
    }

    #[test]
    fn returns_none_when_no_approved_models_exist() {
        let models = vec![make_model(
            "rejected-only",
            300_000_000,
            500,
            None,
            ModelStatus::Rejected,
        )];
        let hw = profile(8192, true, 30.0);
        assert_eq!(
            recommend_model(&models, &hw, 10_000_000_000, &[], &[]),
            None
        );
    }
}
