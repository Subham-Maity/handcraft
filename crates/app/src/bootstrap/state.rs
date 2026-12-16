//! Application composition root wiring core services and OS adapters.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use handcraft_core::action::AssistRequest;
use handcraft_core::assist::{AssistRequestId, DefaultAssistService};
use handcraft_core::autostart::Autostart;
use handcraft_core::bridge::{CapturedText, TextBridge};
use handcraft_core::cache::{CacheService, DefaultCacheService, SqliteCacheStore};
use handcraft_core::catalog::{Catalog, PromptFormat};
use handcraft_core::db::Db;
use handcraft_core::error::CoreError;
use handcraft_core::hardware::HardwareProbe;
use handcraft_core::inference::{InferenceEngine, ModelConfig, WorkerEngine};
use handcraft_core::models::{DefaultModelManager, InstalledModel, ModelManager};
use handcraft_core::settings::{SettingsStore, SqliteSettingsStore};
use handcraft_os::Adapters;
use thiserror::Error;

use crate::ui::popup::PopupState;

/// Errors raised while constructing [`AppState`].
#[derive(Debug, Error)]
pub enum BootstrapError {
    /// Core domain or database initialization failed.
    #[error(transparent)]
    Core(#[from] CoreError),
}

/// Ephemeral state for the currently open popup session.
pub struct ActivePopupSession {
    /// Captured text and target metadata.
    pub captured: CapturedText,
    /// Optional quick-fix suggestion.
    pub quick_fix: Option<String>,
    /// Whether the quick-fix check has completed for the current Fix run.
    pub quick_fix_checked: bool,
    /// AI suggestion texts indexed by card slot.
    pub suggestions: Vec<String>,
    /// Most recent assist request (used by `More` to continue generating).
    pub last_request: AssistRequest,
    /// Most recent popup view model.
    pub view: PopupState,
    /// Active assist request identifier, if any.
    pub request_id: Option<AssistRequestId>,
}

/// Shared application state and wired service graph.
// Some fields are wired here for upcoming UI pages (popup, cache, models).
#[allow(dead_code)]
pub struct AppState {
    /// Resolved application data directory.
    pub data_dir: PathBuf,
    /// Shared SQLite database handle.
    pub db: Arc<Db>,
    /// Key-value settings store.
    pub settings: Arc<dyn SettingsStore>,
    /// Encrypted suggestion cache service.
    pub cache: Arc<dyn CacheService>,
    /// Inference worker engine.
    pub engine: Arc<dyn InferenceEngine>,
    /// Installed model manager.
    pub models: Arc<dyn ModelManager>,
    /// Writing assist orchestrator.
    pub assist: Arc<DefaultAssistService>,
    /// OS login autostart adapter.
    pub autostart: Arc<dyn Autostart>,
    /// OS text capture and replacement bridge.
    pub bridge: Arc<dyn TextBridge>,
    /// Loaded model catalog.
    pub catalog: Arc<Catalog>,
    /// Optional OS hardware probe.
    pub probe: Option<Arc<dyn HardwareProbe>>,
    /// Active model configuration, if any.
    pub active_model: RwLock<Option<ModelConfig>>,
    /// Active popup session state.
    pub popup_session: Mutex<Option<ActivePopupSession>>,
}

impl AppState {
    /// Builds [`AppState`] from `data_dir` and OS `adapters`.
    pub fn build(data_dir: PathBuf, adapters: Adapters) -> Result<Arc<Self>, BootstrapError> {
        let db = Arc::new(Db::open(data_dir.join("handcraft.db")).map_err(CoreError::from)?);
        let settings: Arc<dyn SettingsStore> = Arc::new(SqliteSettingsStore::new(Arc::clone(&db)));
        let cache_store = Arc::new(SqliteCacheStore::new(Arc::clone(&db)));
        let cache: Arc<dyn CacheService> =
            Arc::new(DefaultCacheService::new(cache_store, adapters.vault));

        let prefer_avx2 = cpu_has_avx2();
        let configure_tokio = adapters.configure_tokio_command;
        let worker_engine = match WorkerEngine::from_current_exe(prefer_avx2) {
            Ok(engine) => engine,
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "worker binary not found next to executable; deferring failure until inference"
                );
                WorkerEngine::new(PathBuf::from("handcraft-worker"))
            }
        }
        .with_command_hook(Arc::new(move |cmd| configure_tokio(cmd, true)));

        let engine: Arc<dyn InferenceEngine> = Arc::new(worker_engine);
        let models: Arc<dyn ModelManager> = Arc::new(DefaultModelManager::new(Arc::clone(&db)));
        let catalog = Arc::new(Catalog::load().map_err(CoreError::from)?);

        let assist = Arc::new(DefaultAssistService::new(
            Arc::clone(&engine),
            Arc::clone(&cache),
        ));

        let mut initial_model = None;
        match models.active() {
            Ok(Some(installed)) => {
                if let Some(config) = model_config_from_catalog(&catalog, &installed) {
                    assist.set_model(Some(config.clone()));
                    initial_model = Some(config);
                }
            }
            Ok(None) => {}
            Err(err) => {
                tracing::warn!(error = %err, "failed to read active model at startup");
            }
        }

        Ok(Arc::new(Self {
            data_dir,
            db,
            settings,
            cache,
            engine,
            models,
            assist,
            autostart: adapters.autostart,
            bridge: adapters.bridge,
            catalog,
            probe: adapters.probe,
            active_model: RwLock::new(initial_model),
            popup_session: Mutex::new(None),
        }))
    }

    /// Returns the currently active [`ModelConfig`], if any.
    pub fn active_model_config(&self) -> Option<ModelConfig> {
        match self.active_model.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Updates the active [`ModelConfig`] on both [`AppState`] and [`DefaultAssistService`].
    pub fn set_active_model_config(&self, config: Option<ModelConfig>) {
        self.assist.set_model(config.clone());
        match self.active_model.write() {
            Ok(mut guard) => *guard = config,
            Err(poisoned) => *poisoned.into_inner() = config,
        }
    }

    /// Resolves a [`ModelConfig`] for `installed` using [`Self::catalog`].
    pub fn model_config_for(&self, installed: &InstalledModel) -> Option<ModelConfig> {
        model_config_from_catalog(&self.catalog, installed)
    }
}

fn model_config_from_catalog(catalog: &Catalog, installed: &InstalledModel) -> Option<ModelConfig> {
    let catalog_model = catalog.models.iter().find(|m| m.id == installed.model_id);
    let prompt_format: PromptFormat = catalog_model
        .and_then(|m| catalog.prompt_formats.get(&m.prompt_format))
        .or_else(|| catalog.prompt_formats.get("qwen35_chatml"))
        .or_else(|| catalog.prompt_formats.values().next())
        .cloned()?;

    Some(ModelConfig {
        id: installed.model_id.clone(),
        path: installed.file_path.clone(),
        sha256: installed.sha256.clone(),
        prompt_format,
        ram_required_mb: catalog_model.map_or(0, |m| m.ram_required_mb),
    })
}

fn cpu_has_avx2() -> bool {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        std::arch::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        false
    }
}
