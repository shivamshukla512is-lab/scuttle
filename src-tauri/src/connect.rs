//! Connecting Scuttle to Claude Code by adding hooks (and a status line) to
//! `%USERPROFILE%\.claude\settings.json`. Everything we add is recognisable by its URL/command,
//! so Disconnect removes exactly our entries and nothing else.

use serde::Serialize;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub const PORT: u16 = 47821;
pub const HOOK_URL: &str = "http://127.0.0.1:47821/scuttle/hook";
const OUR_URL_PREFIX: &str = "http://127.0.0.1:47821/scuttle/";
const STATUSLINE_FLAG: &str = "--statusline";
/// Seconds Claude Code waits for our answer to a permission request (hold time + margin).
pub const APPROVAL_HOOK_TIMEOUT: u64 = 45;

/// Events Scuttle listens to.
pub const EVENTS: [&str; 14] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "Notification",
    "SubagentStart",
    "SubagentStop",
    "PreCompact",
    "PostCompact",
    "Stop",
    "StopFailure",
    "SessionEnd",
];

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub connected: bool,
    /// "ours" (we installed it), "theirs" (user already had one, left alone) or "none".
    pub status_line: String,
}

fn is_ours(hook: &Value) -> bool {
    hook.get("url").and_then(|u| u.as_str()).map(|u| u.starts_with(OUR_URL_PREFIX)).unwrap_or(false)
}

fn statusline_is_ours(settings: &Value) -> bool {
    settings
        .pointer("/statusLine/command")
        .and_then(|c| c.as_str())
        .map(|c| c.contains(STATUSLINE_FLAG) && c.to_lowercase().contains("scuttle"))
        .unwrap_or(false)
}

/// Add our hooks (and our status line, if the user has none). Safe to call repeatedly.
pub fn add(settings: &mut Value, exe: Option<&Path>) -> Result<Report, String> {
    if !settings.is_object() {
        return Err("settings.json isn't a JSON object".into());
    }
    remove(settings); // start clean so we never duplicate
    let obj = settings.as_object_mut().unwrap();
    let hooks = obj.entry("hooks").or_insert_with(|| Value::Object(Map::new()));
    let hooks = hooks.as_object_mut().ok_or("\"hooks\" in settings.json isn't an object")?;
    for ev in EVENTS {
        let groups = hooks.entry(ev).or_insert_with(|| Value::Array(vec![]));
        let groups = groups.as_array_mut().ok_or(format!("hooks.{ev} isn't a list"))?;
        // Short timeout so Claude Code never waits on us, except for permission requests,
        // which Scuttle may hold while you click Allow/Deny (see live::APPROVAL_HOLD).
        let timeout = if ev == "PermissionRequest" { APPROVAL_HOOK_TIMEOUT } else { 5 };
        groups.push(json!({ "hooks": [{ "type": "http", "url": HOOK_URL, "timeout": timeout }] }));
    }

    let status_line = match (obj.get("statusLine"), exe) {
        (None, Some(exe)) => {
            // Forward slashes: on Windows, Claude Code may run this through Git Bash.
            let path = exe.to_string_lossy().replace('\\', "/");
            obj.insert(
                "statusLine".into(),
                json!({ "type": "command", "command": format!("\"{path}\" {STATUSLINE_FLAG}") }),
            );
            "ours"
        }
        (Some(_), _) => "theirs",
        (None, None) => "none",
    };
    Ok(Report { connected: true, status_line: status_line.into() })
}

/// Remove only Scuttle's entries; tidy up anything left empty.
pub fn remove(settings: &mut Value) {
    let our_statusline = statusline_is_ours(settings);
    let Some(obj) = settings.as_object_mut() else { return };
    if our_statusline {
        obj.remove("statusLine");
    }
    let Some(hooks) = obj.get_mut("hooks").and_then(|h| h.as_object_mut()) else { return };
    for groups in hooks.values_mut() {
        if let Some(groups) = groups.as_array_mut() {
            for g in groups.iter_mut() {
                if let Some(list) = g.get_mut("hooks").and_then(|l| l.as_array_mut()) {
                    list.retain(|h| !is_ours(h));
                }
            }
            groups.retain(|g| g.get("hooks").and_then(|l| l.as_array()).map(|l| !l.is_empty()).unwrap_or(true));
        }
    }
    hooks.retain(|_, g| g.as_array().map(|a| !a.is_empty()).unwrap_or(true));
    if hooks.is_empty() {
        obj.remove("hooks");
    }
}

pub fn is_connected(settings: &Value) -> bool {
    EVENTS.iter().all(|ev| {
        settings
            .pointer(&format!("/hooks/{ev}"))
            .and_then(|g| g.as_array())
            .map(|groups| {
                groups.iter().any(|g| {
                    g.get("hooks").and_then(|l| l.as_array()).map(|l| l.iter().any(is_ours)).unwrap_or(false)
                })
            })
            .unwrap_or(false)
    })
}

// ─────────────────────────────── File I/O ───────────────────────────────

pub fn settings_path(home: &Path) -> PathBuf {
    home.join(".claude").join("settings.json")
}

fn read(path: &Path) -> Result<Value, String> {
    match std::fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok(json!({})),
        Ok(text) => serde_json::from_str(&text).map_err(|e| {
            format!("{} isn't valid JSON ({e}), so Scuttle won't touch it.", path.display())
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(format!("Couldn't read {}: {e}", path.display())),
    }
}

fn write(path: &Path, v: &Value) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())? + "\n";
    // Write to a temp file then rename, so a crash can't leave half a settings file.
    let tmp = path.with_extension("json.scuttle-tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

pub fn connect_file(path: &Path, exe: Option<&Path>) -> Result<Report, String> {
    let mut v = read(path)?;
    // Keep one backup of the user's original settings (first time only).
    let backup = path.with_extension("json.scuttle-backup");
    if path.exists() && !backup.exists() {
        let _ = std::fs::copy(path, &backup);
    }
    let report = add(&mut v, exe)?;
    write(path, &v)?;
    Ok(report)
}

pub fn disconnect_file(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let mut v = read(path)?;
    let before = v.clone();
    remove(&mut v);
    if v != before {
        write(path, &v)?;
    }
    Ok(())
}

pub fn is_connected_file(path: &Path) -> bool {
    read(path).map(|v| is_connected(&v)).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_and_remove_leave_user_settings_untouched() {
        let original = json!({
            "model": "opus",
            "hooks": { "PreToolUse": [ { "matcher": "Bash", "hooks": [ { "type": "command", "command": "echo hi" } ] } ] },
            "statusLine": { "type": "command", "command": "~/.claude/mine.sh" }
        });
        let mut v = original.clone();
        let r = add(&mut v, Some(Path::new("C:\\Apps\\Scuttle\\scuttle.exe"))).unwrap();
        assert_eq!(r.status_line, "theirs");
        assert!(is_connected(&v));
        // Their hook is still first, ours appended
        assert_eq!(v["hooks"]["PreToolUse"].as_array().unwrap().len(), 2);
        // Adding twice doesn't duplicate
        add(&mut v, None).unwrap();
        assert_eq!(v["hooks"]["PreToolUse"].as_array().unwrap().len(), 2);
        remove(&mut v);
        assert!(!is_connected(&v));
        assert_eq!(v, original);
    }

    #[test]
    fn installs_and_removes_our_statusline() {
        let mut v = json!({});
        let r = add(&mut v, Some(Path::new("C:\\Users\\shiva\\Scuttle\\scuttle.exe"))).unwrap();
        assert_eq!(r.status_line, "ours");
        assert_eq!(v["statusLine"]["command"], "\"C:/Users/shiva/Scuttle/scuttle.exe\" --statusline");
        remove(&mut v);
        assert_eq!(v, json!({}));
    }

    #[test]
    fn file_roundtrip_with_backup() {
        let dir = std::env::temp_dir().join(format!("scuttle-connect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = settings_path(&dir);
        // Missing file → created
        connect_file(&path, None).unwrap();
        assert!(is_connected_file(&path));
        disconnect_file(&path).unwrap();
        assert!(!is_connected_file(&path));
        // Invalid JSON → refuse, file unchanged
        std::fs::write(&path, "{ not json").unwrap();
        assert!(connect_file(&path, None).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
    }
}
