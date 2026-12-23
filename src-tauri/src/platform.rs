//! Windows-specific bits: monitor/taskbar discovery, hiding from Alt+Tab,
//! staying on top, the window's clickable shape, and noticing fullscreen apps.
//! Non-Windows builds get simple fallbacks so the UI can still be developed elsewhere.

use crate::geometry::{Env, Rect};
use tauri::WebviewWindow;

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::core::{w, BOOL, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
    use windows::Win32::Graphics::Dwm::{DwmFlush, DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::Graphics::Gdi::{
        CombineRgn, CreateRectRgn, DeleteObject, GetMonitorInfoW, MonitorFromPoint,
        MonitorFromWindow, SetWindowRgn, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        MONITOR_DEFAULTTONULL, RGN_OR,
    };
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetCursorPos, GetWindowLongPtrW,
        GetWindowRect, IsIconic, IsWindowVisible, SetWindowLongPtrW, SetWindowPos, ShowWindow,
        GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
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

    /// Move + resize in one call.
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

    /// Cut the window down to these rectangles (window coordinates). Outside them it is
    /// invisible and clicks go to whatever is underneath.
    pub fn set_region(window: &WebviewWindow, rects: &[Rect]) {
        let Some(h) = hwnd(window) else { return };
        unsafe {
            let all = CreateRectRgn(0, 0, 0, 0);
            for r in rects {
                let one = CreateRectRgn(r.x, r.y, r.right(), r.bottom());
                CombineRgn(Some(all), Some(all), Some(one), RGN_OR);
                let _ = DeleteObject(one.into());
            }
            // Windows owns the region once this succeeds.
            if SetWindowRgn(h, Some(all), true) == 0 {
                let _ = DeleteObject(all.into());
            }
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
        if shown {
            reassert_topmost(window);
        }
    }

    pub fn cursor(_window: &WebviewWindow) -> Option<(i32, i32)> {
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.ok().map(|_| (p.x, p.y))
    }

    /// Wait for the screen's next refresh, so movement lands on every frame exactly once.
    pub fn wait_frame() {
        let start = std::time::Instant::now();
        let ok = unsafe { DwmFlush() }.is_ok();
        // Comes back at once over remote desktop or with the display off.
        if !ok || start.elapsed().as_millis() < 1 {
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    }

    /// The sound Windows plays for notifications, so it follows the user's sound scheme and volume.
    pub fn play_sound() {
        unsafe {
            let _ = PlaySoundW(w!("Notification.Default"), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT);
        }
    }

    struct FrontWindow {
        monitor: HMONITOR,
        bounds: Rect,
        fullscreen: bool,
    }

    /// Is the front window on the crab's own monitor a fullscreen game, video or slideshow?
    ///
    /// Windows' own "is something fullscreen" flag covers every monitor at once, so a video on one
    /// screen hid the crab on the other. This only looks at the screen the crab is on.
    pub fn fullscreen_app_on(x: i32, y: i32) -> bool {
        unsafe {
            let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut mi).as_bool() {
                return false;
            }
            let mut front = FrontWindow { monitor, bounds: rect(mi.rcMonitor), fullscreen: false };
            // Goes from the front window to the back; `check_window` stops at the first real one.
            let _ = EnumWindows(Some(check_window), LPARAM(&mut front as *mut FrontWindow as isize));
            front.fullscreen
        }
    }

    unsafe extern "system" fn check_window(h: HWND, front: LPARAM) -> BOOL {
        const NEXT: BOOL = BOOL(1);
        const STOP: BOOL = BOOL(0);
        unsafe {
            let front = &mut *(front.0 as *mut FrontWindow);
            if !IsWindowVisible(h).as_bool()
                || IsIconic(h).as_bool()
                || MonitorFromWindow(h, MONITOR_DEFAULTTONULL) != front.monitor
            {
                return NEXT;
            }
            // Overlays and helper windows (Scuttle included) don't count as "the app in front".
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            if ex & (WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0) != 0 {
                return NEXT;
            }
            // Windows keeps "cloaked" windows around that are visible in name only.
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4);
            let mut r = RECT::default();
            if cloaked != 0 || GetWindowRect(h, &mut r).is_err() {
                return NEXT;
            }
            let r = rect(r);
            if r.w < 2 || r.h < 2 {
                return NEXT;
            }
            let mut name = [0u16; 64];
            let n = GetClassNameW(h, &mut name).max(0) as usize;
            let class = String::from_utf16_lossy(&name[..n]);
            if matches!(class.as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
                return NEXT;
            }
            // The desktop itself fills the screen too, and so do Start and the task switcher.
            let shell = matches!(
                class.as_str(),
                "Progman" | "WorkerW" | "Windows.UI.Core.CoreWindow" | "XamlExplorerHostIslandWindow"
            );
            // A maximised window with a title bar also covers the screen when the taskbar auto-hides.
            let titled = GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
            front.fullscreen = !shell && !titled && r.covers(&front.bounds);
            STOP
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
    pub fn set_bounds(window: &WebviewWindow, r: Rect) {
        let _ = window.set_size(PhysicalSize::new(r.w as u32, r.h as u32));
        let _ = window.set_position(PhysicalPosition::new(r.x, r.y));
    }
    pub fn reassert_topmost(window: &WebviewWindow) {
        let _ = window.set_always_on_top(true);
    }
    pub fn set_region(_w: &WebviewWindow, _rects: &[Rect]) {}
    pub fn set_shown(window: &WebviewWindow, shown: bool) {
        let _ = if shown { window.show() } else { window.hide() };
    }
    pub fn cursor(window: &WebviewWindow) -> Option<(i32, i32)> {
        window.cursor_position().ok().map(|p| (p.x as i32, p.y as i32))
    }
    pub fn wait_frame() {
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    pub fn play_sound() {}
    pub fn fullscreen_app_on(_x: i32, _y: i32) -> bool {
        false
    }
}

pub use imp::*;
