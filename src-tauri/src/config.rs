//! Settings saved between runs, in %APPDATA%\Scuttle\config.json

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    /// Where the user dragged the crab (physical px). `None` = perched on the taskbar.
    pub crab_pos: Option<(i32, i32)>,
    /// Open the card automatically when Claude needs you.
    pub auto_peek: bool,
    /// Mascot pack id (folder name); "crab" is the built-in one.
    pub active_mascot: String,
    /// Show the debug buttons in the card.
    pub debug: bool,
    /// The user clicked "Connect to Claude Code". Hooks are added while Scuttle runs
    /// and removed when it quits, so Claude Code never calls a Scuttle that isn't there.
    pub claude_connected: bool,
    /// Show Allow/Deny buttons for Claude Code permission prompts.
    pub approvals: bool,
    /// Show what the Claude desktop app is doing too (see desktop.rs).
    pub follow_app: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            crab_pos: None,
            auto_peek: true,
            active_mascot: "crab".into(),
            debug: cfg!(debug_assertions),
            claude_connected: false,
            approvals: true,
            follow_app: true,
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, s);
        }
    }
}
