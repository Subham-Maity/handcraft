//! Toast notification queue and auto-dismiss timer.

use std::rc::Rc;
use std::sync::atomic::{AtomicI32, Ordering};

use handcraft_core::constant::TOAST_DURATION;
use slint::{Model, VecModel, Weak};

use crate::{MainWindow, ToastMessage};

static NEXT_TOAST_ID: AtomicI32 = AtomicI32::new(1);

/// Visual severity of a toast notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ToastKind {
    /// Neutral informational toast.
    Info,
    /// Positive confirmation toast.
    Success,
    /// Error or warning toast.
    Error,
}

impl ToastKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Success => "success",
            Self::Error => "error",
        }
    }
}

/// Pushes a toast notification on the Slint UI thread and schedules removal after [`TOAST_DURATION`].
pub fn show_toast(weak: &Weak<MainWindow>, message: impl Into<String>, kind: ToastKind) {
    let message = message.into();
    let weak_clone = weak.clone();
    // Intentionally ignore: UI event loop may have already exited during shutdown.
    let _ = slint::invoke_from_event_loop(move || {
        let Some(win) = weak_clone.upgrade() else {
            return;
        };
        let id = NEXT_TOAST_ID.fetch_add(1, Ordering::Relaxed);
        let item = ToastMessage {
            id,
            message: message.into(),
            kind: kind.as_str().into(),
        };

        let existing = win.get_toasts();
        if let Some(vec_model) = existing.as_any().downcast_ref::<VecModel<ToastMessage>>() {
            vec_model.push(item);
        } else {
            let mut items: Vec<ToastMessage> = existing.iter().collect();
            items.push(item);
            win.set_toasts(Rc::new(VecModel::from(items)).into());
        }

        let weak_rm = weak_clone.clone();
        slint::Timer::single_shot(TOAST_DURATION, move || {
            let Some(win) = weak_rm.upgrade() else {
                return;
            };
            let model = win.get_toasts();
            if let Some(vec_model) = model.as_any().downcast_ref::<VecModel<ToastMessage>>()
                && let Some(idx) = (0..vec_model.row_count())
                    .find(|&i| vec_model.row_data(i).is_some_and(|t| t.id == id))
            {
                vec_model.remove(idx);
            }
        });
    });
}
