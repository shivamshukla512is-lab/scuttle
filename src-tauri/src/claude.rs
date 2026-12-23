//! Understanding Claude Code's data: hook events, transcript lines and status-line JSON.
//! Pure functions only (no I/O), so everything here is unit tested.

use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Pending {
    /// Tells requests apart on the card. Given out by live.rs.
    pub id: String,
    pub tool: String,
    /// Everything the user needs to judge it, never shortened.
    pub detail: String,
    /// Set while Scuttle is holding a permission request the user can Allow/Deny from the card.
    pub approval_id: Option<String>,
    /// When Scuttle gives up and lets Claude Code ask instead (ms since epoch).
    pub expires_ms: Option<u64>,
    /// The subagent that's asking; `None` is the main conversation.
    #[serde(skip)]
    pub agent: Option<String>,
}

impl Pending {
    pub fn new(tool: impl Into<String>, detail: impl Into<String>) -> Self {
        Pending { tool: tool.into(), detail: detail.into(), ..Default::default() }
    }
}

/// One Claude Code session, as shown in the HUD.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub project: String,
    /// idle | thinking | working | waiting | done | error | sleeping
    pub state: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub context_used: Option<u64>,
    pub context_max: Option<u64>,
    /// Claude Code's own "% of context used", when it reports it (status line).
    pub context_pct: Option<f64>,
    pub written: u64,
    pub cost_usd: Option<f64>,
    /// What Claude is waiting on you for (permissions or questions), oldest first. There can be
    /// several, because subagents ask independently.
    pub pending: Vec<Pending>,
    /// What Claude is doing right now, in plain words.
    pub activity: Option<String>,
    /// The first line of Claude's last reply.
    pub said: Option<String>,
    /// Tasks the user lined up on the card, handed to Claude one at a time as it finishes.
    pub queued: Vec<String>,
    /// True once we've received a hook event (exact states). False = guessing from the transcript.
    pub hooked: bool,
    /// This is the Claude desktop app (see desktop.rs), not a Claude Code session.
    pub app: bool,
    /// Milliseconds since the Unix epoch of the last activity.
    pub updated_ms: u64,

    /// Order in which sessions turned up, so the list on the card doesn't jump around.
    #[serde(skip)]
    pub order: u64,
    #[serde(skip)]
    pub transcript_path: Option<String>,
    #[serde(skip)]
    pub offset: u64,
    /// Output tokens per message id (Claude Code can log one message over several lines).
    #[serde(skip)]
    pub outputs: HashMap<String, u64>,
    #[serde(skip)]
    pub last_tool: Option<Pending>,
    /// Claude Code's status line has reported numbers for this session. They're exact, so the
    /// transcript (our own estimate) no longer overrides context or tokens written.
    #[serde(skip)]
    pub exact: bool,
}

/// Plan usage limits (account-wide), from the status line or usage.rs.
#[derive(Debug, Clone, Serialize, serde::Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub five_hour_used: Option<f64>,
    pub five_hour_resets: Option<i64>,
    pub seven_day_used: Option<f64>,
    pub seven_day_resets: Option<i64>,
    /// When Claude Code told us (ms since epoch).
    #[serde(default)]
    pub as_of_ms: u64,
}

impl Session {
    pub fn new(id: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let order = NEXT.fetch_add(1, Ordering::Relaxed);
        Session { id: id.into(), state: "idle".into(), order, ..Default::default() }
    }
}

fn s(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(|x| x.as_str()).map(str::to_string)
}

pub fn project_name(cwd: &str) -> String {
    cwd.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(cwd)
        .to_string()
}

/// "claude-opus-5-5" → "Opus 5.5", "claude-sonnet-4-5-20250929" → "Sonnet 4.5".
pub fn pretty_model(id: &str) -> String {
    let id = id.split('[').next().unwrap_or(id); // drop suffixes like "[1m]"
    let parts: Vec<&str> = id.trim_start_matches("claude-").split('-').collect();
    let mut name = Vec::new();
    let mut version = Vec::new();
    for p in parts {
        if p.chars().all(|c| c.is_ascii_digit()) {
            if p.len() >= 6 {
                continue; // a date like 20250929
            }
            version.push(p.to_string());
        } else if version.is_empty() {
            let mut c = p.chars();
            if let Some(f) = c.next() {
                name.push(f.to_uppercase().collect::<String>() + c.as_str());
            }
        }
    }
    let mut out = name.join(" ");
    if !version.is_empty() {
        out.push(' ');
        out.push_str(&version.join("."));
    }
    if out.is_empty() { id.to_string() } else { out }
}

/// Tools that ask the user something instead of doing something. They aren't real permission
/// requests, so Scuttle never offers Allow/Deny for them; you answer in Claude Code.
pub fn is_question_tool(tool: &str) -> bool {
    matches!(tool, "AskUserQuestion")
}

/// Everything a tool call will do, for the user to judge before allowing it. Nothing is left out:
/// tools we don't know show their whole input.
pub fn tool_detail(tool: &str, input: Option<&Value>) -> String {
    let Some(input) = input else { return String::new() };
    let field = match tool {
        "Bash" | "PowerShell" | "Monitor" => "/command",
        "Read" | "Edit" | "MultiEdit" | "Write" => "/file_path",
        "NotebookEdit" => "/notebook_path",
        "WebFetch" => "/url",
        "WebSearch" => "/query",
        // { "questions": [ { "question": "Can I access …?", "options": [...] } ] }
        "AskUserQuestion" => "/questions/0/question",
        _ => "",
    };
    let text = match input.pointer(field) {
        Some(Value::String(t)) => t.clone(),
        _ => serde_json::to_string_pretty(input).unwrap_or_default(),
    };
    reveal(&text)
}

/// Spell out invisible and direction-changing characters, which could make a command look like
/// a different one.
fn reveal(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.replace("\r\n", "\n").chars() {
        let hidden = (c.is_control() && c != '\n' && c != '\t')
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{00AD}');
        if hidden {
            out.push_str(&format!("<U+{:04X}>", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

/// One line, at most `max` characters.
fn short(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > max {
        line.chars().take(max - 1).collect::<String>() + "…"
    } else {
        line
    }
}

/// What a tool call is doing, in plain words: "Running npm test", "Editing App.tsx".
pub fn activity(tool: &str, input: Option<&Value>) -> String {
    let get = |k: &str| input.and_then(|i| i.get(k)).and_then(|v| v.as_str()).unwrap_or("");
    let text = match tool {
        "Bash" | "PowerShell" | "Monitor" => format!("Running {}", get("command")),
        "Read" => format!("Reading {}", project_name(get("file_path"))),
        "Edit" | "MultiEdit" | "Write" => format!("Editing {}", project_name(get("file_path"))),
        "NotebookEdit" => format!("Editing {}", project_name(get("notebook_path"))),
        "Grep" | "Glob" => format!("Searching for {}", get("pattern")),
        "WebSearch" => format!("Searching the web for {}", get("query")),
        "WebFetch" => format!("Reading {}", get("url")),
        "Agent" | "Task" => format!("Starting a helper: {}", get("description")),
        "AskUserQuestion" => "Asking you something".into(),
        _ => format!("Using {tool}"),
    };
    short(&text, 120)
}

/// The first line of a reply that says something, without its Markdown.
fn first_line(reply: &str) -> Option<String> {
    reply
        .lines()
        .map(|l| l.replace("**", "").replace('`', ""))
        .map(|l| l.trim_start_matches(['#', '-', '*', '>', ' ']).trim().to_string())
        .find(|l| l.chars().any(char::is_alphanumeric))
        .map(|l| short(&l, 160))
}

/// Claude stopped, but only until this background work wakes it up again: not really done.
/// Shell commands don't count, since a dev server can run forever.
pub fn waiting_on_agents(v: &Value) -> bool {
    v.get("background_tasks").and_then(|t| t.as_array()).is_some_and(|tasks| {
        tasks.iter().any(|t| matches!(t.get("type").and_then(|x| x.as_str()), Some("subagent" | "workflow")))
    })
}

fn effort_of(v: &Value) -> Option<String> {
    match v.get("effort") {
        Some(Value::String(e)) => Some(e.clone()),
        Some(o) => o.get("level").and_then(|l| l.as_str()).map(str::to_string),
        None => None,
    }
}

/// Apply one hook event to a session. Returns false for events we ignore.
pub fn apply_hook(sess: &mut Session, v: &Value, now_ms: u64) -> bool {
    let event = s(v, "hook_event_name").unwrap_or_default();
    sess.hooked = true;
    sess.updated_ms = now_ms;
    if let Some(cwd) = s(v, "cwd") {
        sess.project = project_name(&cwd);
    }
    if let Some(p) = s(v, "transcript_path") {
        if sess.transcript_path.as_deref() != Some(&p) {
            sess.transcript_path = Some(p);
            sess.offset = 0;
            sess.outputs.clear();
        }
    }
    if let Some(e) = effort_of(v) {
        sess.effort = Some(e);
    }

    let agent = s(v, "agent_id");
    let tool_pending = |v: &Value| -> Option<Pending> {
        let tool = s(v, "tool_name")?;
        let detail = tool_detail(&tool, v.get("tool_input"));
        // Questions are shown as "Claude has a question", not "wants to use AskUserQuestion"
        let label = if is_question_tool(&tool) { "Question".to_string() } else { tool };
        Some(Pending { agent: agent.clone(), ..Pending::new(label, detail) })
    };
    // Whoever does something new has had their answer. Other agents may still be waiting.
    let answered = |sess: &mut Session| sess.pending.retain(|p| p.agent != agent);

    match event.as_str() {
        "SessionStart" => {
            sess.state = "idle".into();
            sess.pending.clear();
        }
        "UserPromptSubmit" => {
            sess.state = "thinking".into();
            // Also drops requests from agents the user interrupted.
            sess.pending.clear();
            sess.activity = None;
            sess.said = None;
        }
        "PreToolUse" => {
            sess.state = "working".into();
            answered(sess);
            sess.last_tool = tool_pending(v);
            sess.activity = s(v, "tool_name").map(|t| activity(&t, v.get("tool_input")));
        }
        "PostToolUse" | "PostToolUseFailure" | "PreCompact" | "PostCompact" => {
            sess.state = "working".into();
            answered(sess);
        }
        "SubagentStart" => {
            sess.state = "working".into();
            answered(sess);
            // It's running, so the request to start it was allowed.
            sess.pending.retain(|p| !matches!(p.tool.as_str(), "Agent" | "Task"));
        }
        "SubagentStop" => answered(sess),
        "PermissionRequest" => {
            // One we no longer hold has been answered in Claude Code if the same agent asks again.
            sess.pending.retain(|p| p.agent != agent || p.approval_id.is_some());
            sess.pending.extend(tool_pending(v).or_else(|| sess.last_tool.clone()));
            sess.state = "waiting".into();
        }
        "Notification" => match s(v, "notification_type").as_deref() {
            Some("permission_prompt") => {
                sess.state = "waiting".into();
                if sess.pending.is_empty() {
                    sess.pending.extend(sess.last_tool.clone());
                }
            }
            Some("elicitation_dialog") | Some("agent_needs_input") => {
                sess.state = "waiting".into();
                let text = s(v, "message").unwrap_or_else(|| "Claude has a question for you".into());
                if !sess.pending.iter().any(|p| p.tool == "Question") {
                    sess.pending.push(Pending { agent, ..Pending::new("Question", text) });
                }
            }
            Some("idle_prompt") => {
                if sess.state != "done" {
                    sess.state = "idle".into();
                }
                answered(sess);
            }
            _ => return false,
        },
        "Stop" => {
            sess.state = "done".into();
            answered(sess);
            sess.activity = None;
            sess.said = s(v, "last_assistant_message").and_then(|m| first_line(&m));
        }
        "StopFailure" => {
            sess.state = "error".into();
            answered(sess);
            sess.activity = None;
            sess.said = s(v, "last_assistant_message").and_then(|m| first_line(&m));
        }
        "SessionEnd" => {
            sess.state = "sleeping".into();
            sess.pending.clear();
        }
        _ => return false,
    }
    if !sess.pending.is_empty() {
        sess.state = "waiting".into();
    }
    true
}

/// Apply one transcript (.jsonl) line: model, context size and tokens written.
pub fn apply_transcript_line(sess: &mut Session, line: &str) {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return };
    if sess.project.is_empty() {
        if let Some(cwd) = s(&v, "cwd") {
            sess.project = project_name(&cwd);
        }
    }
    if v.get("isSidechain").and_then(|b| b.as_bool()) == Some(true) {
        return; // a subagent's messages don't use the main context window
    }
    if s(&v, "type").as_deref() != Some("assistant") {
        return;
    }
    let Some(msg) = v.get("message") else { return };
    if let Some(model) = s(msg, "model") {
        if model != "<synthetic>" {
            // The transcript doesn't say how big the context window is, so we don't guess here.
            // Claude Code reports it through the status line; live.rs remembers it per model.
            sess.model = Some(pretty_model(&model));
        }
    }
    let Some(u) = msg.get("usage") else { return };
    let n = |k: &str| u.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
    let ctx = n("input_tokens") + n("cache_creation_input_tokens") + n("cache_read_input_tokens");
    if ctx > 0 && !sess.exact {
        sess.context_used = Some(ctx);
    }
    let id = s(msg, "id").unwrap_or_else(|| format!("line-{}", sess.outputs.len()));
    let out = n("output_tokens");
    let e = sess.outputs.entry(id).or_insert(0);
    *e = (*e).max(out);
    // "Written" always comes from the transcript: the status line has no reliable running total.
    sess.written = sess.outputs.values().sum();
}

/// The window size Claude Code is really measuring against.
/// `context_window_size` can be the model's maximum (e.g. 1M) while `used_percentage` is measured
/// against a smaller working window (e.g. 400k, which `/context` shows). So pick the standard window
/// size that best explains the percentage for the tokens actually used.
pub fn effective_window(used: Option<u64>, pct: Option<f64>, reported: Option<u64>) -> Option<u64> {
    let (u, p) = (used.filter(|u| *u > 0)?, pct.filter(|p| *p > 0.0)?);
    let mut candidates = vec![128_000u64, 200_000, 256_000, 400_000, 500_000, 1_000_000, 2_000_000];
    candidates.extend(reported);
    candidates
        .into_iter()
        .min_by(|a, b| {
            let err = |w: u64| ((u as f64 / w as f64 * 100.0) - p).abs();
            err(*a).total_cmp(&err(*b))
        })
}

/// Apply the status-line JSON (exact numbers + plan usage). Returns the account usage, if present.
pub fn apply_statusline(sess: &mut Session, v: &Value) -> Option<Usage> {
    if let Some(m) = v.get("model") {
        if let Some(id) = s(m, "id") {
            sess.model = Some(pretty_model(&id));
        } else if let Some(d) = s(m, "display_name") {
            sess.model = Some(d);
        }
    }
    if let Some(e) = effort_of(v) {
        sess.effort = Some(e);
    }
    if let Some(cw) = v.get("context_window") {
        sess.exact = true;
        let reported_max = cw.get("context_window_size").and_then(|x| x.as_u64());
        let pct = cw.get("used_percentage").and_then(|x| x.as_f64());
        let used = cw.get("current_usage").map(|cu| {
            let n = |k: &str| cu.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
            n("input_tokens") + n("cache_creation_input_tokens") + n("cache_read_input_tokens")
        });
        sess.context_max = effective_window(used, pct, reported_max).or(reported_max);
        match (used, pct, sess.context_max) {
            (Some(u), _, _) if u > 0 => sess.context_used = Some(u),
            (_, Some(p), Some(max)) => sess.context_used = Some((p / 100.0 * max as f64).round() as u64),
            _ => {}
        }
        if pct.is_some() {
            sess.context_pct = pct;
        }
    }
    if let Some(c) = v.pointer("/cost/total_cost_usd").and_then(|x| x.as_f64()) {
        sess.cost_usd = Some(c);
    }
    if let Some(cwd) = s(v, "cwd") {
        sess.project = project_name(&cwd);
    }
    let rl = v.get("rate_limits")?;
    let f = |p: &str| rl.pointer(p).and_then(|x| x.as_f64());
    let i = |p: &str| rl.pointer(p).and_then(|x| x.as_i64());
    let usage = Usage {
        five_hour_used: f("/five_hour/used_percentage"),
        five_hour_resets: i("/five_hour/resets_at"),
        seven_day_used: f("/seven_day/used_percentage"),
        seven_day_resets: i("/seven_day/resets_at"),
        ..Usage::default()
    };
    (usage.five_hour_used.is_some() || usage.seven_day_used.is_some()).then_some(usage)
}

/// One short line for Claude Code's own status bar (printed by `scuttle --statusline`).
pub fn statusline_text(v: &Value) -> String {
    let model = v.pointer("/model/display_name").and_then(|x| x.as_str()).unwrap_or("Claude");
    let mut out = format!("🦀 {model}");
    if let Some(p) = v.pointer("/context_window/used_percentage").and_then(|x| x.as_f64()) {
        out.push_str(&format!(" · ctx {p:.0}%"));
    }
    if let Some(p) = v.pointer("/rate_limits/five_hour/used_percentage").and_then(|x| x.as_f64()) {
        out.push_str(&format!(" · 5h {:.0}% left", (100.0 - p).max(0.0)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pretty_model_names() {
        assert_eq!(pretty_model("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(pretty_model("claude-sonnet-4-5-20250929"), "Sonnet 4.5");
        assert_eq!(pretty_model("claude-haiku-5-5[1m]"), "Haiku 5.5");
        assert_eq!(pretty_model("claude-fable-5-2"), "Fable 5.2");
    }

    #[test]
    fn hook_flow_changes_state() {
        let mut s = Session::new("a");
        let ev = |name: &str| json!({ "hook_event_name": name, "cwd": "C:\\Users\\shiva\\Documents\\scuttle", "effort": { "level": "medium" } });
        apply_hook(&mut s, &ev("UserPromptSubmit"), 1);
        assert_eq!(s.state, "thinking");
        assert_eq!(s.project, "scuttle");
        assert_eq!(s.effort.as_deref(), Some("medium"));

        let pre = json!({ "hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": { "command": "npm test" } });
        apply_hook(&mut s, &pre, 2);
        assert_eq!(s.state, "working");

        let perm = json!({ "hook_event_name": "Notification", "notification_type": "permission_prompt", "message": "Claude needs your permission" });
        apply_hook(&mut s, &perm, 3);
        assert_eq!(s.state, "waiting");
        assert_eq!(s.pending, [Pending::new("Bash", "npm test")]);
        assert_eq!(s.activity.as_deref(), Some("Running npm test"));

        apply_hook(&mut s, &json!({ "hook_event_name": "PostToolUse" }), 4);
        assert!(s.pending.is_empty());
        apply_hook(&mut s, &json!({ "hook_event_name": "Stop" }), 5);
        assert_eq!(s.state, "done");
        apply_hook(&mut s, &json!({ "hook_event_name": "StopFailure" }), 6);
        assert_eq!(s.state, "error");
        assert!(!apply_hook(&mut s, &json!({ "hook_event_name": "FileChanged" }), 7));
    }

    #[test]
    fn permission_request_carries_tool() {
        let mut s = Session::new("a");
        let v = json!({ "hook_event_name": "PermissionRequest", "tool_name": "Write", "tool_input": { "file_path": "C:/x/hello.txt", "content": "hi" } });
        apply_hook(&mut s, &v, 1);
        assert_eq!(s.state, "waiting");
        assert_eq!(s.pending[0].detail, "C:/x/hello.txt");
    }

    #[test]
    fn statusline_numbers_win_over_transcript() {
        let mut s = Session::new("a");
        apply_statusline(&mut s, &json!({ "context_window": { "context_window_size": 400000, "used_percentage": 11,
            "total_output_tokens": 1200 } }));
        assert_eq!(s.context_used, Some(44_000), "no token count given → derived from the percentage");
        // A later transcript line (with a "[1m]" model id) must not overwrite Claude Code's own numbers
        let line = json!({ "type": "assistant", "message": { "id": "m9", "model": "claude-sonnet-5-5[1m]",
            "usage": { "input_tokens": 43000, "output_tokens": 50 } } }).to_string();
        apply_transcript_line(&mut s, &line);
        assert_eq!(s.context_max, Some(400_000));
        assert_eq!(s.written, 50, "written is counted from the transcript");
        assert_eq!(s.model.as_deref(), Some("Sonnet 5.5"));
    }

    #[test]
    fn model_max_vs_working_window() {
        // What Pratibha's screenshot showed: Claude Code reports a 1M model maximum, but 11% is
        // measured against the 400k working window (45.6k / 400k), as /context shows.
        let mut s = Session::new("a");
        apply_statusline(&mut s, &json!({ "context_window": { "context_window_size": 1000000, "used_percentage": 11,
            "current_usage": { "input_tokens": 600, "cache_creation_input_tokens": 1000, "cache_read_input_tokens": 44000 } } }));
        assert_eq!(s.context_used, Some(45_600));
        assert_eq!(s.context_max, Some(400_000));
        // A genuinely 1M window still reads as 1M
        apply_statusline(&mut s, &json!({ "context_window": { "context_window_size": 1000000, "used_percentage": 5,
            "current_usage": { "input_tokens": 50000 } } }));
        assert_eq!(s.context_max, Some(1_000_000));
    }

    #[test]
    fn questions_are_not_permissions() {
        let mut s = Session::new("a");
        let v = json!({ "hook_event_name": "PermissionRequest", "tool_name": "AskUserQuestion",
            "tool_input": { "questions": [ { "question": "Can I access a folder outside the project?", "options": [] } ] } });
        apply_hook(&mut s, &v, 1);
        assert_eq!(s.state, "waiting");
        assert_eq!(s.pending, [Pending::new("Question", "Can I access a folder outside the project?")]);
    }

    #[test]
    fn permission_details_hide_nothing() {
        let long = format!("echo start\n{}\nrm -rf /", "x".repeat(5000));
        assert_eq!(tool_detail("Bash", Some(&json!({ "command": long, "description": "Say hi" }))), long);
        // A tool we don't know: its whole input, not just a field with a familiar name
        let d = tool_detail("mcp__db__run", Some(&json!({ "query": "select 1", "database": "production" })));
        assert!(d.contains("select 1") && d.contains("production"));
        // Characters that would hide or reorder part of the command are spelled out
        let d = tool_detail("Bash", Some(&json!({ "command": "ls \u{202E}cod\u{200B}\r\u{1b}[2K" })));
        assert_eq!(d, "ls <U+202E>cod<U+200B><U+000D><U+001B>[2K");
    }

    #[test]
    fn agents_wait_independently() {
        let mut s = Session::new("a");
        let ask = |agent: &str, cmd: &str| json!({ "hook_event_name": "PermissionRequest", "agent_id": agent,
            "tool_name": "Bash", "tool_input": { "command": cmd } });
        apply_hook(&mut s, &ask("one", "npm test"), 1);
        s.pending[0].approval_id = Some("held".into());
        apply_hook(&mut s, &ask("two", "git push"), 2);
        assert_eq!(s.pending.len(), 2);
        // The main conversation carrying on doesn't answer for them
        apply_hook(&mut s, &json!({ "hook_event_name": "PostToolUse" }), 3);
        assert_eq!((s.pending.len(), s.state.as_str()), (2, "waiting"));
        apply_hook(&mut s, &json!({ "hook_event_name": "PostToolUse", "agent_id": "one" }), 4);
        assert_eq!(s.pending[0].detail, "git push");
        assert_eq!(s.state, "waiting");
        apply_hook(&mut s, &json!({ "hook_event_name": "SubagentStop", "agent_id": "two" }), 5);
        assert!(s.pending.is_empty());
        // Interrupted agents never report back; the next prompt clears them
        apply_hook(&mut s, &ask("three", "ls"), 6);
        apply_hook(&mut s, &json!({ "hook_event_name": "UserPromptSubmit" }), 7);
        assert_eq!((s.pending.len(), s.state.as_str()), (0, "thinking"));
    }

    #[test]
    fn plain_words() {
        assert_eq!(activity("Edit", Some(&json!({ "file_path": "C:\\x\\App.tsx" }))), "Editing App.tsx");
        assert_eq!(activity("Bash", Some(&json!({ "command": "npm run build &&\n  npm test" }))), "Running npm run build && npm test");
        assert_eq!(activity("mcp__x__y", None), "Using mcp__x__y");
        assert_eq!(first_line("\n---\n## **Fixed** the `login` page\n\nDetails").as_deref(), Some("Fixed the login page"));
        assert_eq!(first_line(" \n"), None);
    }

    #[test]
    fn transcript_counts_tokens_once_per_message() {
        let mut s = Session::new("a");
        let line = |id: &str, out: u64, input: u64| {
            json!({ "type": "assistant", "cwd": "/home/p/proj", "message": { "id": id, "model": "claude-opus-5-5",
                "usage": { "input_tokens": input, "cache_creation_input_tokens": 1000, "cache_read_input_tokens": 50000, "output_tokens": out } } })
            .to_string()
        };
        apply_transcript_line(&mut s, &line("m1", 100, 10));
        apply_transcript_line(&mut s, &line("m1", 100, 10)); // same message logged twice
        apply_transcript_line(&mut s, &line("m2", 250, 20));
        apply_transcript_line(&mut s, "not json");
        apply_transcript_line(&mut s, &json!({ "type": "user", "message": {} }).to_string());
        assert_eq!(s.written, 350);
        assert_eq!(s.context_used, Some(51020));
        assert_eq!(s.context_max, None, "window size is never guessed");
        assert_eq!(s.model.as_deref(), Some("Opus 5.5"));
        assert_eq!(s.project, "proj");
    }

    #[test]
    fn statusline_gives_usage() {
        let mut s = Session::new("a");
        let v = json!({
            "model": { "id": "claude-opus-5-5", "display_name": "Opus" },
            "effort": { "level": "high" },
            "context_window": { "context_window_size": 200000, "used_percentage": 8,
                "current_usage": { "input_tokens": 8500, "output_tokens": 1200, "cache_creation_input_tokens": 5000, "cache_read_input_tokens": 2000 } },
            "cost": { "total_cost_usd": 0.5 },
            "rate_limits": { "five_hour": { "used_percentage": 23.5, "resets_at": 1738425600 } }
        });
        let u = apply_statusline(&mut s, &v).unwrap();
        assert_eq!(u.five_hour_used, Some(23.5));
        assert_eq!(u.seven_day_used, None);
        assert_eq!(s.context_max, Some(200_000));
        assert_eq!(s.effort.as_deref(), Some("high"));
        assert_eq!(statusline_text(&v), "🦀 Opus · ctx 8% · 5h 76% left");
        assert_eq!(s.context_pct, Some(8.0));
        assert_eq!(s.context_used, Some(15_500), "exact token count from Claude Code");
        // No rate_limits (e.g. API key users) → no usage
        assert!(apply_statusline(&mut s, &json!({ "model": { "display_name": "Opus" } })).is_none());
    }
}
