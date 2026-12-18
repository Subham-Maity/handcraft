//! Data structures for the model catalog (`catalog/models.json`).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// Prompt template markers for a model family.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptFormat {
    /// Optional BOS token text prepended once at the start of the prefix.
    pub bos: String,
    /// Opening and closing markers for the system turn.
    pub system: [String; 2],
    /// Opening and closing markers for a user turn.
    pub user: [String; 2],
    /// Opening and closing markers for a few-shot assistant turn.
    pub assistant_history: [String; 2],
    /// Marker(s) opening the assistant generation turn.
    pub generation_prefix: String,
    /// Stop strings that end generation.
    pub stop: Vec<String>,
}

/// Model license metadata displayed in the Model Manager.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LicenseInfo {
    /// Short SPDX or license name.
    pub name: String,
    /// Link to the upstream license text.
    pub url: String,
    /// Whether commercial use is permitted.
    pub commercial_use: bool,
    /// Optional restriction note (e.g. LFM revenue threshold).
    #[serde(default)]
    pub note: String,
}

/// Optional per-model sampling overrides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SamplingOverride {
    /// Sampling temperature.
    pub temp: f32,
    /// Top-k cutoff.
    pub top_k: i32,
    /// Top-p nucleus threshold.
    pub top_p: f32,
    /// Min-p threshold.
    pub min_p: f32,
}

/// How the model's `ram_required_mb` was obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RamSource {
    /// Estimated from file size; not yet measured on a reference machine.
    Estimate,
    /// Measured on real hardware.
    Measured,
}

/// Lifecycle status of a catalog entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelStatus {
    /// Candidate (not shown to end users).
    Candidate,
    /// Approved for end users.
    Approved,
    /// Rejected after evaluation.
    Rejected,
}

/// One model entry in `catalog/models.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogModel {
    /// Unique stable identifier (e.g. `qwen3.5-0.8b-q4km`).
    pub id: String,
    /// Human-readable display name.
    pub display_name: String,
    /// Model family name (e.g. `Qwen3.5`).
    pub family: String,
    /// Parameter count label (e.g. `0.8B`).
    pub params: String,
    /// Quantization label (e.g. `Q4_K_M`).
    pub quant: String,
    /// GGUF file name on disk.
    pub file_name: String,
    /// Pinned Hugging Face resolve URL.
    pub url: String,
    /// Exact expected file size in bytes.
    pub size_bytes: u64,
    /// Expected lowercase hex SHA-256 digest.
    pub sha256: String,
    /// Minimum available RAM required to load this model cleanly.
    pub ram_required_mb: u64,
    /// Whether `ram_required_mb` is an estimate or measured.
    pub ram_source: RamSource,
    /// Supported languages description.
    pub languages: String,
    /// License details.
    pub license: LicenseInfo,
    /// Model's native context length from GGUF metadata.
    pub context_length: u32,
    /// Key into `Catalog.prompt_formats`.
    pub prompt_format: String,
    /// One-line description shown in the model manager.
    #[serde(default)]
    pub description: String,
    /// Ranking among approved models (`1` = best), used by the recommendation.
    pub quality_rank: Option<u32>,
    /// Approval status.
    pub status: ModelStatus,
    /// Optional per-model sampling overrides.
    #[serde(default)]
    pub sampling: Option<SamplingOverride>,
}

/// Parsed and validated model catalog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Catalog {
    /// Must be `2`.
    pub schema_version: u32,
    /// Map of prompt format ID to template markers.
    pub prompt_formats: HashMap<String, PromptFormat>,
    /// Validated model entries.
    pub models: Vec<CatalogModel>,
}
