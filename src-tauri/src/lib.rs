mod claude;
mod config;
mod connect;
mod desktop;
mod forecast;
mod geometry;
mod live;
mod platform;
mod mascots;
mod motion;
mod tray;
mod usage;

use config::Config;
use geometry::{place, perch, snap, Env, Rect};
use motion::{Mode, Mover};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use std::thread::Thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

pub use live::statusline_main;

/// Crab box size in logical pixels.
pub const CRAB_LOGICAL: f64 = 64.0;
/// Card width and its tallest height, in logical pixels. The width matches CARD_W in App.tsx.
const CARD_LOGICAL: (f64, f64) = (360.0, 620.0);
/// How long the crab takes to duck out of sight. Matches `.root.away` in styles.css.
const DUCK: Duration = Duration::from_millis(260);
/// The crab's eyes follow the mouse within this distance (logical px).
const GAZE_RANGE: f64 = 420.0;

pub struct AppState {
    pub inner: Mutex<Inner>,
    pub config_path: PathBuf,
    pub mascots_dir: PathBuf,
}

pub struct Inner {
    pub cfg: Config,
    /// Where the crab lives (top-left, physical px): perched on the taskbar, or where it was dropped.
    home: (i32, i32),
    /// Where it is right now.
    mover: Mover,
    /// Card height in logical px while expanded.
    card: Option<f64>,
    /// While being dragged: where the mouse holds the crab, from its top-left (logical px).
    held: Option<(f64, f64)>,
    /// The UI is showing an alert (waiting/error): stay visible even over fullscreen apps.
    alert: bool,
    /// The mascot is in a walking state (thinking/working): stroll along the taskbar.
    walking: bool,
    /// Last mascot list shown in the tray, to notice packs added by hand.
    pub mascot_list: Vec<mascots::MascotMeta>,
    pub hidden_by_user: bool,
    hidden_for_fullscreen: bool,
    /// The UI has loaded and is listening, so the crab can make its entrance.
    ui_ready: bool,
    /// The motion thread, to wake it when something changes.
    motion: Option<Thread>,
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
    card_max_h: f64,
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

    /// Tell the motion thread something changed.
    fn wake(&self) {
        if let Some(t) = &self.motion {
            t.unpark();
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

/// Where the crab should live: the saved spot, or perched on the taskbar.
fn resolve_home(window: &WebviewWindow, inner: &Inner) -> (i32, i32) {
    match inner.cfg.crab_pos {
        Some(p) => {
            let env = env_for(window, p);
            snap(&env, p.0, p.1, env.px(CRAB_LOGICAL))
        }
        None => {
            // Perch on the taskbar of the monitor the crab is on now, else the primary.
            let env = env_for(window, inner.home);
            perch(&env, env.px(CRAB_LOGICAL))
        }
    }
}

/// Work out the window's shape and the UI layout for the current state.
fn compute(env: &Env, inner: &Inner) -> (geometry::Placement, LayoutDto) {
    let card_max = (env.px(CARD_LOGICAL.0), env.px(CARD_LOGICAL.1));
    let p = place(env, inner.home, env.px(CRAB_LOGICAL), card_max, inner.card.map(|h| env.px(h)));
    let layout = LayoutDto {
        expanded: inner.card.is_some(),
        grow_up: p.grow_up,
        grow_left: p.grow_left,
        crab_x: p.crab.0 as f64 / env.scale,
        crab_y: p.crab.1 as f64 / env.scale,
        card_max_h: p.card_max_h as f64 / env.scale,
    };
    (p, layout)
}

fn layout_now(window: &WebviewWindow, inner: &Inner) -> LayoutDto {
    compute(&env_for(window, inner.home), inner).1
}

// ───────────────────────────── Commands called from the UI ─────────────────────────────

type St<'a> = tauri::State<'a, AppState>;

// These only change the state. The motion thread is the one place that touches the window, so two
// threads never fight over where it is.

#[tauri::command]
fn get_layout(window: WebviewWindow, state: St) -> LayoutDto {
    layout_now(&window, &state.inner.lock().unwrap())
}

/// The page has loaded and is listening for events.
#[tauri::command]
fn ui_ready(state: St) {
    let mut inner = state.inner.lock().unwrap();
    inner.ui_ready = true;
    inner.wake();
}

#[tauri::command]
fn get_settings(state: St) -> SettingsDto {
    state.inner.lock().unwrap().settings()
}

#[tauri::command]
fn set_expanded(window: WebviewWindow, state: St, expanded: bool, card_h: f64) -> LayoutDto {
    let mut inner = state.inner.lock().unwrap();
    inner.card = expanded.then_some(card_h);
    inner.wake();
    layout_now(&window, &inner)
}

#[tauri::command]
fn drag_begin(state: St, grab_x: f64, grab_y: f64) {
    let mut inner = state.inner.lock().unwrap();
    inner.card = None;
    inner.held = Some((grab_x, grab_y));
    inner.wake();
}

#[tauri::command]
fn drag_end(window: WebviewWindow, state: St) -> LayoutDto {
    let mut inner = state.inner.lock().unwrap();
    if inner.held.take().is_some() {
        let at = inner.mover.rounded();
        let env = env_for(&window, at);
        inner.home = snap(&env, at.0, at.1, env.px(CRAB_LOGICAL));
        inner.cfg.crab_pos = Some(inner.home);
        inner.cfg.save(&state.config_path);
        inner.wake();
    }
    layout_now(&window, &inner)
}

/// The UI reports what the mascot is doing so the Rust side can walk it and dodge fullscreen apps.
#[tauri::command]
fn set_activity(state: St, walking: bool, alert: bool) {
    let mut inner = state.inner.lock().unwrap();
    inner.walking = walking;
    inner.alert = alert;
    if alert {
        inner.hidden_for_fullscreen = false;
    }
    inner.wake();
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

/// Bring the Claude desktop app forward, so the user can paste the message Scuttle just copied.
#[tauri::command]
fn open_claude_app() {
    desktop::bring_forward();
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
    let layout = {
        let mut inner = state.inner.lock().unwrap();
        inner.cfg.crab_pos = None;
        inner.cfg.save(&state.config_path);
        inner.card = None;
        inner.home = resolve_home(&window, &inner);
        inner.wake();
        layout_now(&window, &inner)
    };
    let _ = window.emit("layout", layout);
}

pub fn emit_settings(app: &AppHandle) {
    let state = app.state::<AppState>();
    let settings = state.inner.lock().unwrap().settings();
    let _ = app.emit("settings", settings);
}

/// Flip the tray's Hide / Show crab.
pub fn toggle_visible(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mut inner = state.inner.lock().unwrap();
    inner.hidden_by_user = !inner.hidden_by_user;
    inner.wake();
}

/// Twice a second: follow taskbar/resolution changes, stay on top, dodge fullscreen apps.
fn watchdog(app: AppHandle) {
    let mut fullscreen_before = false;
    for tick in 0u32.. {
        std::thread::sleep(Duration::from_millis(500));
        let window = main_window(&app);
        let state = app.state::<AppState>();

        // Notice packs dropped into the mascots folder by hand
        if tick % 4 == 0 {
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
        }

        // Ask Windows without holding the lock: it can take a moment.
        let at = state.inner.lock().unwrap().home;
        let fullscreen = platform::fullscreen_app_on(at.0 + 16, at.1 + 16);

        let (layout, visible) = {
            let mut inner = state.inner.lock().unwrap();
            if inner.held.is_some() {
                continue;
            }
            let home = resolve_home(&window, &inner);
            let layout = (home != inner.home).then(|| {
                inner.home = home;
                layout_now(&window, &inner)
            });
            // Only hide once it has lasted two checks, so a window flashing past doesn't count.
            inner.hidden_for_fullscreen = fullscreen && fullscreen_before && !inner.alert;
            inner.wake();
            (layout, inner.ui_ready && !inner.hidden_by_user && !inner.hidden_for_fullscreen)
        };
        fullscreen_before = fullscreen;

        if let Some(layout) = layout {
            let _ = window.emit("layout", layout);
        }
        if visible {
            platform::reassert_topmost(&window);
        }
    }
}

#[derive(Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct WalkDto {
    mode: &'static str,
    facing_left: bool,
}

#[derive(Serialize, Clone, PartialEq, Default)]
struct GazeDto {
    x: i32,
    y: i32,
}

/// Which way the mouse is from the crab's face, or straight ahead when it's far away.
fn gaze_at(crab: (i32, i32), cursor: (i32, i32), scale: f64) -> GazeDto {
    let half = CRAB_LOGICAL / 2.0;
    let dx = (cursor.0 - crab.0) as f64 / scale - half;
    let dy = (cursor.1 - crab.1) as f64 / scale - half;
    if dx.hypot(dy) > GAZE_RANGE {
        return GazeDto::default();
    }
    let toward = |d: f64| if d.abs() < half { 0 } else { d.signum() as i32 };
    GazeDto { x: toward(dx), y: toward(dy) }
}

/// The only thread that moves, shapes, shows or hides the window. It runs once per screen refresh
/// while the crab is moving, and dozes otherwise.
fn motion(app: AppHandle) {
    let window = main_window(&app);
    let state = app.state::<AppState>();
    state.inner.lock().unwrap().motion = Some(std::thread::current());

    let mut last = Instant::now();
    let mut bounds: Option<Rect> = None;
    let mut region: Vec<Rect> = Vec::new();
    let mut walk = WalkDto { mode: "still", facing_left: true };
    let mut gaze = GazeDto::default();
    let mut shown = false;
    // Set while the crab is out of sight or ducking: when it started to duck.
    let mut away: Option<Instant> = Some(last);

    loop {
        let dt = last.elapsed().as_secs_f64().min(0.05);
        last = Instant::now();
        let cursor = platform::cursor(&window);

        // Decide everything under the lock, then act on the window without it: moving a window
        // waits for the UI thread, which may itself be waiting for this lock.
        let (want_bounds, want_region, want_walk, want_gaze, want_shown) = {
            let mut guard = state.inner.lock().unwrap();
            let inner = &mut *guard;
            let mode = if let (Some(h), Some(c)) = (inner.held, cursor) {
                let scale = platform::env_at(&window, c.0, c.1).scale;
                inner.mover.carry_to(c.0 as f64 - h.0 * scale, c.1 as f64 - h.1 * scale);
                "carried"
            } else {
                let env = env_for(&window, inner.home);
                let room = (inner.home.0 - env.monitor.x) as f64;
                // Stand still while the card is open, unless it still has to land.
                let landed = inner.mover.rounded().1 == inner.home.1;
                if inner.card.is_some() && landed {
                    "still"
                } else {
                    match inner.mover.step(inner.home, inner.walking, room, env.scale, dt) {
                        Mode::Still => "still",
                        Mode::Walk => "walk",
                        Mode::Fall => "fall",
                    }
                }
            };
            let at = inner.mover.rounded();
            let env = env_for(&window, if inner.held.is_some() { at } else { inner.home });
            let (p, _) = compute(&env, inner);
            let facing_left = if mode == "walk" { inner.mover.heading_left() } else { walk.facing_left };
            (
                Rect::new(at.0 - p.crab.0, at.1 - p.crab.1, p.size.0, p.size.1),
                p.region,
                WalkDto { mode, facing_left },
                cursor.map(|c| gaze_at(at, c, env.scale)).unwrap_or_default(),
                inner.ui_ready && !inner.hidden_by_user && !inner.hidden_for_fullscreen,
            )
        };

        if bounds != Some(want_bounds) {
            platform::set_bounds(&window, want_bounds);
            bounds = Some(want_bounds);
        }
        if region != want_region {
            platform::set_region(&window, &want_region);
            region = want_region;
        }
        if walk != want_walk {
            walk = want_walk;
            let _ = window.emit("walk", walk.clone());
        }
        if shown && gaze != want_gaze {
            gaze = want_gaze;
            let _ = window.emit("gaze", gaze.clone());
        }

        // Climb up after appearing; duck down before disappearing.
        match (want_shown, away) {
            (true, Some(_)) => {
                if !shown {
                    platform::set_shown(&window, true);
                    shown = true;
                }
                away = None;
                let _ = window.emit("away", false);
            }
            (false, None) => {
                away = Some(Instant::now());
                let _ = window.emit("away", true);
            }
            (false, Some(since)) if shown && since.elapsed() >= DUCK => {
                platform::set_shown(&window, false);
                shown = false;
            }
            _ => {}
        }

        if walk.mode != "still" {
            platform::wait_frame();
        } else {
            std::thread::park_timeout(Duration::from_millis(if shown { 60 } else { 250 }));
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
                home: (0, 0),
                mover: Mover::new((0, 0), 1),
                card: None,
                held: None,
                alert: false,
                walking: false,
                mascot_list: Vec::new(),
                hidden_by_user: false,
                hidden_for_fullscreen: false,
                ui_ready: false,
                motion: None,
            };
            inner.home = resolve_home(&window, &inner);
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.subsec_nanos());
            inner.mover = Mover::new(inner.home, seed);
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
            desktop::start(app.handle().clone());
            usage::start(app.handle().clone());

            tray::build(app.handle())?;

            let handle = app.handle().clone();
            std::thread::spawn(move || watchdog(handle));
            let handle = app.handle().clone();
            std::thread::spawn(move || motion(handle));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_layout,
            ui_ready,
            get_settings,
            set_expanded,
            drag_begin,
            drag_end,
            set_activity,
            get_mascot,
            get_live,
            connect_claude,
            disconnect_claude,
            decide_approval,
            queue_task,
            unqueue_task,
            open_claude_app,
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
