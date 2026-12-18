//! Catalog JSON loading and validation.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::Deserialize;
use tracing::warn;

use crate::models::{ModelError, validate_trusted_url};

use super::model::{Catalog, CatalogModel, ModelStatus, PromptFormat};

const EXPECTED_SCHEMA_VERSION: u32 = 2;
const EMBEDDED_CATALOG_JSON: &str = include_str!("../../../../catalog/models.json");

#[derive(Deserialize)]
struct RawCatalog {
    schema_version: u32,
    prompt_formats: HashMap<String, PromptFormat>,
    models: Vec<serde_json::Value>,
}

impl Catalog {
    /// Loads `catalog/models.json` next to the current executable, falling back to the embedded copy.
    pub fn load() -> Result<Self, ModelError> {
        match std::env::current_exe() {
            Ok(exe_path) => {
                if let Some(exe_dir) = exe_path.parent() {
                    let candidate = exe_dir.join("catalog").join("models.json");
                    return Self::load_from_path_or_embedded(&candidate);
                }
                warn!("executable path has no parent directory; falling back to embedded catalog");
            }
            Err(err) => {
                warn!(error = %err, "failed to locate executable; falling back to embedded catalog");
            }
        }
        Self::load_embedded()
    }

    /// Loads the catalog from `path`, falling back to the embedded copy on read or parse failure.
    pub fn load_from_path_or_embedded(path: &Path) -> Result<Self, ModelError> {
        match std::fs::read_to_string(path) {
            Ok(contents) => match Self::from_json_str(&contents) {
                Ok(catalog) => Ok(catalog),
                Err(err) => {
                    warn!(
                        path = %path.display(),
                        error = %err,
                        "failed to parse catalog file; falling back to embedded catalog"
                    );
                    Self::load_embedded()
                }
            },
            Err(err) => {
                warn!(
                    path = %path.display(),
                    error = %err,
                    "failed to read catalog file; falling back to embedded catalog"
                );
                Self::load_embedded()
            }
        }
    }

    /// Parses and validates the compile-time embedded `catalog/models.json`.
    pub fn load_embedded() -> Result<Self, ModelError> {
        Self::from_json_str(EMBEDDED_CATALOG_JSON)
    }

    /// Parses and validates a `catalog/models.json` string.
    ///
    /// Rejects catalogs whose `schema_version != 2`. Invalid model entries are skipped with `warn!`.
    pub fn from_json_str(json: &str) -> Result<Self, ModelError> {
        let raw: RawCatalog = serde_json::from_str(json)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

        if raw.schema_version != EXPECTED_SCHEMA_VERSION {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "unsupported catalog schema_version {} (expected {EXPECTED_SCHEMA_VERSION})",
                    raw.schema_version
                ),
            )
            .into());
        }

        let mut seen_ids = HashSet::new();
        let mut models = Vec::with_capacity(raw.models.len());

        for value in raw.models {
            let entry: CatalogModel = match serde_json::from_value(value) {
                Ok(m) => m,
                Err(err) => {
                    warn!(error = %err, "skipping malformed catalog entry");
                    continue;
                }
            };

            if let Some(reason) = validate_entry(&entry, &raw.prompt_formats, &seen_ids) {
                warn!(model_id = %entry.id, reason, "skipping invalid catalog entry");
                continue;
            }

            seen_ids.insert(entry.id.clone());
            models.push(entry);
        }

        Ok(Self {
            schema_version: raw.schema_version,
            prompt_formats: raw.prompt_formats,
            models,
        })
    }

    /// Looks up a prompt format by ID.
    pub fn prompt_format(&self, id: &str) -> Option<&PromptFormat> {
        self.prompt_formats.get(id)
    }

    /// Looks up a model entry by ID.
    pub fn by_id(&self, id: &str) -> Option<&CatalogModel> {
        self.models.iter().find(|m| m.id == id)
    }

    /// Looks up a model entry by ID.
    pub fn find_model(&self, id: &str) -> Option<&CatalogModel> {
        self.by_id(id)
    }

    /// Iterates over approved models.
    pub fn approved(&self) -> impl Iterator<Item = &CatalogModel> {
        self.models
            .iter()
            .filter(|m| m.status == ModelStatus::Approved)
    }
}

fn validate_entry(
    entry: &CatalogModel,
    formats: &HashMap<String, PromptFormat>,
    seen_ids: &HashSet<String>,
) -> Option<&'static str> {
    if entry.id.trim().is_empty() || seen_ids.contains(&entry.id) {
        return Some("missing or duplicate id");
    }
    if validate_trusted_url(&entry.url).is_err() {
        return Some("untrusted url");
    }
    if !is_sha256_lower_hex(&entry.sha256) {
        return Some("invalid sha256");
    }
    if entry.size_bytes == 0 {
        return Some("size_bytes must be > 0");
    }
    if !formats.contains_key(&entry.prompt_format) {
        return Some("unknown prompt_format");
    }
    None
}

fn is_sha256_lower_hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::Catalog;
    use crate::catalog::ModelStatus;

    #[test]
    fn repo_catalog_loads_cleanly_with_only_approved_models() {
        let raw = include_str!("../../../../catalog/models.json");
        let catalog = Catalog::from_json_str(raw).expect("catalog should parse");
        assert_eq!(catalog.schema_version, 2);
        assert_eq!(catalog.models.len(), 2);
        assert!(
            catalog
                .models
                .iter()
                .all(|m| m.status == ModelStatus::Approved)
        );
        assert!(catalog.find_model("qwen3-0.6b-q4km").is_some());
        // The shipped file must stay free of internal notes.
        for banned in ["plan.md", "rejected", "T0.", "notes"] {
            assert!(!raw.contains(banned), "catalog mentions {banned}");
        }
    }
}
