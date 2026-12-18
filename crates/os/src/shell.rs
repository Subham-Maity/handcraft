//! Window styling, fullscreen detection and sound playback for the floating pill.
//!
//! Everything here is best-effort: on platforms without an implementation the calls
//! do nothing, so the app still runs (the pill is then an ordinary always-on-top window).

/// How an overlay window should behave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayKind {
    /// The pill: never takes focus, but receives clicks.
    Pill,
    /// The in-field stitch: never takes focus and lets every click through.
    Stitch,
}

/// Makes the native window `hwnd` a no-focus, always-on-top tool window.
pub fn configure_overlay(hwnd: isize, kind: OverlayKind) {
    #[cfg(target_os = "windows")]
    crate::windows::shell::configure_overlay(hwnd, kind);
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd, kind);
}

/// Shows or hides `hwnd` without activating it.
pub fn show_no_activate(hwnd: isize, visible: bool) {
    #[cfg(target_os = "windows")]
    crate::windows::shell::show_no_activate(hwnd, visible);
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd, visible);
}

/// Moves and sizes `hwnd` in physical pixels without activating it.
pub fn place_no_activate(hwnd: isize, x: i32, y: i32, width: i32, height: i32) {
    #[cfg(target_os = "windows")]
    crate::windows::shell::place_no_activate(hwnd, x, y, width, height);
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd, x, y, width, height);
}

/// `true` while a fullscreen video, game or presentation owns the screen.
pub fn fullscreen_app_active() -> bool {
    #[cfg(target_os = "windows")]
    {
        crate::windows::shell::fullscreen_app_active()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// `true` when the OS asks apps to reduce motion.
pub fn prefers_reduced_motion() -> bool {
    #[cfg(target_os = "windows")]
    {
        crate::windows::shell::prefers_reduced_motion()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Plays a WAV file held in memory, without blocking. Silent where unsupported.
pub fn play_wav(wav: std::sync::Arc<Vec<u8>>) {
    #[cfg(target_os = "windows")]
    crate::windows::shell::play_wav(wav);
    #[cfg(not(target_os = "windows"))]
    let _ = wav;
}

/// The work area (screen minus taskbar) containing the point, as `(x, y, width, height)`.
pub fn work_area_at(x: i32, y: i32) -> Option<(i32, i32, i32, i32)> {
    #[cfg(target_os = "windows")]
    {
        crate::windows::shell::work_area_at(x, y)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (x, y);
        None
    }
}

/// `false` when the machine has no usable OpenGL 3 driver (the UI should use software drawing).
pub fn opengl_usable() -> bool {
    #[cfg(target_os = "windows")]
    {
        crate::windows::shell::opengl_usable()
    }
    #[cfg(not(target_os = "windows"))]
    {
        true
    }
}
