//! Global hotkey registration (`Ctrl+Alt+Space`, plan §11.1, Q4).

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

use crate::bootstrap::runtime::{AppCommand, BackgroundRuntime};

/// Owns the registered global hotkey for the lifetime of the GUI event loop.
pub struct HotkeyHandle {
    _manager: GlobalHotKeyManager,
    _hotkey: HotKey,
}

/// Registers `Ctrl+Alt+Space` on the main thread and forwards presses to `rt`.
///
/// The event handler only sends [`AppCommand::HotkeyPressed`] and returns immediately.
pub fn register_global_hotkey(rt: &BackgroundRuntime) -> Result<HotkeyHandle, String> {
    let manager = GlobalHotKeyManager::new()
        .map_err(|err| format!("Failed to initialize hotkey manager: {err}"))?;
    let hotkey = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space);
    manager
        .register(hotkey)
        .map_err(|err| format!("Failed to register Ctrl+Alt+Space: {err}"))?;

    let target_id = hotkey.id();
    let sender = rt.sender();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.id == target_id && event.state == HotKeyState::Pressed {
            // Intentionally ignore: channel only closes during shutdown.
            let _ = sender.send(AppCommand::HotkeyPressed);
        }
    }));

    Ok(HotkeyHandle {
        _manager: manager,
        _hotkey: hotkey,
    })
}
