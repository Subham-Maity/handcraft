//! macOS LaunchAgent autostart adapter (`~/Library/LaunchAgents/com.handcraft.app.plist`).

use std::fs;
use std::path::{Path, PathBuf};

use handcraft_core::autostart::{Autostart, AutostartError};

const LAUNCH_AGENT_LABEL: &str = "com.handcraft.app";
const LAUNCH_AGENT_FILENAME: &str = "com.handcraft.app.plist";

/// Manages Handcraft login autostart via a user LaunchAgent plist.
#[derive(Debug, Default, Clone)]
pub struct MacosAutostart;

impl MacosAutostart {
    /// Creates a new [`MacosAutostart`].
    pub fn new() -> Self {
        Self
    }

    fn plist_path() -> Result<PathBuf, AutostartError> {
        let base = directories::BaseDirs::new()
            .ok_or_else(|| AutostartError::Os("Could not resolve home directory".to_owned()))?;
        Ok(base
            .home_dir()
            .join("Library")
            .join("LaunchAgents")
            .join(LAUNCH_AGENT_FILENAME))
    }
}

impl Autostart for MacosAutostart {
    fn is_enabled(&self) -> Result<bool, AutostartError> {
        let path = Self::plist_path()?;
        Ok(path.exists())
    }

    fn set_enabled(&self, enabled: bool) -> Result<(), AutostartError> {
        let path = Self::plist_path()?;
        if !enabled {
            if path.exists() {
                fs::remove_file(&path).map_err(|err| AutostartError::Os(err.to_string()))?;
            }
            return Ok(());
        }

        let exe = std::env::current_exe()
            .map_err(|err| AutostartError::ExecutablePath(err.to_string()))?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| AutostartError::Os(err.to_string()))?;
        }
        let content = format_launchagent_plist(&exe);
        fs::write(&path, content).map_err(|err| AutostartError::Os(err.to_string()))
    }
}

/// Formats the macOS LaunchAgent plist launching `exe` with `--tray` at login.
pub fn format_launchagent_plist(exe: &Path) -> String {
    let exe_escaped = xml_escape(&exe.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LAUNCH_AGENT_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{exe_escaped}</string>
        <string>--tray</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#
    )
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launchagent_plist_includes_tray_and_run_at_load() {
        let plist = format_launchagent_plist(Path::new(
            "/Applications/Handcraft.app/Contents/MacOS/handcraft",
        ));
        assert!(plist.contains("<string>com.handcraft.app</string>"));
        assert!(
            plist.contains("<string>/Applications/Handcraft.app/Contents/MacOS/handcraft</string>")
        );
        assert!(plist.contains("<string>--tray</string>"));
        assert!(plist.contains("<key>RunAtLoad</key>"));
        assert!(plist.contains("<true/>"));
    }
}
