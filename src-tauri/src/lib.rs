mod claude;
mod config;
mod connect;
mod forecast;
mod geometry;
mod live;
mod platform;
mod mascots;
mod tray;

use config::Config;
use geometry::{place, perch, snap, Env};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

pub use live::statusline_main;

/// Crab box size in logical pixels (the window is this big when collapsed).
pub const CRAB_LOGICAL: f64 = 64.0;

pub struct AppState {
    pub inner: Mutex<Inner>,
    pub config_path: PathBuf,
    pub mascots_dir: PathBuf,
}

pub struct Inner {
    pub cfg: Config,
    /// Crab top-left on screen, physical px.
    crab: (i32, i32),
    /// Card size in logical px while expanded.
    card: Option<(f64, f64)>,
    drag: Option<Drag>,
    /// The UI is showing an alert (waiting/error) — stay visible even over fullscreen apps.
    alert: bool,
    /// The mascot is in a walking state (thinking/working) — patrol along the taskbar.
    walking: bool,
    /// How far the mascot has walked left of its home spot (physical px, <= 0).
    walk_offset: i32,
    walk_dir: i32,
    facing_left: bool,
    /// Last mascot list shown in the tray, to notice packs added by hand.
    pub mascot_list: Vec<mascots::MascotMeta>,
    pub hidden_by_user: bool,
    hidden_for_fullscreen: bool,
}

struct Drag {
    cursor: (f64, f64),
    crab: (i32, i32),
}

/// Layout sent to the UI, in logical px relative to the window.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LayoutDto {
    expanded: bool,
    grow_up: bool,
    grow_left: bool,
    crab_x: f64,
    crab_y: f64,
    card_x: f64,
    card_y: f64,
    card_w: f64,
    card_h: f64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SettingsDto {
    auto_peek: bool,
    active_mascot: String,
    debug: bool,
    approvals: bool,
}

impl Inner {
    pub fn settings(&self) -> SettingsDto {
        SettingsDto {
            auto_peek: self.cfg.auto_peek,
            active_mascot: self.cfg.active_mascot.clone(),
            debug: self.cfg.debug,
            approvals: self.cfg.approvals,
        }
    }
}

fn main_window(app: &AppHandle) -> WebviewWindow {
    app.get_webview_window("main").expect("main window")
}

fn env_for(window: &WebviewWindow, crab: (i32, i32)) -> Env {
    // Use the crab's centre to decide which monitor it's on
    platform::env_at(window, crab.0 + 16, crab.1 + 16)
}

/// Where the crab should be right now: the saved spot, or perched on the taskbar.
fn resolve_crab(window: &WebviewWindow, inner: &Inner) -> (i32, i32) {
    match inner.cfg.crab_pos {
        Some(p) => {
            let env = env_for(window, p);
            snap(&env, p.0, p.1, env.px(CRAB_LOGICAL))
        }
        None => {
            // Perch on the primary taskbar (the monitor the crab is on now, else the primary).
            let env = env_for(window, inner.crab);
            perch(&env, env.px(CRAB_LOGICAL))
        }
    }
}

/// Work out the window rectangle and UI layout for the current state.
fn compute(window: &WebviewWindow, inner: &Inner) -> (geometry::Rect, LayoutDto) {
    let env = env_for(window, inner.crab);
    let crab_px = env.px(CRAB_LOGICAL);
    let card_px = inner.card.map(|(w, h)| (env.px(w), env.px(h)));
    let pos = (inner.crab.0 + inner.walk_offset, inner.crab.1);
    let p = place(&env, pos, crab_px, card_px);
    let s = env.scale;
    let layout = LayoutDto {
        expanded: inner.card.is_some(),
        grow_up: p.grow_up,
        grow_left: p.grow_left,
        crab_x: p.crab.0 as f64 / s,
        crab_y: p.crab.1 as f64 / s,
        card_x: p.card.x as f64 / s,
        card_y: p.card.y as f64 / s,
        card_w: p.card.w as f64 / s,
        card_h: p.card.h as f64 / s,
    };
    (p.window, layout)
}

/// Move/resize the window and return the UI layout.
/// Only call this on the UI thread (commands, tray handlers). Background threads must use
/// `compute`, release the lock, and then move the window — otherwise Windows can deadlock.
fn apply(window: &WebviewWindow, inner: &mut Inner) -> LayoutDto {
    let (rect, layout) = compute(window, inner);
    platform::set_bounds(window, rect);
    layout
}

// ───────────────────────────── Commands called from the UI ─────────────────────────────

type St<'a> = tauri::State<'a, AppState>;

#[tauri::command]
fn get_layout(window: WebviewWindow, state: St) -> LayoutDto {
    let mut inner = state.inner.lock().unwrap();
    apply(&window, &mut inner)
}

#[tauri::command]
fn get_settings(state: St) -> SettingsDto {
    state.inner.lock().unwrap().settings()
}

#[tauri::command]
fn set_expanded(window: WebviewWindow, state: St, expanded: bool, card_w: f64, card_h: f64) -> LayoutDto {
    let mut inner = state.inner.lock().unwrap();
    inner.card = expanded.then_some((card_w, card_h));
    apply(&window, &mut inner)
}

#[tauri::command]
fn drag_begin(window: WebviewWindow, state: St) -> LayoutDto {
    let mut inner = state.inner.lock().unwrap();
    let cursor = window.cursor_position().map(|p| (p.x, p.y)).unwrap_or((0.0, 0.0));
    inner.card = None;
    inner.crab.0 += inner.walk_offset;
    inner.walk_offset = 0;
    inner.drag = Some(Drag { cursor, crab: inner.crab });
    apply(&window, &mut inner)
}

#[tauri::command]
fn drag_move(window: WebviewWindow, state: St) {
    let mut inner = state.inner.lock().unwrap();
    let Some(d) = &inner.drag else { return };
    let Ok(c) = window.cursor_position() else { return };
    let pos = (
        d.crab.0 + (c.x - d.cursor.0).round() as i32,
        d.crab.1 + (c.y - d.cursor.1).round() as i32,
    );
    inner.crab = pos;
    let size = platform::env_at(&window, c.x as i32, c.y as i32).px(CRAB_LOGICAL);
    platform::set_bounds(&window, geometry::Rect::new(pos.0, pos.1, size, size));
}

#[tauri::command]
fn drag_end(window: WebviewWindow, state: St) -> LayoutDto {
    let mut inner = state.inner.lock().unwrap();
    inner.drag = None;
    let env = env_for(&window, inner.crab);
    let snapped = snap(&env, inner.crab.0, inner.crab.1, env.px(CRAB_LOGICAL));
    inner.crab = snapped;
    inner.cfg.crab_pos = Some(snapped);
    inner.cfg.save(&state.config_path);
    apply(&window, &mut inner)
}

/// The UI reports what the mascot is doing so the Rust side can walk it and dodge fullscreen apps.
#[tauri::command]
fn set_activity(state: St, walking: bool, alert: bool) {
    let mut inner = state.inner.lock().unwrap();
    inner.walking = walking;
    inner.alert = alert;
}

#[tauri::command]
fn get_mascot(state: St) -> mascots::MascotPack {
    let id = state.inner.lock().unwrap().cfg.active_mascot.clone();
    mascots::load(&state.mascots_dir, &id).unwrap_or_else(|_| mascots::builtin())
}

#[tauri::command]
fn get_live(live: tauri::State<live::Live>) -> live::LiveDto {
    live.dto()
}

/// The card's Allow / Deny / Answer-in-Claude buttons.
#[tauri::command]
fn decide_approval(app: AppHandle, id: String, decision: String) -> bool {
    let d = match decision.as_str() {
        "allow" => live::Decision::Allow,
        "deny" => live::Decision::Deny,
        _ => live::Decision::Ask,
    };
    live::decide(app.state::<live::Live>().inner(), &id, d)
}

/// The card's "up next" box: line up a task for when this session finishes.
#[tauri::command]
fn queue_task(app: AppHandle, session: String, task: String) -> bool {
    let ok = live::queue_task(app.state::<live::Live>().inner(), &session, &task);
    live::emit(&app);
    ok
}

#[tauri::command]
fn unqueue_task(app: AppHandle, session: String, index: usize, task: String) -> bool {
    let ok = live::unqueue_task(app.state::<live::Live>().inner(), &session, index, &task);
    live::emit(&app);
    ok
}

#[tauri::command]
fn connect_claude(app: AppHandle) -> Result<connect::Report, String> {
    set_claude_connected(&app, true)
}

#[tauri::command]
fn disconnect_claude(app: AppHandle) -> Result<(), String> {
    set_claude_connected(&app, false).map(|_| ())
}

// ───────────────────────────── Claude Code connection ─────────────────────────────

fn claude_settings(app: &AppHandle) -> PathBuf {
    let home = app.path().home_dir().unwrap_or_else(|_| PathBuf::from("."));
    connect::settings_path(&home)
}

/// Add or remove Scuttle's hooks in Claude Code's settings, remember the choice, refresh the UI.
pub fn set_claude_connected(app: &AppHandle, on: bool) -> Result<connect::Report, String> {
    let path = claude_settings(app);
    let report = if on {
        let exe = std::env::current_exe().ok();
        connect::connect_file(&path, exe.as_deref())?
    } else {
        connect::disconnect_file(&path)?;
        connect::Report { connected: false, status_line: "none".into() }
    };
    {
        let state = app.state::<AppState>();
        let mut inner = state.inner.lock().unwrap();
        inner.cfg.claude_connected = on;
        inner.cfg.save(&state.config_path);
    }
    app.state::<live::Live>().inner.lock().unwrap().connected = on;
    live::emit(app);
    tray::refresh(app);
    Ok(report)
}

// ───────────────────────────── Things the tray menu triggers ─────────────────────────────

pub fn reset_position(app: &AppHandle) {
    let window = main_window(app);
    let state = app.state::<AppState>();
    let mut inner = state.inner.lock().unwrap();
    inner.cfg.crab_pos = None;
    inner.cfg.save(&state.config_path);
    inner.card = None;
    inner.walk_offset = 0;
    inner.crab = resolve_crab(&window, &inner);
    let layout = apply(&window, &mut inner);
    let _ = window.emit("layout", layout);
}

pub fn emit_settings(app: &AppHandle) {
    let state = app.state::<AppState>();
    let settings = state.inner.lock().unwrap().settings();
    let _ = app.emit("settings", settings);
}

pub fn set_visible(app: &AppHandle, visible: bool) {
    let window = main_window(app);
    if visible {
        platform::set_shown(&window, true);
        platform::reassert_topmost(&window);
    } else {
        platform::set_shown(&window, false);
    }
}

/// Runs every 1.5 s: follow taskbar/resolution changes, stay on top, dodge fullscreen apps.
fn watchdog(app: AppHandle) {
    loop {
        std::thread::sleep(Duration::from_millis(1500));
        let window = main_window(&app);
        let state = app.state::<AppState>();

        // Notice packs dropped into the mascots folder by hand
        let list = mascots::list(&state.mascots_dir);
        let list_changed = {
            let mut inner = state.inner.lock().unwrap();
            let changed = list != inner.mascot_list;
            inner.mascot_list = list;
            changed
        };
        if list_changed {
            tray::refresh(&app);
        }

        // Decide everything under the lock, then act on the window without it.
        let (moved, visibility) = {
            let mut inner = state.inner.lock().unwrap();
            if inner.drag.is_some() {
                continue;
            }
            let want = resolve_crab(&window, &inner);
            let moved = if want != inner.crab {
                inner.crab = want;
                inner.walk_offset = 0;
                Some(compute(&window, &inner))
            } else {
                None
            };
            let visibility = if inner.hidden_by_user {
                None
            } else {
                let fullscreen = platform::fullscreen_app_running() && !inner.alert;
                let changed = fullscreen != inner.hidden_for_fullscreen;
                inner.hidden_for_fullscreen = fullscreen;
                Some((fullscreen, changed))
            };
            (moved, visibility)
        };

        if let Some((rect, layout)) = moved {
            platform::set_bounds(&window, rect);
            let _ = window.emit("layout", layout);
        }
        match visibility {
            Some((true, true)) => {
                platform::set_shown(&window, false);
            }
            Some((false, changed)) => {
                if changed {
                    platform::set_shown(&window, true);
                }
                platform::reassert_topmost(&window);
            }
            _ => {}
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct WalkDto {
    moving: bool,
    facing_left: bool,
}

/// ~30 fps: while working, stroll left along the taskbar and back; otherwise walk home.
fn patrol(app: AppHandle) {
    const RANGE: f64 = 140.0; // logical px
    const SPEED: f64 = 40.0; // logical px per second
    let tick = Duration::from_millis(33);
    let mut was_moving = false;
    let mut carry = 0.0;
    loop {
        std::thread::sleep(tick);
        let window = main_window(&app);
        let state = app.state::<AppState>();
        let mut inner = state.inner.lock().unwrap();
        let busy = inner.card.is_some() || inner.drag.is_some();
        let should_move = !busy && (inner.walking || inner.walk_offset != 0);
        let mut rect = None;
        if should_move {
            let env = env_for(&window, inner.crab);
            let range = env.px(RANGE);
            carry += SPEED * env.scale * tick.as_secs_f64();
            let step = carry.floor() as i32;
            carry -= step as f64;
            if inner.walking {
                if inner.walk_dir == 0 {
                    inner.walk_dir = -1;
                }
                inner.walk_offset += inner.walk_dir * step;
                // Don't walk off the left edge of the screen
                let min = (-range).max(env.monitor.x - inner.crab.0);
                if inner.walk_offset <= min {
                    inner.walk_offset = min;
                    inner.walk_dir = 1;
                } else if inner.walk_offset >= 0 {
                    inner.walk_offset = 0;
                    inner.walk_dir = -1;
                }
            } else {
                // Head home
                inner.walk_dir = 1;
                inner.walk_offset = (inner.walk_offset + step).min(0);
            }
            let size = env.px(CRAB_LOGICAL);
            rect = Some(geometry::Rect::new(inner.crab.0 + inner.walk_offset, inner.crab.1, size, size));
        }
        let facing_left = inner.walk_dir < 0;
        let moving = should_move;
        let notify = moving != was_moving || facing_left != inner.facing_left;
        inner.facing_left = facing_left;
        was_moving = moving;
        drop(inner);

        if let Some(r) = rect {
            platform::set_bounds(&window, r);
        }
        if notify {
            let _ = window.emit("walk", WalkDto { moving, facing_left });
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .setup(|app| {
            // %APPDATA%\Scuttle on Windows
            let root = app.path().data_dir()?.join("Scuttle");
            let config_path = root.join("config.json");
            let mascots_dir = root.join("mascots");
            let _ = std::fs::create_dir_all(&mascots_dir);
            let cfg = Config::load(&config_path);
            let window = main_window(app.handle());
            platform::make_tool_window(&window);

            let mut inner = Inner {
                cfg,
                crab: (0, 0),
                card: None,
                drag: None,
                alert: false,
                walking: false,
                walk_offset: 0,
                walk_dir: -1,
                facing_left: true,
                mascot_list: Vec::new(),
                hidden_by_user: false,
                hidden_for_fullscreen: false,
            };
            inner.crab = resolve_crab(&window, &inner);
            apply(&window, &mut inner);
            let reconnect = inner.cfg.claude_connected;
            app.manage(AppState { inner: Mutex::new(inner), config_path, mascots_dir });

            // Live Claude Code data
            let claude_dir = app.path().home_dir()?.join(".claude");
            let cache = app.path().data_dir()?.join("Scuttle").join("live-cache.json");
            app.manage(live::Live::new(claude_dir, Some(cache)));
            live::start_server(app.handle().clone());
            if reconnect {
                let _ = set_claude_connected(app.handle(), true);
            }
            live::start_poller(app.handle().clone());

            tray::build(app.handle())?;
            platform::set_shown(&window, true);
            platform::reassert_topmost(&window);

            let handle = app.handle().clone();
            std::thread::spawn(move || watchdog(handle));
            let handle = app.handle().clone();
            std::thread::spawn(move || patrol(handle));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_layout,
            get_settings,
            set_expanded,
            drag_begin,
            drag_move,
            drag_end,
            set_activity,
            get_mascot,
            get_live,
            connect_claude,
            disconnect_claude,
            decide_approval,
            queue_task,
            unqueue_task,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Scuttle")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                // Take our hooks out while we're not running; they come back on next start.
                let connected = app.state::<AppState>().inner.lock().unwrap().cfg.claude_connected;
                if connected {
                    let _ = connect::disconnect_file(&claude_settings(app));
                }
            }
        });
}
