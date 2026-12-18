//! Win32 window styles, fullscreen detection and in-memory sound playback.

use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows_sys::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, HWND_TOPMOST, SPI_GETCLIENTAREAANIMATION, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    SystemParametersInfoW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

use crate::shell::OverlayKind;

fn hwnd_of(raw: isize) -> HWND {
    raw as HWND
}

/// Applies no-activate, tool-window and (for the stitch) click-through styles.
pub fn configure_overlay(hwnd: isize, kind: OverlayKind) {
    let h = hwnd_of(hwnd);
    // SAFETY: `h` is a window handle owned by this process; the calls only change its styles.
    unsafe {
        let mut ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        ex |= (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize;
        if kind == OverlayKind::Stitch {
            ex |= (WS_EX_TRANSPARENT | WS_EX_LAYERED) as isize;
        }
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex);
        SetWindowPos(
            h,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | 0x0001 | 0x0002,
        );
    }
}

/// Shows or hides the window without activating it.
pub fn show_no_activate(hwnd: isize, visible: bool) {
    // SAFETY: plain show/hide of a window owned by this process.
    unsafe {
        ShowWindow(
            hwnd_of(hwnd),
            if visible { SW_SHOWNOACTIVATE } else { SW_HIDE },
        );
    }
}

/// Moves and sizes the window (physical pixels), keeping it topmost and inactive.
pub fn place_no_activate(hwnd: isize, x: i32, y: i32, width: i32, height: i32) {
    // SAFETY: repositions a window owned by this process.
    unsafe {
        SetWindowPos(
            hwnd_of(hwnd),
            HWND_TOPMOST,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE,
        );
    }
}

/// `true` while a fullscreen game, video or presentation is in front.
pub fn fullscreen_app_active() -> bool {
    let mut state = 0;
    // SAFETY: `state` is a valid out pointer for the duration of the call.
    let hr = unsafe { SHQueryUserNotificationState(&mut state) };
    hr >= 0
        && matches!(
            state,
            QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
        )
}

/// `true` when Windows animation effects are turned off.
pub fn prefers_reduced_motion() -> bool {
    let mut enabled: i32 = 1;
    // SAFETY: `enabled` is a valid BOOL out pointer.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        )
    };
    ok != 0 && enabled == 0
}

/// The work area of the monitor nearest to the point.
pub fn work_area_at(x: i32, y: i32) -> Option<(i32, i32, i32, i32)> {
    // SAFETY: MONITORINFO is initialised with its size as the API requires.
    unsafe {
        let monitor = MonitorFromPoint(
            windows_sys::Win32::Foundation::POINT { x, y },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let RECT {
            left,
            top,
            right,
            bottom,
        } = info.rcWork;
        Some((left, top, right - left, bottom - top))
    }
}

/// Keeps the buffer that `PlaySoundW` is reading alive until the next sound replaces it.
static PLAYING: Mutex<Option<Arc<Vec<u8>>>> = Mutex::new(None);

/// Plays a WAV held in memory, asynchronously.
pub fn play_wav(wav: Arc<Vec<u8>>) {
    let mut guard = match PLAYING.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    let ptr = wav.as_ptr();
    // The previous buffer is replaced only after the new sound has started.
    // SAFETY: SND_MEMORY reads from `ptr`, which `PLAYING` keeps alive until the next call.
    unsafe {
        PlaySoundW(
            ptr.cast(),
            std::ptr::null_mut(),
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
    *guard = Some(wav);
}

/// `true` when the machine has an OpenGL 3 or newer driver that the UI renderer can use.
///
/// Virtual machines, remote desktops and some build servers only have Microsoft's OpenGL 1.1
/// fallback; the app then draws with the software renderer instead of failing to start.
pub fn opengl_usable() -> bool {
    use windows_sys::Win32::Graphics::Gdi::{GetDC, ReleaseDC};
    use windows_sys::Win32::Graphics::OpenGL::{
        ChoosePixelFormat, GL_VERSION, PFD_DRAW_TO_WINDOW, PFD_MAIN_PLANE, PFD_SUPPORT_OPENGL,
        PFD_TYPE_RGBA, PIXELFORMATDESCRIPTOR, SetPixelFormat, glGetString, wglCreateContext,
        wglDeleteContext, wglMakeCurrent,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow};

    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    // SAFETY: a throwaway hidden window and GL context are created, queried and destroyed here;
    // every handle is checked before use and released on every path.
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            0,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return true;
        }
        let dc = GetDC(hwnd);
        let mut ok = false;
        if !dc.is_null() {
            let mut pfd: PIXELFORMATDESCRIPTOR = std::mem::zeroed();
            pfd.nSize = std::mem::size_of::<PIXELFORMATDESCRIPTOR>() as u16;
            pfd.nVersion = 1;
            pfd.dwFlags = PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL;
            pfd.iPixelType = PFD_TYPE_RGBA;
            pfd.cColorBits = 32;
            pfd.iLayerType = PFD_MAIN_PLANE as u8;
            let format = ChoosePixelFormat(dc, &pfd);
            if format != 0 && SetPixelFormat(dc, format, &pfd) != 0 {
                let ctx = wglCreateContext(dc);
                if !ctx.is_null() {
                    if wglMakeCurrent(dc, ctx) != 0 {
                        let ptr = glGetString(GL_VERSION);
                        if !ptr.is_null() {
                            let text = std::ffi::CStr::from_ptr(ptr.cast()).to_string_lossy();
                            let major = text
                                .split(|c: char| !c.is_ascii_digit())
                                .find(|s| !s.is_empty())
                                .and_then(|s| s.parse::<u32>().ok())
                                .unwrap_or(0);
                            ok = major >= 3;
                        }
                        wglMakeCurrent(std::ptr::null_mut(), std::ptr::null_mut());
                    }
                    wglDeleteContext(ctx);
                }
            }
            ReleaseDC(hwnd, dc);
        }
        DestroyWindow(hwnd);
        ok
    }
}
