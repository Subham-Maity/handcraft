//! Sampler chain construction for worker generation (plan §10.4).

use handcraft_core::inference::SamplingConfig;
use llama_cpp_2::sampling::LlamaSampler;

/// Returns `true` when `index` should use greedy decoding under `sampling`.
pub fn uses_greedy(index: u8, sampling: &SamplingConfig) -> bool {
    index == 0 && sampling.greedy_first
}

/// Computes the deterministic RNG seed for suggestion `index`.
pub fn sampler_seed(index: u8, seed_base: u32) -> u32 {
    seed_base.wrapping_add(u32::from(index))
}

/// Builds the llama.cpp sampler chain for suggestion `index` (plan §10.4).
pub fn build_sampler(index: u8, sampling: &SamplingConfig) -> LlamaSampler {
    if uses_greedy(index, sampling) {
        LlamaSampler::greedy()
    } else {
        let seed = sampler_seed(index, sampling.seed_base);
        LlamaSampler::chain_simple([
            LlamaSampler::top_k(sampling.top_k),
            LlamaSampler::top_p(sampling.top_p, 1),
            LlamaSampler::min_p(sampling.min_p, 1),
            LlamaSampler::temp(sampling.temp),
            LlamaSampler::dist(seed),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_greedy_only_for_index_zero_when_enabled() {
        let cfg = SamplingConfig::default();
        assert!(uses_greedy(0, &cfg));
        assert!(!uses_greedy(1, &cfg));
        assert!(!uses_greedy(2, &cfg));

        let non_greedy = SamplingConfig {
            greedy_first: false,
            ..cfg
        };
        assert!(!uses_greedy(0, &non_greedy));
        assert!(!uses_greedy(1, &non_greedy));
    }

    #[test]
    fn sampler_seed_adds_index_with_wrapping() {
        assert_eq!(sampler_seed(0, 100), 100);
        assert_eq!(sampler_seed(1, 100), 101);
        assert_eq!(sampler_seed(2, 100), 102);
        assert_eq!(sampler_seed(2, u32::MAX), 1);
    }
}
