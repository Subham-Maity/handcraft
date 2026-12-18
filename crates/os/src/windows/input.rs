//! Keyboard modifier release waiting and `SendInput` shortcuts (Ctrl+C, Ctrl+A, Ctrl+V).

use std::mem::size_of;
use std::time::{Duration, Instant};

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL,
    VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};

const MODIFIER_POLL_INTERVAL: Duration = Duration::from_millis(10);
const MODIFIER_WAIT_TIMEOUT: Duration = Duration::from_millis(500);

const VK_A: VIRTUAL_KEY = 0x41;
const VK_C: VIRTUAL_KEY = 0x43;
const VK_V: VIRTUAL_KEY = 0x56;
const VK_Z: VIRTUAL_KEY = 0x5A;

/// Polls until all modifier keys (Ctrl, Shift, Alt, Win) are released, up to 500 ms.
pub fn wait_for_modifiers_release() {
    let modifiers = [
        VK_CONTROL,
        VK_LCONTROL,
        VK_RCONTROL,
        VK_SHIFT,
        VK_LSHIFT,
        VK_RSHIFT,
        VK_MENU,
        VK_LMENU,
        VK_RMENU,
        VK_LWIN,
        VK_RWIN,
    ];

    let deadline = Instant::now() + MODIFIER_WAIT_TIMEOUT;
    loop {
        let any_pressed = modifiers
            .iter()
            .any(|&vk| (unsafe { GetAsyncKeyState(i32::from(vk)) } as u16 & 0x8000) != 0);
        if !any_pressed || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(MODIFIER_POLL_INTERVAL);
    }
}

/// Sends `Ctrl+C` using `SendInput`.
pub fn send_ctrl_c() -> bool {
    send_ctrl_combo(VK_C)
}

/// Sends `Ctrl+A` using `SendInput`.
pub fn send_ctrl_a() -> bool {
    send_ctrl_combo(VK_A)
}

/// Sends `Ctrl+Z` using `SendInput`.
pub fn send_ctrl_z() -> bool {
    send_ctrl_combo(VK_Z)
}

/// Sends `Ctrl+V` using `SendInput`.
pub fn send_ctrl_v() -> bool {
    send_ctrl_combo(VK_V)
}

fn send_ctrl_combo(key: VIRTUAL_KEY) -> bool {
    let mut inputs = [
        key_input(VK_CONTROL, false),
        key_input(key, false),
        key_input(key, true),
        key_input(VK_CONTROL, true),
    ];
    // SAFETY: `inputs` is a contiguous array of 4 valid `INPUT` structs.
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_mut_ptr(),
            size_of::<INPUT>() as i32,
        )
    };
    sent == inputs.len() as u32
}

fn key_input(vk: VIRTUAL_KEY, key_up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if key_up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}
