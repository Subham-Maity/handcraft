//! Hardware bandwidth measurement, OS hardware probe, and model recommendation.

pub mod membench;
pub mod probe;
pub mod recommend;

pub use membench::{BENCH_TEXT, measure_memory_bandwidth_gbps};
pub use probe::{
    HardwareError, HardwareInfo, HardwareProbe, HardwareProfile, HardwareProfileStore,
};
pub use recommend::{
    ModelBench, Recommendation, predicted_decode_tps, predicted_first_token_ms,
    predicted_prefill_tps, recommend_model,
};
