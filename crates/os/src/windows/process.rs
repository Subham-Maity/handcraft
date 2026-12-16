//! Windows background process creation flags and thread priority helpers.

use std::os::windows::process::CommandExt;

use windows_sys::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, GetCurrentThread, SetThreadPriority,
    THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END,
};

fn background_creation_flags(below_normal: bool) -> u32 {
    if below_normal {
        CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS
    } else {
        CREATE_NO_WINDOW
    }
}

/// Configures a `std::process::Command` to run without a console window.
///
/// When `below_normal` is `true`, also sets `BELOW_NORMAL_PRIORITY_CLASS`
/// so CPU-heavy background work (such as the inference worker) does not
/// starve interactive typing.
pub fn configure_background_command(cmd: &mut std::process::Command, below_normal: bool) {
    cmd.creation_flags(background_creation_flags(below_normal));
}

/// Async `tokio::process::Command` equivalent of [`configure_background_command`].
pub fn configure_tokio_background_command(cmd: &mut tokio::process::Command, below_normal: bool) {
    cmd.creation_flags(background_creation_flags(below_normal));
}

/// Switches the calling thread into Windows background processing mode
/// (`THREAD_MODE_BACKGROUND_BEGIN`), lowering CPU and I/O priority.
///
/// Returns `true` if the OS accepted the transition.
pub fn begin_background_priority() -> bool {
    let ok = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
    ok != 0
}

/// Restores the calling thread from Windows background processing mode
/// (`THREAD_MODE_BACKGROUND_END`).
///
/// Returns `true` if the OS accepted the transition.
pub fn end_background_priority() -> bool {
    let ok = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) };
    ok != 0
}

/// RAII guard that enters Windows background thread priority and restores it on drop.
pub struct BackgroundPriorityGuard {
    active: bool,
}

impl BackgroundPriorityGuard {
    /// Enters background thread priority for the current thread.
    pub fn enter() -> Self {
        Self {
            active: begin_background_priority(),
        }
    }
}

impl Drop for BackgroundPriorityGuard {
    fn drop(&mut self) {
        if self.active {
            // Intentionally ignore: best-effort thread priority restore on drop.
            let _ = end_background_priority();
        }
    }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};

    use super::{
        BackgroundPriorityGuard, background_creation_flags, configure_background_command,
        configure_tokio_background_command,
    };

    #[test]
    fn creation_flags_include_no_window_and_optional_below_normal() {
        assert_eq!(background_creation_flags(false), CREATE_NO_WINDOW);
        assert_eq!(
            background_creation_flags(true),
            CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS
        );
    }

    #[test]
    fn command_configurators_accept_std_and_tokio_commands() {
        let mut std_cmd = std::process::Command::new("cmd");
        configure_background_command(&mut std_cmd, true);

        let mut tokio_cmd = tokio::process::Command::new("cmd");
        configure_tokio_background_command(&mut tokio_cmd, false);
    }

    #[test]
    fn background_priority_guard_enters_and_drops_cleanly() {
        let _guard = BackgroundPriorityGuard::enter();
    }
}
