//! Live Claude Code data: a tiny local HTTP server for hooks + status line, and a poller that
//! tails session transcripts in `%USERPROFILE%\.claude\projects`.

use crate::claude::{self, Session, Usage};
use crate::connect;
use crate::forecast::{Forecast, History, FIVE_HOUR, SEVEN_DAY};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};

const MAX_BODY: usize = 1024 * 1024;
/// Sessions with no activity for this long are dropped.
const FORGET_MS: u64 = 30 * 60 * 1000;
/// Idle this long → the mascot falls asleep.
const SLEEP_MS: u64 = 10 * 60 * 1000;
/// Without hooks, a transcript written within this window counts as "working".
const ACTIVE_MS: u64 = 4000;
/// A busy Claude Code session outranks the desktop app if it was heard from this recently.
const CODE_FIRST_MS: u64 = 2 * 60 * 1000;
/// How long Scuttle holds a permission request for you before letting Claude Code ask instead.
pub const APPROVAL_HOLD: Duration = Duration::from_secs(30);

/// Limits on the "up next" list. Claude Code stops accepting hand-overs after 8 in a row.
const MAX_QUEUED: usize = 5;
const MAX_TASK_CHARS: usize = 4000;
/// Longer requests are left to Claude Code: nobody can judge that much on a small card.
const MAX_DETAIL_CHARS: usize = 20_000;
/// A lined-up task keeps an otherwise forgotten session around for this long.
const FORGET_QUEUED_MS: u64 = 24 * 60 * 60 * 1000;
/// How often the forecast is refreshed on the card while nothing else changes.
const FORECAST_EVERY_MS: u64 = 30_000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Decision {
    Allow,
    Deny,
    /// Let Claude Code show its own prompt.
    Ask,
}

/// The JSON reply Claude Code expects from a PermissionRequest hook.
pub fn decision_json(d: Decision) -> String {
    match d {
        Decision::Allow => r#"{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}"#.into(),
        Decision::Deny => r#"{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"deny","message":"The user denied this from Scuttle (taskbar HUD)."}}}"#.into(),
        Decision::Ask => "{}".into(),
    }
}

/// The reply to a Stop hook that gives Claude its next task instead of letting it stop.
pub fn next_task_json(task: &str) -> String {
    serde_json::json!({
        "decision": "block",
        "reason": format!("The user lined up this next task in Scuttle while you were working. Start on it now:\n\n{task}"),
    })
    .to_string()
}

#[derive(Default)]
pub struct LiveInner {
    pub sessions: HashMap<String, Session>,
    pub usage: Option<Usage>,
    pub connected: bool,
    pub server_ok: bool,
    pub server_error: Option<String>,
    /// Permission requests being held: approval id → (session id, reply channel).
    pub approvals: HashMap<String, (String, Sender<Decision>)>,
    /// Claude Code has run our status line at least once (it does in a terminal, not in the desktop app).
    pub statusline_seen: bool,
    /// Context window size per model, as last reported by Claude Code.
    pub known_max: HashMap<String, u64>,
    five_hour: History,
    seven_day: History,
    forecast_pushed_ms: u64,
    next_id: u64,
}

impl LiveInner {
    fn set_usage(&mut self, u: Usage, now: u64) {
        let now_s = (now / 1000) as i64;
        self.five_hour.record(&FIVE_HOUR, now_s, u.five_hour_used, u.five_hour_resets);
        self.seven_day.record(&SEVEN_DAY, now_s, u.seven_day_used, u.seven_day_resets);
        self.usage = Some(Usage { as_of_ms: now, ..u });
    }
}

/// What Scuttle remembers between restarts (in %APPDATA%\Scuttle\live-cache.json).
#[derive(Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Cache {
    usage: Option<Usage>,
    statusline_seen: bool,
    known_max: HashMap<String, u64>,
    five_hour: History,
    seven_day: History,
}

pub struct Live {
    pub inner: Mutex<LiveInner>,
    pub claude_dir: PathBuf,
    /// Where to remember usage etc. between restarts. `None` in tests.
    pub cache_path: Option<PathBuf>,
}

impl Live {
    pub fn new(claude_dir: PathBuf, cache_path: Option<PathBuf>) -> Self {
        let mut inner = LiveInner::default();
        if let Some(c) = cache_path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str::<Cache>(&t).ok())
        {
            inner.usage = c.usage;
            inner.statusline_seen = c.statusline_seen;
            inner.known_max = c.known_max;
            inner.five_hour = c.five_hour;
            inner.seven_day = c.seven_day;
        }
        Live { inner: Mutex::new(inner), claude_dir, cache_path }
    }

    fn save_cache(&self, inner: &LiveInner) {
        let Some(path) = &self.cache_path else { return };
        let c = Cache {
            usage: inner.usage.clone(),
            statusline_seen: inner.statusline_seen,
            known_max: inner.known_max.clone(),
            five_hour: inner.five_hour.clone(),
            seven_day: inner.seven_day.clone(),
        };
        if let Ok(text) = serde_json::to_string_pretty(&c) {
            let _ = std::fs::write(path, text);
        }
    }
}

/// Fill in a session's context window size from what Claude Code told us earlier for this model.
fn fill_max(known: &HashMap<String, u64>, s: &mut Session) {
    if s.context_max.is_none() {
        if let Some(max) = s.model.as_ref().and_then(|m| known.get(m)) {
            s.context_max = Some(*max);
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LiveDto {
    pub connected: bool,
    pub server_ok: bool,
    pub server_error: Option<String>,
    pub claude_found: bool,
    /// The one the crab acts out.
    pub session: Option<Session>,
    /// All of them, in the order they turned up.
    pub sessions: Vec<Session>,
    pub usage: Option<Usage>,
    pub five_hour_forecast: Option<Forecast>,
    pub seven_day_forecast: Option<Forecast>,
    pub statusline_seen: bool,
}

/// What the server needs from the app. `AppHandle` in the real app; a stub in tests.
pub trait Ctx: Clone + Send + 'static {
    fn live(&self) -> &Live;
    /// Push the latest state to the UI.
    fn push(&self);
    /// Whether Allow/Deny from Scuttle is turned on.
    fn approvals_on(&self) -> bool;
    /// How long to hold a permission request before letting Claude Code ask.
    fn hold(&self) -> Duration {
        APPROVAL_HOLD
    }
}

impl Ctx for AppHandle {
    fn live(&self) -> &Live {
        self.state::<Live>().inner()
    }
    fn push(&self) {
        emit(self);
    }
    fn approvals_on(&self) -> bool {
        self.state::<crate::AppState>().inner.lock().unwrap().cfg.approvals
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn mtime_ms(p: &Path) -> Option<u64> {
    let m = std::fs::metadata(p).ok()?.modified().ok()?;
    Some(m.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64)
}

/// The session the HUD should show: anything needing attention first, then the most recent.
/// The desktop app only gets its turn when Claude Code isn't busy, since it has less to show.
fn pick(inner: &LiveInner) -> Option<&Session> {
    let urgent = |s: &&Session| s.state == "waiting" || s.state == "error";
    inner
        .sessions
        .values()
        .filter(urgent)
        .max_by_key(|s| s.updated_ms)
        .or_else(|| {
            let recent = now_ms().saturating_sub(CODE_FIRST_MS);
            let busy = |s: &&Session| {
                !s.app && s.updated_ms > recent && (s.state == "thinking" || s.state == "working")
            };
            inner.sessions.values().filter(busy).max_by_key(|s| s.updated_ms)
        })
        .or_else(|| inner.sessions.values().max_by_key(|s| s.updated_ms))
}

impl Live {
    pub fn set_usage(&self, u: Usage, now: u64) {
        let mut inner = self.inner.lock().unwrap();
        inner.set_usage(u, now);
        self.save_cache(&inner);
    }

    /// Claude is in use, and the limits we have are missing or old.
    pub fn wants_usage(&self, now: u64, fresh_ms: u64, in_use_ms: u64) -> bool {
        let inner = self.inner.lock().unwrap();
        let age = |ms: u64| now.saturating_sub(ms);
        inner.sessions.values().any(|s| s.state != "sleeping" && age(s.updated_ms) < in_use_ms)
            && inner.usage.as_ref().is_none_or(|u| age(u.as_of_ms) >= fresh_ms)
    }

    pub fn dto(&self) -> LiveDto {
        let inner = self.inner.lock().unwrap();
        let now_s = (now_ms() / 1000) as i64;
        let mut sessions: Vec<Session> = inner.sessions.values().cloned().collect();
        sessions.sort_by_key(|s| s.order);
        LiveDto {
            five_hour_forecast: inner.five_hour.forecast(&FIVE_HOUR, now_s),
            seven_day_forecast: inner.seven_day.forecast(&SEVEN_DAY, now_s),
            connected: inner.connected,
            server_ok: inner.server_ok,
            server_error: inner.server_error.clone(),
            claude_found: self.claude_dir.join("projects").exists(),
            session: pick(&inner).cloned(),
            sessions,
            usage: inner.usage.clone(),
            statusline_seen: inner.statusline_seen,
        }
    }
}

/// Answer a held permission request. Returns false if it already timed out or was answered.
pub fn decide(live: &Live, id: &str, d: Decision) -> bool {
    let tx = live.inner.lock().unwrap().approvals.remove(id);
    match tx {
        Some((_, tx)) => tx.send(d).is_ok(),
        None => false,
    }
}

/// Line up a task for when Claude finishes. Returns false if there's no such session or no
/// room, or if it's a regular chat in the desktop app, which we have no way to send anything to.
pub fn queue_task(live: &Live, session: &str, task: &str) -> bool {
    let task = task.trim();
    let mut inner = live.inner.lock().unwrap();
    let Some(s) = inner.sessions.get_mut(session) else { return false };
    if s.app || task.is_empty() || task.chars().count() > MAX_TASK_CHARS || s.queued.len() >= MAX_QUEUED {
        return false;
    }
    s.queued.push(task.into());
    true
}

/// Take a task off the list. It must still be the one the user saw at that place, because
/// Claude may have picked up the first task in the meantime.
pub fn unqueue_task(live: &Live, session: &str, index: usize, task: &str) -> bool {
    let mut inner = live.inner.lock().unwrap();
    let Some(s) = inner.sessions.get_mut(session) else { return false };
    if s.queued.get(index).map(String::as_str) != Some(task) {
        return false;
    }
    s.queued.remove(index);
    true
}

pub fn emit(app: &AppHandle) {
    let dto = app.state::<Live>().dto();
    let _ = Emitter::emit(app, "live", dto);
}

// ─────────────────────────────── Hook server ───────────────────────────────

/// Process one request from Claude Code and return the JSON reply.
/// Permission requests may block here (on this request's own thread) until the user decides.
fn handle<C: Ctx>(ctx: &C, path: &str, body: &str) -> String {
    let Ok(v) = serde_json::from_str::<Value>(body) else { return "{}".into() };
    let approvals_on = ctx.approvals_on();
    let live = ctx.live();
    let mut inner = live.inner.lock().unwrap();
    let id = v.get("session_id").and_then(|x| x.as_str()).unwrap_or("unknown").to_string();
    let event = v.get("hook_event_name").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let now = now_ms();
    let mut next_task = None;
    match path {
        "/scuttle/hook" => {
            let sess = inner.sessions.entry(id.clone()).or_insert_with(|| Session::new(&id));
            claude::apply_hook(sess, &v, now);
            if event == "Stop" && !sess.queued.is_empty() && !claude::waiting_on_agents(&v) {
                next_task = Some(sess.queued.remove(0));
                sess.state = "thinking".into();
            }
            if sess.state == "sleeping" {
                sess.queued.clear();
                // Session ended: forget it shortly (keep it one cycle so the crab can doze off).
                sess.updated_ms = now.saturating_sub(FORGET_MS - 5000);
            }
            // Release held requests that this event shows were answered in Claude Code.
            // Dropping the sender does it.
            let open: Vec<String> = sess.pending.iter().filter_map(|p| p.approval_id.clone()).collect();
            inner.approvals.retain(|aid, (sid, _)| sid != &id || open.contains(aid));
        }
        "/scuttle/statusline" => {
            inner.statusline_seen = true;
            let sess = inner.sessions.entry(id.clone()).or_insert_with(|| Session::new(&id));
            if let Some(p) = v.get("transcript_path").and_then(|x| x.as_str()) {
                if sess.transcript_path.is_none() {
                    sess.transcript_path = Some(p.into());
                }
            }
            let usage = claude::apply_statusline(sess, &v);
            let model_max = sess.model.clone().zip(sess.context_max);
            if let Some(u) = usage {
                inner.set_usage(u, now);
            }
            if let Some((m, max)) = model_max {
                inner.known_max.insert(m, max);
            }
            live.save_cache(&inner);
        }
        _ => return "{}".into(),
    }

    // Give new requests an id of their own.
    let mut next_id = inner.next_id;
    if let Some(s) = inner.sessions.get_mut(&id) {
        for p in s.pending.iter_mut().filter(|p| p.id.is_empty()) {
            next_id += 1;
            p.id = format!("{now}-{next_id}");
        }
    }
    inner.next_id = next_id;

    // Hold permission requests so the user can answer from the card.
    // Never for questions: those need a real answer, which only Claude Code can collect.
    let is_question = v
        .get("tool_name")
        .and_then(|t| t.as_str())
        .map(claude::is_question_tool)
        .unwrap_or(false);
    let mut wait = None;
    if event == "PermissionRequest" && approvals_on && !is_question {
        let (tx, rx) = channel();
        let newest = inner.sessions.get_mut(&id).and_then(|s| s.pending.last_mut());
        if let Some(p) = newest.filter(|p| p.detail.chars().count() <= MAX_DETAIL_CHARS) {
            let approval_id = p.id.clone();
            p.approval_id = Some(approval_id.clone());
            p.expires_ms = Some(now + ctx.hold().as_millis() as u64);
            inner.approvals.insert(approval_id.clone(), (id.clone(), tx));
            wait = Some((approval_id, rx));
        }
    }
    drop(inner);
    ctx.push();

    if let Some(task) = next_task {
        return next_task_json(&task);
    }
    let Some((approval_id, rx)) = wait else { return "{}".into() };
    let decision = match rx.recv_timeout(ctx.hold()) {
        Ok(d) => d,
        Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => Decision::Ask,
    };

    // Clean up: the card stops offering buttons for this request.
    {
        let mut inner = live.inner.lock().unwrap();
        inner.approvals.remove(&approval_id);
        if let Some(s) = inner.sessions.get_mut(&id) {
            if let Some(i) = s.pending.iter().position(|p| p.approval_id.as_ref() == Some(&approval_id)) {
                if decision == Decision::Ask {
                    // Claude Code is now asking in its own window; keep showing what it's about.
                    s.pending[i].approval_id = None;
                    s.pending[i].expires_ms = None;
                } else {
                    s.pending.remove(i);
                    if s.pending.is_empty() {
                        s.state = if decision == Decision::Allow { "working" } else { "thinking" }.into();
                    }
                }
            }
        }
    }
    ctx.push();
    decision_json(decision)
}

pub fn start_server(app: AppHandle) {
    let addr = format!("127.0.0.1:{}", connect::PORT);
    match tiny_http::Server::http(&addr) {
        Ok(server) => {
            app.state::<Live>().inner.lock().unwrap().server_ok = true;
            std::thread::spawn(move || serve(server, app));
        }
        Err(e) => {
            let live = app.state::<Live>();
            let mut inner = live.inner.lock().unwrap();
            inner.server_ok = false;
            inner.server_error = Some(format!(
                "Port {} is busy ({e}). Is another copy of Scuttle running?",
                connect::PORT
            ));
        }
    }
}

/// Answer requests forever. Each request gets its own thread, so a held permission request
/// never blocks other events.
pub fn serve<C: Ctx>(server: tiny_http::Server, ctx: C) {
    for mut req in server.incoming_requests() {
        // Browsers send an Origin header; Claude Code doesn't. Refuse web pages poking at us.
        let from_browser = req.headers().iter().any(|h| h.field.equiv("Origin"));
        let ok_method = *req.method() == tiny_http::Method::Post;
        let path = req.url().split('?').next().unwrap_or("").to_string();
        if from_browser || !ok_method || !path.starts_with("/scuttle/") {
            let _ = req.respond(tiny_http::Response::empty(403));
            continue;
        }
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut body = String::new();
            let _ = req.as_reader().take(MAX_BODY as u64).read_to_string(&mut body);
            let reply = handle(&ctx, &path, &body);
            let header =
                tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).unwrap();
            let _ = req.respond(tiny_http::Response::from_string(reply).with_header(header));
        });
    }
}

// ─────────────────────────────── Transcript poller ───────────────────────────────

/// Read whole new lines appended since `offset`.
fn read_new(path: &Path, offset: u64) -> Option<(String, u64)> {
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let start = if len < offset { 0 } else { offset }; // file was rewritten
    if len == start {
        return None;
    }
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::with_capacity((len - start) as usize);
    f.take(len - start).read_to_end(&mut buf).ok()?;
    let end = buf.iter().rposition(|b| *b == b'\n')? + 1; // leave a half-written line for next time
    let text = String::from_utf8_lossy(&buf[..end]).into_owned();
    Some((text, start + end as u64))
}

/// Newest transcript modified in the last few minutes (finds sessions even before "Connect").
fn newest_transcript(projects: &Path) -> Option<(PathBuf, u64)> {
    let cutoff = now_ms().saturating_sub(5 * 60 * 1000);
    let mut best: Option<(PathBuf, u64)> = None;
    for dir in std::fs::read_dir(projects).ok()?.flatten() {
        let Ok(files) = std::fs::read_dir(dir.path()) else { continue };
        for f in files.flatten() {
            let p = f.path();
            if p.extension().map(|e| e != "jsonl").unwrap_or(true) {
                continue;
            }
            if let Some(m) = mtime_ms(&p) {
                if m >= cutoff && best.as_ref().map(|(_, b)| m > *b).unwrap_or(true) {
                    best = Some((p, m));
                }
            }
        }
    }
    best
}

/// `look_around`: also look for new sessions and re-read Claude Code's settings. That touches every
/// transcript there is, so it happens less often than following the ones we know.
fn poll_once(app: &AppHandle, look_around: bool) {
    let live = app.state::<Live>();
    let projects = live.claude_dir.join("projects");
    let found = if look_around { newest_transcript(&projects) } else { None };
    let connected = look_around
        .then(|| connect::is_connected_file(&connect::settings_path(live.claude_dir.parent().unwrap_or(Path::new(".")))));
    let now = now_ms();

    let mut inner = live.inner.lock().unwrap();
    let connected = connected.unwrap_or(inner.connected);
    let mut changed = inner.connected != connected;
    inner.connected = connected;

    // Discover a session from its transcript (useful before hooks are connected).
    if let Some((path, _)) = &found {
        let id = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let known = inner.sessions.values().any(|s| s.transcript_path.as_deref().map(Path::new) == Some(path.as_path()));
        if !known && !inner.sessions.contains_key(&id) {
            let mut s = Session::new(&id);
            s.transcript_path = Some(path.to_string_lossy().into());
            s.updated_ms = now;
            inner.sessions.insert(id, s);
            changed = true;
        }
    }

    let known = inner.known_max.clone();
    for s in inner.sessions.values_mut() {
        if let Some(p) = s.transcript_path.clone() {
            let path = PathBuf::from(&p);
            if let Some((text, next)) = read_new(&path, s.offset) {
                let before = (s.written, s.context_used, s.model.clone());
                text.lines().for_each(|l| claude::apply_transcript_line(s, l));
                s.offset = next;
                if before != (s.written, s.context_used, s.model.clone()) {
                    changed = true;
                }
            }
            let before_max = s.context_max;
            fill_max(&known, s);
            if s.context_max != before_max {
                changed = true;
            }
            // Without hooks we can only guess: recently written → working, else idle.
            if !s.hooked {
                let m = mtime_ms(&path).unwrap_or(0);
                let guess = if now.saturating_sub(m) < ACTIVE_MS { "working" } else { "idle" };
                if s.state != guess {
                    s.state = guess.into();
                    changed = true;
                }
                s.updated_ms = s.updated_ms.max(m);
            }
        }
        // Celebrations and errors don't last forever
        let age = now.saturating_sub(s.updated_ms);
        if (s.state == "done" && age > 4000) || (s.state == "error" && age > 60_000) {
            s.state = "idle".into();
            changed = true;
        }
        if s.state == "idle" && age > SLEEP_MS {
            s.state = "sleeping".into();
            changed = true;
        }
    }
    // Drop usage windows whose reset time has passed (the numbers are stale after a reset).
    if let Some(u) = inner.usage.as_mut() {
        let now_s = (now / 1000) as i64;
        if u.five_hour_resets.map(|r| r <= now_s).unwrap_or(false) {
            u.five_hour_used = None;
            u.five_hour_resets = None;
            changed = true;
        }
        if u.seven_day_resets.map(|r| r <= now_s).unwrap_or(false) {
            u.seven_day_used = None;
            u.seven_day_resets = None;
            changed = true;
        }
        if u.five_hour_used.is_none() && u.seven_day_used.is_none() {
            inner.usage = None;
        }
    }
    let before = inner.sessions.len();
    inner.sessions.retain(|_, s| {
        let keep = if s.queued.is_empty() { FORGET_MS } else { FORGET_QUEUED_MS };
        now.saturating_sub(s.updated_ms) < keep
    });
    changed |= inner.sessions.len() != before;
    // The forecast moves with the clock, even when no new numbers come in.
    if inner.usage.is_some() && now.saturating_sub(inner.forecast_pushed_ms) >= FORECAST_EVERY_MS {
        inner.forecast_pushed_ms = now;
        changed = true;
    }
    drop(inner);
    if changed {
        emit(app);
    }
}

pub fn start_poller(app: AppHandle) {
    std::thread::spawn(move || {
        for second in 0u64.. {
            poll_once(&app, second % 4 == 0);
            std::thread::sleep(Duration::from_millis(1000));
        }
    });
}

/// `scuttle.exe --statusline`: Claude Code runs this for its status bar. Forward the JSON to the
/// running Scuttle, then print a short line. Never blocks Claude Code for long.
pub fn statusline_main() {
    use std::io::Write;
    let mut input = String::new();
    let _ = std::io::stdin().take(MAX_BODY as u64).read_to_string(&mut input);
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], connect::PORT));
    if let Ok(mut s) = std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
        let _ = s.set_write_timeout(Some(Duration::from_millis(500)));
        let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
        let req = format!(
            "POST /scuttle/statusline HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            input.len(),
            input
        );
        let _ = s.write_all(req.as_bytes());
        let mut sink = [0u8; 256];
        let _ = s.read(&mut sink);
    }
    let v: Value = serde_json::from_str(&input).unwrap_or(Value::Null);
    println!("{}", claude::statusline_text(&v));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Instant;

    #[test]
    fn decision_replies_match_claude_code_format() {
        let allow: Value = serde_json::from_str(&decision_json(Decision::Allow)).unwrap();
        assert_eq!(allow.pointer("/hookSpecificOutput/hookEventName").unwrap(), "PermissionRequest");
        assert_eq!(allow.pointer("/hookSpecificOutput/decision/behavior").unwrap(), "allow");
        let deny: Value = serde_json::from_str(&decision_json(Decision::Deny)).unwrap();
        assert_eq!(deny.pointer("/hookSpecificOutput/decision/behavior").unwrap(), "deny");
        // "Ask" = no decision, so Claude Code shows its normal prompt
        assert_eq!(decision_json(Decision::Ask), "{}");
    }

    // ── End-to-end: a real HTTP server, fed the JSON Claude Code sends ──

    #[derive(Clone)]
    struct TestCtx {
        live: Arc<Live>,
        pushes: Arc<AtomicUsize>,
        approvals: Arc<AtomicBool>,
    }
    impl Ctx for TestCtx {
        fn live(&self) -> &Live {
            &self.live
        }
        fn push(&self) {
            self.pushes.fetch_add(1, Ordering::SeqCst);
        }
        fn approvals_on(&self) -> bool {
            self.approvals.load(Ordering::SeqCst)
        }
        fn hold(&self) -> Duration {
            Duration::from_millis(400)
        }
    }

    fn start() -> (TestCtx, u16) {
        let ctx = TestCtx {
            live: Arc::new(Live::new(PathBuf::from("/nonexistent"), None)),
            pushes: Arc::new(AtomicUsize::new(0)),
            approvals: Arc::new(AtomicBool::new(true)),
        };
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        let c = ctx.clone();
        std::thread::spawn(move || serve(server, c));
        (ctx, port)
    }

    /// Send a raw HTTP request, like Claude Code's HTTP hook does. Returns (status, body).
    fn send(port: u16, method: &str, path: &str, body: &str, extra: &str) -> (u16, String) {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(
            s,
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        let status = out.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
        let body = out.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
        (status, body)
    }

    fn hook(port: u16, json: Value) -> String {
        let (status, body) = send(port, "POST", "/scuttle/hook", &json.to_string(), "");
        assert_eq!(status, 200);
        body
    }

    fn ev(name: &str) -> Value {
        serde_json::json!({ "session_id": "s1", "hook_event_name": name, "cwd": "C:\\Users\\shiva\\proj",
            "transcript_path": "/nonexistent/s1.jsonl", "effort": { "level": "medium" } })
    }

    fn perm(cmd: &str) -> Value {
        let mut v = ev("PermissionRequest");
        v["tool_name"] = "Bash".into();
        v["tool_input"] = serde_json::json!({ "command": cmd });
        v
    }

    fn state(ctx: &TestCtx) -> String {
        ctx.live.inner.lock().unwrap().sessions["s1"].state.clone()
    }

    /// Wait until the server is holding a permission request; return its id.
    fn held_id(ctx: &TestCtx) -> String {
        let t = Instant::now();
        loop {
            if let Some(id) = ctx.live.inner.lock().unwrap().approvals.keys().next().cloned() {
                return id;
            }
            assert!(t.elapsed() < Duration::from_secs(3), "request was never held");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn asks_for_usage_only_when_it_helps() {
        let live = Live::new(PathBuf::from("/nonexistent"), None);
        let now = 100_000_000;
        assert!(!live.wants_usage(now, 1000, 6000), "Claude isn't in use");
        let s = Session { updated_ms: now - 4000, ..Session::new("s1") };
        live.inner.lock().unwrap().sessions.insert("s1".into(), s);
        assert!(live.wants_usage(now, 1000, 6000));
        live.set_usage(Usage { five_hour_used: Some(3.0), ..Usage::default() }, now);
        assert_eq!(live.dto().usage.unwrap().as_of_ms, now);
        assert!(!live.wants_usage(now + 500, 1000, 6000), "just asked");
        assert!(live.wants_usage(now + 1000, 1000, 6000));
        assert!(!live.wants_usage(now + 2000, 1000, 6000), "Claude went quiet");
    }

    #[test]
    fn busy_claude_code_comes_before_the_desktop_app() {
        let live = Live::new(PathBuf::from("/nonexistent"), None);
        let now = now_ms();
        let add = |id: &str, app: bool, state: &str, updated_ms: u64| {
            let s = Session { app, state: state.into(), updated_ms, ..Session::new(id) };
            live.inner.lock().unwrap().sessions.insert(id.into(), s);
        };
        add("app", true, "thinking", now);
        add("code", false, "working", now - 5_000);
        assert_eq!(live.dto().session.unwrap().id, "code");
        add("code", false, "idle", now - 5_000);
        assert_eq!(live.dto().session.unwrap().id, "app");
        // Interrupted long ago and never said so
        add("code", false, "working", now - CODE_FIRST_MS - 1);
        assert_eq!(live.dto().session.unwrap().id, "app");
    }

    #[test]
    fn e2e_status_flow() {
        let (ctx, port) = start();
        assert_eq!(hook(port, ev("SessionStart")), "{}");
        assert_eq!(state(&ctx), "idle");
        hook(port, ev("UserPromptSubmit"));
        assert_eq!(state(&ctx), "thinking");
        let mut pre = ev("PreToolUse");
        pre["tool_name"] = "Bash".into();
        pre["tool_input"] = serde_json::json!({ "command": "ls" });
        hook(port, pre);
        assert_eq!(state(&ctx), "working");
        hook(port, ev("Stop"));
        assert_eq!(state(&ctx), "done");
        let s = ctx.live.inner.lock().unwrap().sessions["s1"].clone();
        assert_eq!(s.project, "proj");
        assert_eq!(s.effort.as_deref(), Some("medium"));
        assert!(ctx.pushes.load(Ordering::SeqCst) >= 4, "UI was told about each change");
    }

    #[test]
    fn e2e_allow_from_card() {
        let (ctx, port) = start();
        let h = std::thread::spawn(move || hook(port, perm("echo hello from scuttle")));
        let id = held_id(&ctx);
        {
            let inner = ctx.live.inner.lock().unwrap();
            let s = &inner.sessions["s1"];
            assert_eq!(s.state, "waiting");
            let p = s.pending.first().unwrap();
            assert_eq!((p.tool.as_str(), p.detail.as_str()), ("Bash", "echo hello from scuttle"));
            assert_eq!(p.approval_id.as_deref(), Some(id.as_str()));
            assert!(p.expires_ms.is_some());
        }
        assert!(decide(&ctx.live, &id, Decision::Allow));
        assert_eq!(h.join().unwrap(), decision_json(Decision::Allow));
        assert_eq!(state(&ctx), "working");
        assert!(ctx.live.inner.lock().unwrap().sessions["s1"].pending.is_empty());
        // Clicking again does nothing (already answered)
        assert!(!decide(&ctx.live, &id, Decision::Deny));
    }

    #[test]
    fn e2e_two_requests_are_answered_separately() {
        let (ctx, port) = start();
        let ask = move |agent: &str, cmd: &str| {
            let mut v = perm(cmd);
            v["agent_id"] = agent.into();
            std::thread::spawn(move || hook(port, v))
        };
        let one = ask("a1", "npm test");
        held_id(&ctx);
        let two = ask("a2", "rm -rf build");
        let t = Instant::now();
        while ctx.live.inner.lock().unwrap().approvals.len() < 2 {
            assert!(t.elapsed() < Duration::from_millis(300), "the second replaced the first");
            std::thread::sleep(Duration::from_millis(5));
        }
        let id_of = |cmd: &str| {
            let inner = ctx.live.inner.lock().unwrap();
            let p = inner.sessions["s1"].pending.iter().find(|p| p.detail == cmd).unwrap();
            p.approval_id.clone().unwrap()
        };
        assert!(decide(&ctx.live, &id_of("rm -rf build"), Decision::Deny));
        assert_eq!(two.join().unwrap(), decision_json(Decision::Deny));
        assert_eq!(state(&ctx), "waiting", "one still to answer");
        assert!(decide(&ctx.live, &id_of("npm test"), Decision::Allow));
        assert_eq!(one.join().unwrap(), decision_json(Decision::Allow));
        assert_eq!(state(&ctx), "working");
    }

    #[test]
    fn e2e_huge_requests_are_left_to_claude_code() {
        let (ctx, port) = start();
        let t = Instant::now();
        assert_eq!(hook(port, perm(&"x".repeat(MAX_DETAIL_CHARS + 1))), "{}");
        assert!(t.elapsed() < Duration::from_millis(200));
        assert_eq!(state(&ctx), "waiting");
    }

    #[test]
    fn e2e_deny_from_card() {
        let (ctx, port) = start();
        let h = std::thread::spawn(move || hook(port, perm("rm -rf build")));
        let id = held_id(&ctx);
        assert!(decide(&ctx.live, &id, Decision::Deny));
        assert_eq!(h.join().unwrap(), decision_json(Decision::Deny));
    }

    #[test]
    fn e2e_timeout_hands_back_to_claude() {
        let (ctx, port) = start();
        let t = Instant::now();
        assert_eq!(hook(port, perm("npm test")), "{}");
        assert!(t.elapsed() >= Duration::from_millis(350), "held for the hold time");
        let inner = ctx.live.inner.lock().unwrap();
        let p = inner.sessions["s1"].pending.first().unwrap();
        // Still shows what Claude is asking about, but without buttons
        assert_eq!(p.detail, "npm test");
        assert!(p.approval_id.is_none());
        assert!(inner.approvals.is_empty());
    }

    #[test]
    fn e2e_answering_in_claude_releases_the_hold() {
        let (ctx, port) = start();
        let h = std::thread::spawn(move || {
            let t = Instant::now();
            let r = hook(port, perm("git push"));
            (r, t.elapsed())
        });
        held_id(&ctx);
        // A notification about the same prompt must NOT release it...
        let mut n = ev("Notification");
        n["notification_type"] = "permission_prompt".into();
        hook(port, n);
        assert_eq!(ctx.live.inner.lock().unwrap().approvals.len(), 1);
        // ...but the tool actually running (user answered in Claude) does.
        hook(port, ev("PostToolUse"));
        let (reply, took) = h.join().unwrap();
        assert_eq!(reply, "{}");
        assert!(took < Duration::from_millis(350), "released early, not by timeout");
    }

    #[test]
    fn e2e_questions_are_never_held() {
        let (ctx, port) = start();
        let mut q = ev("PermissionRequest");
        q["tool_name"] = "AskUserQuestion".into();
        q["tool_input"] = serde_json::json!({ "questions": [ { "question": "Can I access Downloads?" } ] });
        let t = Instant::now();
        assert_eq!(hook(port, q), "{}", "no decision: Claude Code asks the question itself");
        assert!(t.elapsed() < Duration::from_millis(200));
        let inner = ctx.live.inner.lock().unwrap();
        let p = inner.sessions["s1"].pending.first().unwrap();
        assert_eq!((p.tool.as_str(), p.detail.as_str()), ("Question", "Can I access Downloads?"));
        assert!(p.approval_id.is_none(), "no Allow/Deny buttons");
    }

    #[test]
    fn e2e_other_events_not_blocked_while_holding() {
        let (ctx, port) = start();
        let _h = std::thread::spawn(move || hook(port, perm("sleep")));
        held_id(&ctx);
        let mut other = ev("UserPromptSubmit");
        other["session_id"] = "s2".into();
        let t = Instant::now();
        hook(port, other);
        assert!(t.elapsed() < Duration::from_millis(200), "second session answered immediately");
    }

    #[test]
    fn e2e_approvals_off_answers_immediately() {
        let (ctx, port) = start();
        ctx.approvals.store(false, Ordering::SeqCst);
        let t = Instant::now();
        assert_eq!(hook(port, perm("echo hi")), "{}");
        assert!(t.elapsed() < Duration::from_millis(200));
        assert_eq!(state(&ctx), "waiting", "the crab still shows Claude needs you");
    }

    fn queue(ctx: &TestCtx) -> Vec<String> {
        ctx.live.inner.lock().unwrap().sessions["s1"].queued.clone()
    }

    #[test]
    fn e2e_next_tasks_are_handed_over_in_order() {
        let (ctx, port) = start();
        hook(port, ev("UserPromptSubmit"));
        assert!(queue_task(&ctx.live, "s1", "  fix the \"login\" page\nthen test it "));
        assert!(queue_task(&ctx.live, "s1", "update the README"));
        assert_eq!(hook(port, ev("PostToolUse")), "{}", "only handed over when Claude finishes");

        let reply: Value = serde_json::from_str(&hook(port, ev("Stop"))).unwrap();
        assert_eq!(reply["decision"], "block");
        assert!(reply["reason"].as_str().unwrap().ends_with("fix the \"login\" page\nthen test it"));
        assert_eq!(state(&ctx), "thinking", "no celebration yet");
        assert_eq!(queue(&ctx), ["update the README"]);

        assert!(hook(port, ev("Stop")).contains("update the README"));
        assert_eq!(hook(port, ev("Stop")), "{}", "nothing left: Claude stops normally");
        assert_eq!(state(&ctx), "done");
    }

    #[test]
    fn e2e_next_task_goes_only_to_its_own_session() {
        let (ctx, port) = start();
        hook(port, ev("UserPromptSubmit"));
        assert!(queue_task(&ctx.live, "s1", "mine"));
        let mut other = ev("Stop");
        other["session_id"] = "s2".into();
        assert_eq!(hook(port, other), "{}");
        assert_eq!(queue(&ctx), ["mine"]);
    }

    #[test]
    fn e2e_next_task_survives_errors_and_background_agents() {
        let (ctx, port) = start();
        hook(port, ev("UserPromptSubmit"));
        assert!(queue_task(&ctx.live, "s1", "later"));
        assert_eq!(hook(port, ev("StopFailure")), "{}");
        let mut stop = ev("Stop");
        stop["background_tasks"] = serde_json::json!([{ "id": "t", "type": "subagent", "status": "running" }]);
        assert_eq!(hook(port, stop.clone()), "{}", "Claude will be back when the agent finishes");
        assert_eq!(queue(&ctx), ["later"]);
        stop["background_tasks"][0]["type"] = "shell".into();
        assert!(hook(port, stop).contains("later"), "a dev server doesn't hold it up");
    }

    #[test]
    fn next_task_list_limits_and_removal() {
        let (ctx, port) = start();
        assert!(!queue_task(&ctx.live, "s1", "no such session"));
        hook(port, ev("UserPromptSubmit"));
        assert!(!queue_task(&ctx.live, "s1", "   "));
        assert!(!queue_task(&ctx.live, "s1", &"x".repeat(MAX_TASK_CHARS + 1)));
        for i in 0..MAX_QUEUED {
            assert!(queue_task(&ctx.live, "s1", &format!("task {i}")));
        }
        assert!(!queue_task(&ctx.live, "s1", "one too many"));
        assert!(!unqueue_task(&ctx.live, "s1", 0, "task 1"), "the list moved on");
        assert!(unqueue_task(&ctx.live, "s1", 1, "task 1"));
        assert_eq!(queue(&ctx), ["task 0", "task 2", "task 3", "task 4"]);
        hook(port, ev("SessionEnd"));
        assert!(queue(&ctx).is_empty());
    }

    #[test]
    fn e2e_statusline_forecast() {
        let (ctx, port) = start();
        // An hour into the 5-hour window and 80% gone: about 15 minutes left.
        let resets = (now_ms() / 1000) as i64 + 4 * 3600;
        let body = serde_json::json!({ "session_id": "s1",
            "rate_limits": { "five_hour": { "used_percentage": 80.0, "resets_at": resets } } });
        send(port, "POST", "/scuttle/statusline", &body.to_string(), "");
        let dto = serde_json::to_value(ctx.live.dto()).unwrap();
        let f = &dto["fiveHourForecast"];
        assert_eq!(f["warn"], true);
        let left = f["runsOutAt"].as_i64().unwrap() - (now_ms() / 1000) as i64;
        assert!((880..=905).contains(&left), "{left}");
        assert!(dto["sevenDayForecast"].is_null());
    }

    #[test]
    fn e2e_statusline_usage() {
        let (ctx, port) = start();
        let body = serde_json::json!({ "session_id": "s1", "model": { "id": "claude-opus-5-5", "display_name": "Opus" },
            "rate_limits": { "five_hour": { "used_percentage": 30.0, "resets_at": 1999999999 } } });
        let (status, _) = send(port, "POST", "/scuttle/statusline", &body.to_string(), "");
        assert_eq!(status, 200);
        let inner = ctx.live.inner.lock().unwrap();
        assert!(inner.statusline_seen);
        assert_eq!(inner.usage.as_ref().unwrap().five_hour_used, Some(30.0));
        assert_eq!(inner.sessions["s1"].model.as_deref(), Some("Opus 5.5"));
    }

    #[test]
    fn remembers_window_size_and_usage_across_restarts() {
        let dir = std::env::temp_dir().join(format!("scuttle-cache-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let cache = dir.join("live-cache.json");
        let _ = std::fs::remove_file(&cache);
        {
            let ctx = TestCtx {
                live: Arc::new(Live::new(PathBuf::from("/nonexistent"), Some(cache.clone()))),
                pushes: Arc::new(AtomicUsize::new(0)),
                approvals: Arc::new(AtomicBool::new(true)),
            };
            let v = serde_json::json!({ "session_id": "s1", "model": { "id": "claude-sonnet-5-5" },
                "context_window": { "context_window_size": 400000, "used_percentage": 11 },
                "rate_limits": { "five_hour": { "used_percentage": 20, "resets_at": 4102444800i64 } } });
            handle(&ctx, "/scuttle/statusline", &v.to_string());
        }
        // "Restart": a fresh Live loads the cache
        let live = Live::new(PathBuf::from("/nonexistent"), Some(cache));
        let mut inner = live.inner.lock().unwrap();
        assert_eq!(inner.usage.as_ref().unwrap().five_hour_used, Some(20.0));
        assert!(inner.statusline_seen);
        let mut s = Session::new("new");
        s.model = Some("Sonnet 5.5".into());
        fill_max(&inner.known_max, &mut s);
        assert_eq!(s.context_max, Some(400_000));
        inner.sessions.clear();
    }

    #[test]
    fn e2e_rejects_browsers_and_junk() {
        let (ctx, port) = start();
        let body = perm("evil").to_string();
        assert_eq!(send(port, "POST", "/scuttle/hook", &body, "Origin: https://evil.example\r\n").0, 403);
        assert_eq!(send(port, "GET", "/scuttle/hook", "", "").0, 403);
        assert_eq!(send(port, "POST", "/other", &body, "").0, 403);
        assert_eq!(send(port, "POST", "/scuttle/hook", "not json", "").1, "{}");
        assert!(ctx.live.inner.lock().unwrap().sessions.is_empty(), "nothing got through");
    }
}
