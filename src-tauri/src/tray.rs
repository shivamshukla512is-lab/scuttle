//! System tray icon and its right-click menu. Everything else is on the card's settings screen.

use crate::{open_card, reset_position, toggle_visible, AppState};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Wry};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

const TRAY_ID: &str = "main";

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let state = app.state::<AppState>();
    let (connected, hidden) = {
        let inner = state.inner.lock().unwrap();
        (inner.cfg.claude_connected, inner.hidden_by_user)
    };
    Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?,
            &CheckMenuItem::with_id(app, "claude", "Connected to Claude Code", true, connected, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "toggle-visible", if hidden { "Show crab" } else { "Hide crab" }, true, None::<&str>)?,
            &MenuItem::with_id(app, "reset", "Put crab back on the taskbar", true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?,
        ],
    )
}

pub fn refresh(app: &AppHandle) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(TRAY_ID), build_menu(app)) {
        let _ = tray.set_menu(Some(menu));
    }
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "quit" => app.exit(0),
        "settings" => open_card(app, true),
        "reset" => reset_position(app),
        "toggle-visible" => {
            toggle_visible(app);
            refresh(app);
        }
        "claude" => {
            let on = !app.state::<AppState>().inner.lock().unwrap().cfg.claude_connected;
            if let Err(e) = crate::set_claude_connected(app, on) {
                app.dialog().message(e).title("Scuttle").kind(MessageDialogKind::Error).show(|_| {});
                refresh(app);
            }
        }
        _ => {}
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
