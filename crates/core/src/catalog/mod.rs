//! Model catalog types and JSON loader.

pub mod load;
pub mod model;

pub use model::{
    Catalog, CatalogModel, LicenseInfo, ModelStatus, PromptFormat, QualityEval, RamSource,
    SamplingOverride,
};
