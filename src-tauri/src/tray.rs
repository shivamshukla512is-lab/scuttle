//! System tray icon and its right-click menu.

use crate::{emit_settings, mascots, reset_position, set_visible, AppState};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Wry};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

const TRAY_ID: &str = "main";

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let state = app.state::<AppState>();
    let (cfg, hidden) = {
        let inner = state.inner.lock().unwrap();
        (inner.cfg.clone(), inner.hidden_by_user)
    };

    let mascots_menu = Submenu::with_id(app, "mascots", "Mascots", true)?;
    for m in mascots::list(&state.mascots_dir) {
        let item = CheckMenuItem::with_id(
            app,
            format!("mascot:{}", m.id),
            &m.name,
            true,
            m.id == cfg.active_mascot,
            None::<&str>,
        )?;
        mascots_menu.append(&item)?;
    }
    mascots_menu.append(&PredefinedMenuItem::separator(app)?)?;
    mascots_menu.append(&MenuItem::with_id(app, "mascot-import", "Import Mascot (.zip)...", true, None::<&str>)?)?;
    mascots_menu.append(&MenuItem::with_id(app, "mascot-folder", "Open Mascots Folder", true, None::<&str>)?)?;

    Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "toggle-visible", if hidden { "Show crab" } else { "Hide crab" }, true, None::<&str>)?,
            &MenuItem::with_id(app, "reset", "Reset position", true, None::<&str>)?,
            &CheckMenuItem::with_id(app, "claude", "Connected to Claude Code", true, cfg.claude_connected, None::<&str>)?,
            &CheckMenuItem::with_id(app, "approvals", "Allow/Deny from Scuttle", true, cfg.approvals, None::<&str>)?,
            &CheckMenuItem::with_id(app, "autostart", "Start with Windows", true, app.autolaunch().is_enabled().unwrap_or(false), None::<&str>)?,
            &CheckMenuItem::with_id(app, "auto-peek", "Auto-peek on interruptions", true, cfg.auto_peek, None::<&str>)?,
            &mascots_menu,
            &CheckMenuItem::with_id(app, "debug", "Debug buttons", true, cfg.debug, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "about", "Scuttle v0.1 · unofficial, not affiliated with Anthropic", false, None::<&str>)?,
            &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?,
        ],
    )
}

pub fn refresh(app: &AppHandle) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(TRAY_ID), build_menu(app)) {
        let _ = tray.set_menu(Some(menu));
    }
}

fn update_cfg(app: &AppHandle, f: impl FnOnce(&mut crate::config::Config)) {
    let state = app.state::<AppState>();
    let mut inner = state.inner.lock().unwrap();
    f(&mut inner.cfg);
    inner.cfg.save(&state.config_path);
}

fn activate_mascot(app: &AppHandle, id: String) {
    update_cfg(app, |c| c.active_mascot = id);
    let _ = app.emit("mascot-changed", ());
    emit_settings(app);
    refresh(app);
}

fn show_error(app: &AppHandle, msg: String) {
    app.dialog()
        .message(msg)
        .title("Scuttle")
        .kind(MessageDialogKind::Error)
        .show(|_| {});
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "quit" => app.exit(0),
        "reset" => reset_position(app),
        "toggle-visible" => {
            let hidden = {
                let state = app.state::<AppState>();
                let mut inner = state.inner.lock().unwrap();
                inner.hidden_by_user = !inner.hidden_by_user;
                inner.hidden_by_user
            };
            set_visible(app, !hidden);
            refresh(app);
        }
        "claude" => {
            let on = !app.state::<AppState>().inner.lock().unwrap().cfg.claude_connected;
            if let Err(e) = crate::set_claude_connected(app, on) {
                show_error(app, e);
                refresh(app);
            }
        }
        "approvals" => {
            update_cfg(app, |c| c.approvals = !c.approvals);
            emit_settings(app);
            refresh(app);
        }
        "autostart" => {
            let al = app.autolaunch();
            let res = if al.is_enabled().unwrap_or(false) { al.disable() } else { al.enable() };
            if let Err(e) = res {
                show_error(app, format!("Couldn't change Start with Windows: {e}"));
            }
            refresh(app);
        }
        "auto-peek" => {
            update_cfg(app, |c| c.auto_peek = !c.auto_peek);
            emit_settings(app);
            refresh(app);
        }
        "debug" => {
            update_cfg(app, |c| c.debug = !c.debug);
            emit_settings(app);
            refresh(app);
        }
        "mascot-import" => {
            let app = app.clone();
            std::thread::spawn(move || {
                let picked = app
                    .dialog()
                    .file()
                    .set_title("Import a mascot pack")
                    .add_filter("Mascot pack (.zip)", &["zip"])
                    .blocking_pick_file();
                let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                    return;
                };
                let dir = app.state::<AppState>().mascots_dir.clone();
                match mascots::import_zip(&dir, &path) {
                    Ok(id) => activate_mascot(&app, id),
                    Err(e) => show_error(&app, format!("Couldn't import that mascot pack:\n{e}")),
                }
            });
        }
        "mascot-folder" => {
            let dir = app.state::<AppState>().mascots_dir.clone();
            let _ = std::fs::create_dir_all(&dir);
            let _ = tauri_plugin_opener::open_path(dir, None::<&str>);
        }
        other => {
            if let Some(id) = other.strip_prefix("mascot:") {
                activate_mascot(app, id.to_string());
            }
        }
    }
}

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let menu = build_menu(app)?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(app.default_window_icon().cloned().expect("app icon"))
        .tooltip("Scuttle")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| on_menu(app, e.id().as_ref()))
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                let _ = tray.app_handle().emit("toggle-card", ());
            }
        })
        .build(app)?;
    Ok(())
}
