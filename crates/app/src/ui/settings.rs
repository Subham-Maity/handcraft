//! Settings page handlers (first-run autostart reconciliation and startup toggle).

use std::path::PathBuf;
use std::sync::Arc;

use slint::Weak;

use crate::MainWindow;
use crate::bootstrap::state::AppState;
use crate::ui::toast::{ToastKind, show_toast};

/// Settings key tracking whether first-run autostart initialization has completed.
const FIRST_RUN_DONE_KEY: &str = "first_run_done";

/// Loads settings, reconciles first-run autostart, and pushes state to `MainWindow`.
pub async fn handle_load_settings(state: Arc<AppState>, weak: Weak<MainWindow>) {
    match state.settings.get(FIRST_RUN_DONE_KEY) {
        Ok(None) => {
            if let Err(err) = state.autostart.set_enabled(true) {
                tracing::warn!(error = %err, "failed to enable autostart on first run");
            }
            if let Err(err) = state.settings.set(FIRST_RUN_DONE_KEY, "1") {
                tracing::warn!(error = %err, "failed to persist first_run_done flag");
            }
        }
        Ok(Some(_)) => {}
        Err(err) => {
            tracing::warn!(error = %err, "failed to read first_run_done setting");
        }
    }

    let enabled = match state.autostart.is_enabled() {
        Ok(val) => val,
        Err(err) => {
            tracing::warn!(error = %err, "failed to query OS autostart state");
            false
        }
    };

    push_run_on_startup(&weak, enabled);
}

/// Updates OS autostart registration and reconciles the UI toggle.
pub async fn handle_set_run_on_startup(
    state: Arc<AppState>,
    weak: Weak<MainWindow>,
    enabled: bool,
) {
    match state.autostart.set_enabled(enabled) {
        Ok(()) => {
            tracing::info!(enabled, "updated autostart setting");
            push_run_on_startup(&weak, enabled);
            let msg = if enabled {
                "Start with Windows enabled"
            } else {
                "Start with Windows disabled"
            };
            show_toast(&weak, msg, ToastKind::Success);
        }
        Err(err) => {
            tracing::warn!(error = %err, enabled, "failed to update autostart setting");
            let actual = state.autostart.is_enabled().unwrap_or(!enabled);
            push_run_on_startup(&weak, actual);
            show_toast(&weak, err.to_string(), ToastKind::Error);
        }
    }
}

/// Imports a local GGUF file and marks it as the active model.
pub async fn handle_import_and_activate_model(
    state: Arc<AppState>,
    weak: Weak<MainWindow>,
    path: PathBuf,
) {
    let installed = match state.models.import_local_gguf(&path) {
        Ok(model) => model,
        Err(err) => {
            tracing::warn!(path = %path.display(), error = %err, "failed to import local model");
            show_toast(&weak, err.to_string(), ToastKind::Error);
            return;
        }
    };

    if let Err(err) = state.models.set_active(&installed.model_id) {
        tracing::warn!(
            model_id = %installed.model_id,
            error = %err,
            "failed to activate imported model"
        );
        show_toast(&weak, err.to_string(), ToastKind::Error);
        return;
    }

    if let Some(config) = state.model_config_for(&installed) {
        state.set_active_model_config(Some(config));
    }

    tracing::info!(model_id = %installed.model_id, "imported and activated local model");
    show_toast(
        &weak,
        format!("Activated model: {}", installed.model_id),
        ToastKind::Success,
    );
}

fn push_run_on_startup(weak: &Weak<MainWindow>, enabled: bool) {
    let weak = weak.clone();
    // Intentionally ignore: UI event loop may have already exited during shutdown.
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(win) = weak.upgrade() {
            win.set_run_on_startup(enabled);
        }
    });
}
