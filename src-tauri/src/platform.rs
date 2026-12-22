//! Windows-specific bits: monitor/taskbar discovery, hiding from Alt+Tab,
//! staying on top, and noticing fullscreen apps.
//! Non-Windows builds get simple fallbacks so the UI can still be developed elsewhere.

use crate::geometry::{Env, Rect};
use tauri::WebviewWindow;

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE,
        QUNS_RUNNING_D3D_FULL_SCREEN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, FindWindowW, GetWindowLongPtrW, GetWindowRect, SetWindowLongPtrW,
        SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };

    fn rect(r: RECT) -> Rect {
        Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
    }

    fn hwnd(window: &WebviewWindow) -> Option<HWND> {
        window.hwnd().ok()
    }

    /// The notification area (tray icons + clock) on the main taskbar.
    fn tray_rect() -> Option<Rect> {
        unsafe {
            let taskbar = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).ok()?;
            let tray =
                FindWindowExW(Some(taskbar), None, w!("TrayNotifyWnd"), PCWSTR::null()).ok()?;
            let mut r = RECT::default();
            GetWindowRect(tray, &mut r).ok()?;
            Some(rect(r))
        }
    }

    pub fn env_at(_window: &WebviewWindow, x: i32, y: i32) -> Env {
        unsafe {
            let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let _ = GetMonitorInfoW(mon, &mut mi);
            let (mut dx, mut dy) = (96u32, 96u32);
            let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let monitor = rect(mi.rcMonitor);
            let tray = tray_rect().filter(|t| monitor.contains_point(t.x + t.w / 2, t.y + t.h / 2));
            Env {
                monitor,
                work: rect(mi.rcWork),
                tray,
                scale: dx as f64 / 96.0,
            }
        }
    }

    /// Hide from the taskbar and Alt+Tab by making this a "tool window".
    pub fn make_tool_window(window: &WebviewWindow) {
        let Some(h) = hwnd(window) else { return };
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let ex = (ex | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize);
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex);
        }
    }

    /// Show or hide without taking the keyboard from whatever the user is typing in.
    /// Tauri's own `show()` activates the window. Always use this for both: Tauri doesn't know
    /// about windows shown this way, so its `hide()` would do nothing.
    pub fn set_shown(window: &WebviewWindow, shown: bool) {
        let Some(h) = hwnd(window) else { return };
        unsafe {
            let _ = ShowWindow(h, if shown { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }

    /// Move + resize in one call so the crab doesn't jitter when the card grows upward.
    pub fn set_bounds(window: &WebviewWindow, r: Rect) {
        let Some(h) = hwnd(window) else { return };
        unsafe {
            let _ = SetWindowPos(h, None, r.x, r.y, r.w, r.h, SWP_NOACTIVATE | SWP_NOZORDER);
        }
    }

    /// Windows sometimes drops topmost windows behind the taskbar; push us back on top.
    pub fn reassert_topmost(window: &WebviewWindow) {
        let Some(h) = hwnd(window) else { return };
        unsafe {
            let _ = SetWindowPos(
                h,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    /// True while a fullscreen game, video or presentation is running.
    pub fn fullscreen_app_running() -> bool {
        unsafe {
            matches!(
                SHQueryUserNotificationState(),
                Ok(s) if s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE
            )
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use tauri::{PhysicalPosition, PhysicalSize};

    pub fn env_at(window: &WebviewWindow, _x: i32, _y: i32) -> Env {
        let (monitor, scale) = match window.current_monitor().ok().flatten() {
            Some(m) => (
                Rect::new(m.position().x, m.position().y, m.size().width as i32, m.size().height as i32),
                m.scale_factor(),
            ),
            None => (Rect::new(0, 0, 1920, 1080), 1.0),
        };
        // Pretend there's a 48px taskbar at the bottom so layout behaves like Windows.
        let tb = (48.0 * scale) as i32;
        Env {
            monitor,
            work: Rect::new(monitor.x, monitor.y, monitor.w, monitor.h - tb),
            tray: None,
            scale,
        }
    }
    pub fn make_tool_window(_w: &WebviewWindow) {}
    pub fn set_shown(window: &WebviewWindow, shown: bool) {
        let _ = if shown { window.show() } else { window.hide() };
    }
    pub fn set_bounds(window: &WebviewWindow, r: Rect) {
        let _ = window.set_size(PhysicalSize::new(r.w as u32, r.h as u32));
        let _ = window.set_position(PhysicalPosition::new(r.x, r.y));
    }
    pub fn reassert_topmost(window: &WebviewWindow) {
        let _ = window.set_always_on_top(true);
    }
    pub fn fullscreen_app_running() -> bool {
        false
    }
}

pub use imp::*;
