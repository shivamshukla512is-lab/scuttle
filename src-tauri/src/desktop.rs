//! Following the Claude desktop app, whose regular chats have no hooks to tell us what's going on.
//!
//! Windows' accessibility tree (what screen readers use) says which buttons a window is showing.
//! While Claude is replying, the app shows a Stop button; that's all we need. We look at button
//! names, the label on a question's answer box and the page's address, never at the conversation, and nothing leaves this computer.
//! The Code tab runs Claude Code, so `live.rs` already hears from it through hooks.

use crate::claude::Session;
use crate::live::{self, Live};
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// The desktop app's entry in the session list.
pub const APP_SESSION: &str = "claude-app";
const POLL: Duration = Duration::from_millis(1200);
/// While the app redraws, the button can be missing for a moment. Only believe it's gone after this
/// many looks in a row.
const LOOKS_TO_STOP: u32 = 2;
/// How long to trust the last thing we saw once the app is minimized: about two minutes of looks.
const LOOKS_MINIMIZED: u32 = 100;

/// What one look at the app found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Glance {
    /// The Claude app has a window.
    pub open: bool,
    /// Every window is minimized. The app stops updating its buttons then, so there's nothing to read.
    pub minimized: bool,
    /// A chat is being answered.
    pub replying: bool,
    /// Claude is asking permission for something: it offers both Allow and Deny.
    pub allow: bool,
    pub deny: bool,
    /// Claude asked a multiple-choice question and is waiting for the answer.
    pub question: bool,
    /// A project page lists threads that are still working.
    pub threads: bool,
    /// The page it was seen on.
    pub page: String,
}

/// The Stop button shown while Claude replies.
pub fn is_stop_button(name: &str) -> bool {
    matches!(name.trim(), "Stop response" | "Stop Response" | "Stop")
}

/// The first button on the app's permission prompt.
pub fn is_allow_button(name: &str) -> bool {
    name.trim() == "Allow once"
}

pub fn is_deny_button(name: &str) -> bool {
    name.trim() == "Deny"
}

/// The box for typing your own answer, under the choices of a question. It's gone once you answer.
pub fn is_answer_box(name: &str) -> bool {
    name.trim() == "Something else"
}

/// The "Working · 3" heading over a project's busy threads.
pub fn is_working_heading(name: &str) -> bool {
    let Some(rest) = name.trim().strip_prefix("Working") else { return false };
    let count = rest.trim_start_matches([' ', '\u{a0}', '·', '•']);
    count.len() < rest.len() && count.parse::<u32>().is_ok_and(|n| n > 0)
}

/// Turns looks into the mascot's states.
#[derive(Default)]
pub struct Follower {
    busy: bool,
    page: String,
    misses: u32,
    minimized: u32,
}

impl Follower {
    /// The state to show now, or `None` when there's nothing new to say.
    pub fn step(&mut self, g: &Glance) -> Option<&'static str> {
        if g.minimized {
            // Keep the last state for a while, then rest rather than claim Claude is still busy.
            // `busy` stays set, so a reply that ended meanwhile is still noticed on restore.
            self.minimized = self.minimized.saturating_add(1);
            self.misses = 0;
            return (self.busy && self.minimized == LOOKS_MINIMIZED).then_some("idle");
        }
        self.minimized = 0;
        let asking = g.question || (g.allow && g.deny);
        if asking || g.replying || g.threads {
            self.busy = true;
            self.misses = 0;
            self.page.clone_from(&g.page);
            return Some(if asking {
                "waiting"
            } else if g.replying {
                "thinking"
            } else {
                "working"
            });
        }
        if !self.busy {
            return None;
        }
        self.misses += 1;
        if self.misses < LOOKS_TO_STOP {
            return None;
        }
        self.busy = false;
        // On another page now? Then we can't see whether Claude finished, so don't celebrate.
        Some(if g.open && g.page == self.page { "done" } else { "idle" })
    }
}

/// Show the app's state as a session. Returns true if the card or crab should change.
fn apply(live: &Live, state: &str, now: u64) -> bool {
    let mut inner = live.inner.lock().unwrap();
    let s = inner.sessions.entry(APP_SESSION.into()).or_insert_with(|| Session {
        project: "the Claude app".into(),
        app: true,
        ..Session::new(APP_SESSION)
    });
    let changed = s.state != state;
    s.state = state.into();
    s.updated_ms = now;
    changed
}

fn forget(live: &Live) -> bool {
    live.inner.lock().unwrap().sessions.remove(APP_SESSION).is_some()
}

pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let mut eyes = None;
        let mut follower = Follower::default();
        loop {
            std::thread::sleep(POLL);
            let live = app.state::<Live>();
            let on = app.state::<crate::AppState>().inner.lock().unwrap().cfg.follow_app;
            let changed = if on {
                let glance = eyes.get_or_insert_with(imp::Eyes::new).as_ref().map(imp::Eyes::look);
                glance.and_then(|g| follower.step(&g)).is_some_and(|state| apply(&live, state, live::now_ms()))
            } else {
                follower = Follower::default();
                forget(&live)
            };
            if changed {
                live::emit(&app);
            }
        }
    });
}

pub use imp::bring_forward;

#[cfg(windows)]
mod imp {
    use super::{is_allow_button, is_answer_box, is_deny_button, is_stop_button, is_working_heading, Glance};
    use windows::core::{BOOL, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationCacheRequest, IUIAutomationCondition,
        TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_ControlTypePropertyId,
        UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_NamePropertyId, UIA_ValueValuePropertyId,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    /// Reads the Claude app's buttons. Stays on the thread that made it.
    pub struct Eyes {
        uia: IUIAutomation,
        wanted: IUIAutomationCondition,
        cache: IUIAutomationCacheRequest,
    }

    impl Eyes {
        pub fn new() -> Option<Self> {
            Self::try_new().ok()
        }

        fn try_new() -> windows::core::Result<Self> {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
                let button = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_ButtonControlTypeId.0.into())?;
                let page = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_DocumentControlTypeId.0.into())?;
                let edit = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_EditControlTypeId.0.into())?;
                let wanted = uia.CreateOrCondition(&uia.CreateOrCondition(&button, &page)?, &edit)?;
                // Fetch everything in one go, so a look costs the Claude app next to nothing.
                let cache = uia.CreateCacheRequest()?;
                cache.AddProperty(UIA_ControlTypePropertyId)?;
                cache.AddProperty(UIA_NamePropertyId)?;
                cache.AddProperty(UIA_ValueValuePropertyId)?;
                Ok(Self { uia, wanted, cache })
            }
        }

        pub fn look(&self) -> Glance {
            let mut windows = claude_windows();
            let open = !windows.is_empty();
            windows.retain(|w| unsafe { !IsIconic(*w).as_bool() });
            let mut g = Glance { open, minimized: open && windows.is_empty(), ..Glance::default() };
            for w in windows {
                // A window can close while we're looking at it.
                let _ = self.read(w, &mut g);
            }
            g
        }

        fn read(&self, window: HWND, g: &mut Glance) -> windows::core::Result<()> {
            unsafe {
                let root = self.uia.ElementFromHandle(window)?;
                let found = root.FindAllBuildCache(TreeScope_Descendants, &self.wanted, &self.cache)?;
                for i in 0..found.Length()? {
                    let el = found.GetElement(i)?;
                    let kind = el.CachedControlType()?;
                    if kind == UIA_EditControlTypeId {
                        g.question |= is_answer_box(&el.CachedName()?.to_string());
                    } else if kind == UIA_DocumentControlTypeId {
                        let address = el.GetCachedPropertyValue(UIA_ValueValuePropertyId)?.to_string();
                        if address.starts_with("https://") {
                            g.page.push_str(&address);
                        }
                    } else {
                        let name = el.CachedName()?.to_string();
                        g.replying |= is_stop_button(&name);
                        g.allow |= is_allow_button(&name);
                        g.deny |= is_deny_button(&name);
                        g.threads |= is_working_heading(&name);
                    }
                }
            }
            Ok(())
        }
    }

    fn claude_windows() -> Vec<HWND> {
        let mut windows: Vec<HWND> = Vec::new();
        unsafe {
            let _ = EnumWindows(Some(collect), LPARAM(&mut windows as *mut Vec<HWND> as isize));
        }
        windows
    }

    pub fn bring_forward() {
        let Some(&w) = claude_windows().first() else { return };
        unsafe {
            if IsIconic(w).as_bool() {
                let _ = ShowWindow(w, SW_RESTORE);
            }
            let _ = SetForegroundWindow(w);
        }
    }

    unsafe extern "system" fn collect(h: HWND, list: LPARAM) -> BOOL {
        unsafe {
            if is_claude(h) {
                (*(list.0 as *mut Vec<HWND>)).push(h);
            }
        }
        BOOL(1)
    }

    /// A window of the Claude desktop app. (Claude Code is a `claude.exe` too, but has no window.)
    unsafe fn is_claude(h: HWND) -> bool {
        unsafe {
            let mut class = [0u16; 32];
            let n = GetClassNameW(h, &mut class).max(0) as usize;
            if !IsWindowVisible(h).as_bool() || String::from_utf16_lossy(&class[..n]) != "Chrome_WidgetWin_1" {
                return false;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
            let mut path = [0u16; 1024];
            let mut len = path.len() as u32;
            let named = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len);
            let _ = CloseHandle(process);
            named.is_ok()
                && String::from_utf16_lossy(&path[..len as usize]).to_lowercase().ends_with("\\claude.exe")
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Glance;

    pub fn bring_forward() {}

    pub struct Eyes;

    impl Eyes {
        pub fn new() -> Option<Self> {
            None
        }
        pub fn look(&self) -> Glance {
            Glance::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn at(page: &str, replying: bool) -> Glance {
        Glance { open: true, replying, page: page.into(), ..Glance::default() }
    }

    #[test]
    fn knows_the_buttons_that_matter() {
        assert!(is_stop_button("Stop response"));
        assert!(!is_stop_button("Stop the presses")); // a chat's title in the sidebar
        assert!(is_working_heading("Working · 3"));
        assert!(!is_working_heading("Working · 0"));
        assert!(!is_working_heading("Working"));
        assert!(!is_working_heading("Working3"));
        assert!(!is_working_heading("Working on my essay"));
    }

    #[test]
    fn a_reply_ends_in_a_celebration() {
        let mut f = Follower::default();
        assert_eq!(f.step(&at("/new", false)), None);
        assert_eq!(f.step(&at("/new", true)), Some("thinking"));
        // A new chat gets its own address while the reply streams in
        assert_eq!(f.step(&at("/chat/1", true)), Some("thinking"));
        assert_eq!(f.step(&at("/chat/1", false)), None, "could just be redrawing");
        assert_eq!(f.step(&at("/chat/1", false)), Some("done"));
        assert_eq!(f.step(&at("/chat/1", false)), None);
    }

    #[test]
    fn a_flicker_is_not_the_end() {
        let mut f = Follower::default();
        f.step(&at("/chat/1", true));
        assert_eq!(f.step(&at("/chat/1", false)), None);
        assert_eq!(f.step(&at("/chat/1", true)), Some("thinking"));
        assert_eq!(f.step(&at("/chat/1", false)), None);
    }

    #[test]
    fn looking_away_is_not_finishing() {
        let mut f = Follower::default();
        f.step(&at("/chat/1", true));
        f.step(&at("/chat/2", false));
        assert_eq!(f.step(&at("/chat/2", false)), Some("idle"));
        // Same when the app is closed
        f.step(&at("/chat/1", true));
        f.step(&Glance::default());
        assert_eq!(f.step(&Glance::default()), Some("idle"));
    }

    #[test]
    fn minimized_means_we_cannot_tell() {
        let minimized = Glance { open: true, minimized: true, ..Glance::default() };
        let mut f = Follower::default();
        assert_eq!(f.step(&minimized), None);
        f.step(&at("/chat/1", true));
        for _ in 1..LOOKS_MINIMIZED {
            assert_eq!(f.step(&minimized), None);
        }
        assert_eq!(f.step(&minimized), Some("idle"));
        assert_eq!(f.step(&minimized), None);
        // Back again: still replying, or finished while we couldn't see
        assert_eq!(f.step(&at("/chat/1", true)), Some("thinking"));
        f.step(&minimized);
        assert_eq!(f.step(&at("/chat/1", false)), None);
        assert_eq!(f.step(&at("/chat/1", false)), Some("done"));
    }

    #[test]
    fn a_permission_prompt_needs_you() {
        let mut f = Follower::default();
        f.step(&at("/chat/1", true));
        // The Stop button is gone while the app asks
        let asking = Glance { allow: true, deny: true, ..at("/chat/1", false) };
        assert_eq!(f.step(&asking), Some("waiting"));
        assert_eq!(f.step(&at("/chat/1", true)), Some("thinking"));
        // One of the two on its own could be anything
        let mut f = Follower::default();
        assert_eq!(f.step(&Glance { deny: true, ..at("/chat/1", false) }), None);
    }

    #[test]
    fn a_question_needs_you() {
        let mut f = Follower::default();
        f.step(&at("/chat/1", true));
        assert_eq!(f.step(&Glance { question: true, ..at("/chat/1", false) }), Some("waiting"));
        // Answered, and Claude carries on
        assert_eq!(f.step(&at("/chat/1", true)), Some("thinking"));
        assert!(is_answer_box("Something else"));
        assert!(!is_answer_box("Write a message"));
    }

    #[test]
    fn busy_threads_count_as_working() {
        let mut f = Follower::default();
        let g = Glance { threads: true, ..at("/project/1", false) };
        assert_eq!(f.step(&g), Some("working"));
    }

    #[test]
    fn shows_up_as_a_session_and_goes_away() {
        let live = Live::new(PathBuf::from("/nonexistent"), None);
        assert!(apply(&live, "thinking", 1000));
        assert!(!apply(&live, "thinking", 2000));
        let s = live.dto().session.unwrap();
        assert!(s.app);
        assert_eq!((s.project.as_str(), s.state.as_str(), s.updated_ms), ("the Claude app", "thinking", 2000));
        assert!(live::queue_task(&live, APP_SESSION, "now make it rhyme"));
        assert!(forget(&live));
        assert!(live.dto().session.is_none());
    }
}
