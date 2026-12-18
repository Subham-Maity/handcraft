//! Borderless, click-through, no-activate overlay window for spelling/grammar underlines.

use std::cell::RefCell;
use std::rc::Rc;

use handcraft_core::bridge::ScreenRect;
use handcraft_os::shell::{self, OverlayKind};
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::{ComponentHandle, PhysicalPosition, PhysicalSize, VecModel, Window};

use crate::{UnderlineItem, UnderlineWindow};

thread_local! {
    static UNDERLINE: RefCell<Option<UnderlineUi>> = const { RefCell::new(None) };
}

struct UnderlineUi {
    win: UnderlineWindow,
    configured: bool,
    shown: bool,
}

fn hwnd_of(window: &Window) -> Option<isize> {
    window
        .with_winit_window(|w| match w.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
            _ => None,
        })
        .flatten()
}

fn with_underline(f: impl FnOnce(&mut UnderlineUi)) {
    UNDERLINE.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut()
            && let Some(ui) = guard.as_mut()
        {
            f(ui);
        }
    });
}

fn on_ui(f: impl FnOnce(&mut UnderlineUi) + Send + 'static) {
    // Intentionally ignore: the event loop may already be shutting down.
    let _ = slint::invoke_from_event_loop(move || with_underline(f));
}

/// Registers the underline overlay window on the UI thread.
pub fn install(win: UnderlineWindow) {
    UNDERLINE.with(|cell| {
        *cell.borrow_mut() = Some(UnderlineUi {
            win,
            configured: false,
            shown: false,
        });
    });
}

/// Shows red spelling underlines at `rects` inside the focused control `anchor`.
pub fn post_underlines(anchor: ScreenRect, rects: Vec<ScreenRect>) {
    on_ui(move |ui| {
        if rects.is_empty() {
            ui.hide();
            return;
        }
        let scale = ui.win.window().scale_factor().max(1.0);
        let items: Vec<UnderlineItem> = rects
            .into_iter()
            .map(|r| UnderlineItem {
                x: (r.x - anchor.x) as f32 / scale,
                y: ((r.y + r.height - anchor.y - 2).max(0)) as f32 / scale,
                width: (r.width.max(4)) as f32 / scale,
                kind: "spell".into(),
            })
            .collect();
        ui.win.set_items(Rc::new(VecModel::from(items)).into());
        ui.win.set_green_opacity(1.0);
        ui.win
            .window()
            .set_position(PhysicalPosition::new(anchor.x, anchor.y));
        ui.win.window().set_size(PhysicalSize::new(
            u32::try_from(anchor.width.max(1)).unwrap_or(1),
            u32::try_from(anchor.height.max(1)).unwrap_or(1),
        ));
        if !ui.configured {
            let _ = ui.win.show();
            if let Some(h) = hwnd_of(ui.win.window()) {
                shell::configure_overlay(h, OverlayKind::Stitch);
                ui.configured = true;
            }
        }
        if let Some(h) = hwnd_of(ui.win.window()) {
            shell::show_no_activate(h, true);
            ui.shown = true;
        }
    });
}

/// Hides the underline overlay without stealing focus.
pub fn post_hide() {
    on_ui(|ui| ui.hide());
}

impl UnderlineUi {
    fn hide(&mut self) {
        if self.shown {
            if let Some(h) = hwnd_of(self.win.window()) {
                shell::show_no_activate(h, false);
            }
            self.shown = false;
        }
    }
}
