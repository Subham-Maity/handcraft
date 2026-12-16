//! Linux XDG autostart adapter (`~/.config/autostart/handcraft.desktop`).

use std::fs;
use std::path::{Path, PathBuf};

use handcraft_core::autostart::{Autostart, AutostartError};

const DESKTOP_FILENAME: &str = "handcraft.desktop";

/// Manages Handcraft login autostart via an XDG `.desktop` entry.
#[derive(Debug, Default)]
pub struct LinuxAutostart;

impl LinuxAutostart {
    /// Creates a new [`LinuxAutostart`] adapter.
    pub fn new() -> Self {
        Self
    }

    fn desktop_entry_path() -> Result<PathBuf, AutostartError> {
        let base_dirs = directories::BaseDirs::new()
            .ok_or_else(|| AutostartError::Os("could not resolve XDG config directory".into()))?;
        Ok(base_dirs
            .config_dir()
            .join("autostart")
            .join(DESKTOP_FILENAME))
    }
}

/// Formats the XDG autostart `.desktop` file contents for `exe`.
pub fn format_xdg_autostart(exe: &Path) -> String {
    let exec_path = exe.display();
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Handcraft\n\
         Comment=Private offline writing assistant\n\
         Exec=\"{exec_path}\" --tray\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

impl Autostart for LinuxAutostart {
    fn is_enabled(&self) -> Result<bool, AutostartError> {
        let path = Self::desktop_entry_path()?;
        Ok(path.exists())
    }

    fn set_enabled(&self, enabled: bool) -> Result<(), AutostartError> {
        let path = Self::desktop_entry_path()?;
        if enabled {
            let exe = std::env::current_exe()
                .map_err(|err| AutostartError::ExecutablePath(err.to_string()))?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|err| AutostartError::Os(err.to_string()))?;
            }
            let content = format_xdg_autostart(&exe);
            fs::write(&path, content).map_err(|err| AutostartError::Os(err.to_string()))?;
        } else if path.exists() {
            fs::remove_file(&path).map_err(|err| AutostartError::Os(err.to_string()))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn xdg_autostart_includes_tray_exec() {
        let desktop = format_xdg_autostart(Path::new("/usr/local/bin/handcraft"));
        assert!(desktop.contains("[Desktop Entry]"));
        assert!(desktop.contains("Exec=\"/usr/local/bin/handcraft\" --tray"));
        assert!(desktop.contains("X-GNOME-Autostart-enabled=true"));
    }
}
