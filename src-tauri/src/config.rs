//! Settings saved between runs, in %APPDATA%\Scuttle\config.json

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CrabSize {
    Small,
    Medium,
    Large,
}

impl CrabSize {
    /// The crab's box, in logical px. Each step makes his pixels one screen pixel bigger.
    pub fn px(self) -> f64 {
        match self {
            Self::Small => 64.0,
            Self::Medium => 96.0,
            Self::Large => 128.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Whatever Windows is set to.
    Auto,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sound {
    Off,
    /// When Claude needs you.
    Waiting,
    /// When Claude needs you, and when it finishes.
    Done,
}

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
    pub crab_size: CrabSize,
    /// Stroll along the taskbar while Claude works. Off: he works where he stands.
    pub wander: bool,
    /// Let go of him mid-swing and he flies. Off: he always stays where he's put.
    pub throwing: bool,
    pub theme: Theme,
    pub sound: Sound,
    /// Open the card when a usage limit is about to run out.
    pub limit_warnings: bool,
    /// Get out of the way of fullscreen games and videos.
    pub hide_in_fullscreen: bool,
}

/// What the settings screen may change with `set_setting`. The rest has side effects of its own.
const EDITABLE: &[&str] = &[
    "autoPeek", "activeMascot", "debug", "approvals", "followApp", "crabSize", "wander", "throwing",
    "theme", "sound", "limitWarnings", "hideInFullscreen",
];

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
            crab_size: CrabSize::Small,
            wander: true,
            throwing: true,
            theme: Theme::Auto,
            sound: Sound::Off,
            limit_warnings: true,
            hide_in_fullscreen: true,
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

    /// Change one setting by its name in config.json.
    pub fn set(&mut self, name: &str, value: Value) -> Result<(), String> {
        if !EDITABLE.contains(&name) {
            return Err(format!("There's no setting called {name}."));
        }
        let mut all = serde_json::to_value(&*self).map_err(|e| e.to_string())?;
        all[name] = value;
        *self = serde_json::from_value(all).map_err(|e| e.to_string())?;
        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn older_config_files_keep_their_settings() {
        let cfg: Config = serde_json::from_str(r#"{"crabPos":[10,20],"autoPeek":false,"claudeConnected":true}"#).unwrap();
        assert_eq!(cfg.crab_pos, Some((10, 20)));
        assert!(!cfg.auto_peek && cfg.claude_connected);
        assert!(cfg.wander && cfg.throwing && cfg.limit_warnings && cfg.hide_in_fullscreen);
        assert_eq!((cfg.crab_size, cfg.sound), (CrabSize::Small, Sound::Off));
    }

    #[test]
    fn changes_one_setting_at_a_time() {
        let mut cfg = Config { crab_pos: Some((3, 4)), ..Default::default() };
        cfg.set("crabSize", json!("large")).unwrap();
        cfg.set("wander", json!(false)).unwrap();
        assert_eq!(cfg.crab_size, CrabSize::Large);
        assert!(!cfg.wander);
        assert_eq!(cfg.crab_pos, Some((3, 4)), "the rest stays");
    }

    #[test]
    fn refuses_nonsense() {
        let mut cfg = Config::default();
        assert!(cfg.set("crabSize", json!("enormous")).is_err());
        assert!(cfg.set("wander", json!("yes")).is_err());
        assert!(cfg.set("claudeConnected", json!(true)).is_err(), "connecting has to edit Claude's settings too");
        assert_eq!(cfg.crab_size, CrabSize::Small);
    }
}
