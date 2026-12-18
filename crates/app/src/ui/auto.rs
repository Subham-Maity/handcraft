//! Auto mode on the background runtime: the typing-pause poller and its commands.

use std::sync::Arc;
use std::time::Duration;

use handcraft_core::assist::AssistService;
use handcraft_core::autofix::pause::{self, SHORT_PAUSE};
use handcraft_core::autofix::{AutoDeps, AutoFixController, AutoStatus, PauseDetector, PauseEvent};
use handcraft_core::inference::{EngineStatus, RuntimeParams};
use handcraft_core::prefs::Prefs;
use handcraft_core::sound::Cue;
use slint::Weak;

use crate::MainWindow;
use crate::bootstrap::state::AppState;
use crate::ui::pill;
use crate::ui::toast::{ToastKind, show_toast};

/// How often the poller looks at the idle time while auto mode is on.
const POLL_ACTIVE: Duration = Duration::from_millis(250);
/// How often it wakes up while auto mode is off.
const POLL_OFF: Duration = Duration::from_secs(1);
/// How long our own paste or undo keystrokes are ignored.
const OWN_INPUT_WINDOW_MS: u64 = 900;

fn needs_setup(state: &AppState) -> bool {
    !state.readiness().is_ready()
}

/// Pushes preferences and the engine kind to the pill.
pub fn publish_prefs(state: &AppState) {
    let prefs = state.prefs_now();
    let readiness = state.readiness();
    pill::post_prefs(prefs, readiness.is_cloud(), !readiness.is_ready());
}

/// Builds the controller and starts the typing-pause poller. Runs inside the tokio runtime.
pub fn start(state: Arc<AppState>) {
    let handle = tokio::runtime::Handle::current();

    let st_ready = Arc::clone(&state);
    let st_prefs = Arc::clone(&state);
    let st_loaded = Arc::clone(&state);
    let st_warm = Arc::clone(&state);
    let assist: Arc<dyn AssistService> = state.assist.clone();
    let deps = AutoDeps {
        bridge: Arc::clone(&state.bridge),
        assist,
        readiness: Arc::new(move || st_ready.readiness()),
        prefs: Arc::new(move || st_prefs.prefs_now()),
        engine_loaded: Arc::new(move || {
            matches!(st_loaded.engine.status(), EngineStatus::Ready { .. })
        }),
        warm: Arc::new(move || {
            let st = Arc::clone(&st_warm);
            handle.spawn(async move { warm_local_model(&st).await });
        }),
        status: Arc::new(|status: AutoStatus, anchor| pill::post_status(status, anchor)),
    };
    let controller = AutoFixController::new(deps);
    // Intentionally ignore: a second start keeps the first controller.
    let _ = state.auto.set(Arc::clone(&controller));
    publish_prefs(&state);

    tokio::spawn(async move {
        poll_typing(state, controller).await;
    });
}

async fn warm_local_model(state: &AppState) {
    let Some(cfg) = state.active_model_config() else {
        return;
    };
    let params = RuntimeParams {
        prefix_dir: state.data_dir.join("prefixes"),
        ..RuntimeParams::default()
    };
    if let Err(err) = state.engine.ensure_loaded(&cfg, params).await {
        tracing::warn!(error = %err, "could not wake the local model");
    }
}

async fn poll_typing(state: Arc<AppState>, controller: Arc<AutoFixController>) {
    let mut detector = PauseDetector::default();
    let mut typing = false;
    loop {
        let enabled = state.prefs_now().auto_enabled;
        tokio::time::sleep(if enabled { POLL_ACTIVE } else { POLL_OFF }).await;
        if !enabled {
            if typing {
                typing = false;
                pill::post_typing(false);
            }
            continue;
        }
        if state.input_is_ours() {
            continue;
        }
        let Some(idle) = state.bridge.idle_millis() else {
            // No idle probe on this platform: auto mode cannot tell when typing stops.
            tokio::time::sleep(Duration::from_secs(30)).await;
            continue;
        };
        let long_pause = Duration::from_millis(u64::from(
            state.prefs_now().auto_pause_ms.clamp(1_500, 10_000),
        ));
        let idle_dur = Duration::from_millis(idle);
        match detector.observe(idle_dur, long_pause) {
            PauseEvent::Active => {
                controller.on_activity();
                if !typing {
                    typing = true;
                    pill::post_typing(true);
                }
            }
            PauseEvent::ShortPause => {
                typing = false;
                pill::post_typing(false);
                pill::post_countdown(pause::progress(idle_dur, long_pause));
            }
            PauseEvent::Paused => {
                typing = false;
                pill::post_typing(false);
                let c = Arc::clone(&controller);
                tokio::spawn(async move { c.on_pause().await });
            }
            PauseEvent::Quiet => {
                if detector.is_pending() && idle_dur >= SHORT_PAUSE && idle_dur < long_pause {
                    pill::post_countdown(pause::progress(idle_dur, long_pause));
                }
            }
        }
    }
}

/// Undoes the last automatic fix (hotkey or the Undo chip).
pub async fn handle_undo(state: Arc<AppState>) {
    let Some(auto) = state.auto.get() else {
        return;
    };
    state.ignore_input_for(OWN_INPUT_WINDOW_MS);
    if auto.undo_last().await {
        pill::post_cue(Cue::Undo, false);
    }
}

/// Accepts the suggestion waiting in the pill.
pub async fn handle_accept(state: Arc<AppState>) {
    let Some(auto) = state.auto.get() else {
        return;
    };
    state.ignore_input_for(OWN_INPUT_WINDOW_MS);
    auto.accept_suggestion().await;
}

/// Pauses or resumes auto mode for the app currently being typed in.
pub async fn handle_pause_current_app(state: Arc<AppState>) {
    let bridge = Arc::clone(&state.bridge);
    let snapshot = tokio::task::spawn_blocking(move || bridge.snapshot_field()).await;
    let process = match snapshot {
        Ok(Ok(s)) => s.process_name,
        _ => {
            pill::post_info("Click in a text box first".to_string());
            return;
        }
    };
    if process.is_empty() {
        return;
    }
    let mut prefs = state.prefs_now();
    let lower = process.to_ascii_lowercase();
    let message = if let Some(i) = prefs
        .rules
        .blocked
        .iter()
        .position(|b| b.eq_ignore_ascii_case(&lower))
    {
        prefs.rules.blocked.remove(i);
        format!("Auto mode on in {process}")
    } else {
        prefs.rules.blocked.push(lower);
        format!("Paused in {process}")
    };
    state.set_prefs(prefs);
    publish_prefs(&state);
    pill::post_info(message);
}

/// Hides or shows the pill.
pub async fn handle_toggle_pill(state: Arc<AppState>, main: Weak<MainWindow>) {
    let mut prefs = state.prefs_now();
    prefs.pill_hidden = !prefs.pill_hidden;
    let hidden = prefs.pill_hidden;
    state.set_prefs(prefs.clone());
    pill::post_visibility(hidden);
    push_prefs(&main, &prefs);
}

/// Saves preferences edited in Settings.
pub async fn handle_save_prefs(state: Arc<AppState>, prefs: Prefs) {
    state.set_prefs(prefs);
    publish_prefs(&state);
}

/// Shows the setup card's recommendation.
pub async fn handle_prepare_setup(state: Arc<AppState>) {
    if let Some((_, label)) = crate::ui::models::recommended_model(&state).await {
        pill::post_recommendation(label);
    }
}

/// Downloads the recommended model, makes it active and closes the setup card.
pub async fn handle_download_recommended(state: Arc<AppState>, main: Weak<MainWindow>) {
    let Some((id, label)) = crate::ui::models::recommended_model(&state).await else {
        pill::post_setup_busy(false, String::new());
        return;
    };
    pill::post_setup_busy(true, format!("Downloading {label}. You can keep working."));
    crate::ui::models::handle_download_model(Arc::clone(&state), main.clone(), id.clone()).await;
    crate::ui::models::handle_use_model(Arc::clone(&state), main.clone(), id, true).await;
    if let Some(auto) = state.auto.get() {
        auto.reset_backoff();
    }
    publish_prefs(&state);
    pill::post_setup_busy(false, String::new());
    if needs_setup(&state) {
        show_toast(&main, "The model is not ready yet.", ToastKind::Error);
    }
}

/// Shows the stored preferences in the Settings page.
pub fn push_prefs(weak: &Weak<MainWindow>, prefs: &Prefs) {
    let weak = weak.clone();
    let prefs = prefs.clone();
    // Intentionally ignore: UI event loop may have already exited during shutdown.
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(win) = weak.upgrade() {
            win.set_auto_enabled(prefs.auto_enabled);
            win.set_auto_pause_sec(prefs.auto_pause_ms as f32 / 1000.0);
            win.set_api_auto_opt_in(prefs.api_auto_opt_in);
            win.set_api_all_apps(prefs.rules.api_all_apps);
            win.set_api_allowed_apps(prefs.rules.api_allowed.join(", ").into());
            win.set_blocked_apps(prefs.rules.blocked.join(", ").into());
            win.set_pill_hidden(prefs.pill_hidden);
            win.set_sound_enabled(prefs.sound_enabled);
            win.set_sound_volume(f32::from(prefs.sound_volume));
            win.set_accent_index(pill::index_of_accent(prefs.accent));
        }
    });
}

/// Reads the Settings page into [`Prefs`] (keeps fields the page does not show).
pub fn prefs_from_window(win: &MainWindow, current: &Prefs) -> Prefs {
    use handcraft_core::autofix::AppRules;
    let mut p = current.clone();
    p.auto_enabled = win.get_auto_enabled();
    p.auto_pause_ms = (win.get_auto_pause_sec() * 1000.0)
        .round()
        .clamp(1_500.0, 10_000.0) as u32;
    p.api_auto_opt_in = win.get_api_auto_opt_in();
    p.rules.api_all_apps = win.get_api_all_apps();
    p.rules.api_allowed = AppRules::parse_list(win.get_api_allowed_apps().as_str());
    p.rules.blocked = AppRules::parse_list(win.get_blocked_apps().as_str());
    p.pill_hidden = win.get_pill_hidden();
    p.sound_enabled = win.get_sound_enabled();
    p.sound_volume = win.get_sound_volume().clamp(0.0, 100.0).round() as u8;
    p.accent = pill::accent_from_index(win.get_accent_index());
    p
}
