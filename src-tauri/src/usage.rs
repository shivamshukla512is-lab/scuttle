//! Plan usage without a terminal: ask Claude Code itself.
//!
//! In a terminal, Claude Code reports your limits through the status line. The desktop app doesn't
//! share them, but `claude -p /usage` prints them. It's a built-in command, so it doesn't send
//! Claude a message or use up any of your limit. We load no settings, plugins or MCP servers, so it
//! doesn't run anyone's hooks (ours included) either.

use crate::claude::Usage;
use crate::live::{self, Live};
use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const CHECK_EVERY: Duration = Duration::from_secs(15);
/// Numbers newer than this are fine as they are, whoever they came from.
const FRESH_MS: u64 = 3 * 60 * 1000;
/// Only ask while Claude has been in use this recently.
const IN_USE_MS: u64 = 10 * 60 * 1000;
const RETRY: Duration = Duration::from_secs(10 * 60);
const TIMEOUT: Duration = Duration::from_secs(20);

/// Claude Code's own installer puts it in `.local\bin`; npm puts it somewhere on the PATH.
fn find_claude(home: &Path) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd"] } else { &["claude"] };
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::iter::once(home.join(".local").join("bin"))
        .chain(std::env::split_paths(&path).filter(|d| d.is_absolute()))
        .flat_map(|dir| names.iter().map(move |n| dir.join(n)))
        .find(|p| p.is_file())
}

fn ask(claude: &Path) -> Option<String> {
    let mut cmd = Command::new(claude);
    cmd.args(["-p", "/usage", "--setting-sources", "", "--strict-mcp-config", "--no-session-persistence"])
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = out.read_to_string(&mut text);
        text
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return reader.join().ok(),
            Ok(None) if started.elapsed() < TIMEOUT => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Read lines like
/// `Current session: 1% used · 28m of 5h · resets Dec 23, 12:10am (America/New_York)`.
pub fn parse(text: &str, now: NaiveDateTime) -> Option<Usage> {
    let limit = |label: &str| {
        let line = text.lines().find_map(|l| l.trim().strip_prefix(label))?;
        let (_, rest) = line.split_once(':')?;
        let used = rest.trim_start().split_once('%')?.0.parse::<f64>().ok()?;
        let resets = rest
            .split_once("resets ")
            .and_then(|(_, when)| reset_time(when.split(" (").next()?.trim(), now))
            .and_then(|t| t.and_local_timezone(Local).earliest())
            .map(|t: DateTime<Local>| t.timestamp());
        Some((used, resets))
    };
    let five_hour = limit("Current session");
    let week = limit("Current week (all models)");
    (five_hour.is_some() || week.is_some()).then(|| Usage {
        five_hour_used: five_hour.map(|l| l.0),
        five_hour_resets: five_hour.and_then(|l| l.1),
        seven_day_used: week.map(|l| l.0),
        seven_day_resets: week.and_then(|l| l.1),
        ..Usage::default()
    })
}

/// "Dec 23, 12:10am", "Dec 27, 5am" or just "11pm": the next time it's that o'clock.
fn reset_time(when: &str, now: NaiveDateTime) -> Option<NaiveDateTime> {
    let (date, clock) = match when.split_once(", ") {
        Some((date, clock)) => (Some(date), clock),
        None => (None, when),
    };
    let clock = if clock.contains(':') {
        clock.to_string()
    } else {
        // chrono wants minutes: "5am" → "5:00am"
        let hour = clock.trim_end_matches(|c: char| !c.is_ascii_digit());
        format!("{hour}:00{}", &clock[hour.len()..])
    };
    let time = NaiveTime::parse_from_str(&clock, "%I:%M%P").ok()?;
    let Some(date) = date else {
        let today = now.date().and_time(time);
        return Some(if today > now { today } else { today + chrono::Duration::days(1) });
    };
    // No year given. A reset is at most a week away, so in late December "Jan 2" is next year.
    let in_year = |y: i32| NaiveDate::parse_from_str(&format!("{date} {y}"), "%b %d %Y").ok();
    let this_year = in_year(now.year())?;
    let day = if this_year < now.date() - chrono::Duration::days(180) { in_year(now.year() + 1)? } else { this_year };
    Some(day.and_time(time))
}

/// Keep the limits up to date while Claude is in use and the status line isn't doing it.
pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let Ok(home) = app.path().home_dir() else { return };
        let mut failed: Option<Instant> = None;
        loop {
            std::thread::sleep(CHECK_EVERY);
            let live = app.state::<Live>();
            if failed.is_some_and(|t| t.elapsed() < RETRY) || !live.wants_usage(live::now_ms(), FRESH_MS, IN_USE_MS) {
                continue;
            }
            let usage = find_claude(&home)
                .and_then(|claude| ask(&claude))
                .and_then(|text| parse(&text, Local::now().naive_local()));
            match usage {
                Some(u) => {
                    failed = None;
                    live.set_usage(u, live::now_ms());
                    live::emit(&app);
                }
                // Not installed, signed out, or no plan limits
                None => failed = Some(Instant::now()),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }

    fn epoch(s: &str) -> Option<i64> {
        Some(at(s).and_local_timezone(Local).earliest().unwrap().timestamp())
    }

    #[test]
    fn reads_what_claude_code_prints() {
        // Copied from Claude Code 2.1.356
        let text = "You are currently using your subscription to power your Claude Code usage\n\n\
            Current session: 1% used · 28m of 5h · resets Dec 23, 12:10am (America/New_York)\n\
            Current week (all models): 5% used · day 3 of 7 · resets Dec 27, 5am (America/New_York)\n\n\
            What's contributing to your usage?\n  83%  Start fresh when you switch tasks";
        let u = parse(text, at("2026-12-22 19:38")).unwrap();
        assert_eq!((u.five_hour_used, u.seven_day_used), (Some(1.0), Some(5.0)));
        assert_eq!(u.five_hour_resets, epoch("2026-12-23 00:10"));
        assert_eq!(u.seven_day_resets, epoch("2026-12-27 05:00"));
    }

    #[test]
    fn copes_with_missing_pieces() {
        let now = at("2026-12-22 19:38");
        let u = parse("Current session: 0% used", now).unwrap();
        assert_eq!((u.five_hour_used, u.five_hour_resets, u.seven_day_used), (Some(0.0), None, None));
        assert!(parse("Total cost: $0.00", now).is_none());
        assert!(parse("", now).is_none());
    }

    #[test]
    fn reset_times() {
        let now = at("2026-12-30 21:00");
        assert_eq!(reset_time("Jan 2, 5am", now), Some(at("2027-01-02 05:00")));
        assert_eq!(reset_time("11:30pm", now), Some(at("2026-12-30 23:30")));
        assert_eq!(reset_time("2am", now), Some(at("2026-12-31 02:00")));
        assert_eq!(reset_time("Dec 31, 12pm", now), Some(at("2026-12-31 12:00")));
        assert_eq!(reset_time("soon", now), None);
    }
}
