//! "At this pace, when do I hit my limit?" Pure math over the usage percentages Claude Code
//! reports, so it's all unit tested. Times are Unix seconds, like Claude Code's `resets_at`.

use serde::{Deserialize, Serialize};

/// Two reports belong to the same limit window if their reset times are this close.
const SAME_WINDOW: i64 = 30 * 60;

/// How one limit window is measured.
pub struct Limit {
    /// Length of the window.
    window: i64,
    /// Pace is measured over this much recent time.
    lookback: i64,
    /// Don't forecast until the window has been open this long (too little to go on).
    min_age: i64,
    /// Interrupt the user only when the limit is this close.
    warn_within: i64,
}

pub const FIVE_HOUR: Limit =
    Limit { window: 5 * 3600, lookback: 3600, min_age: 15 * 60, warn_within: 45 * 60 };
pub const SEVEN_DAY: Limit =
    Limit { window: 7 * 86400, lookback: 86400, min_age: 12 * 3600, warn_within: 24 * 3600 };

/// The usage reports seen so far in the current window: (time, percent used), only ever rising.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct History {
    resets_at: i64,
    samples: Vec<(i64, f64)>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Forecast {
    /// When the limit runs out at the recent pace. `None` = it lasts until the reset.
    pub runs_out_at: Option<i64>,
    /// It runs out soon enough to be worth interrupting the user.
    pub warn: bool,
}

impl History {
    pub fn record(&mut self, limit: &Limit, now: i64, used: Option<f64>, resets_at: Option<i64>) {
        let (Some(used), Some(resets_at)) = (used, resets_at) else { return };
        if resets_at <= now {
            return; // an old report from a window that's already over
        }
        if (resets_at - self.resets_at).abs() > SAME_WINDOW {
            if resets_at < self.resets_at {
                return; // a session that hasn't heard about the new window yet
            }
            // Every window opens at 0%, so even the first report tells us the average pace so far.
            self.samples = vec![((resets_at - limit.window).min(now), 0.0)];
        }
        self.resets_at = resets_at;
        // Usage never falls inside a window: a lower number is another session's older report.
        if self.samples.last().is_none_or(|(_, last)| used > *last) {
            self.samples.push((now, used));
        }
        // Keep one sample from before the lookback so the pace at its edge is still known.
        let edge = now - limit.lookback;
        while self.samples.len() > 2 && self.samples[1].0 <= edge {
            self.samples.remove(0);
        }
    }

    /// Percent used at time `t`, on a straight line between the reports around it.
    fn used_at(&self, t: i64) -> f64 {
        let Some(&(first_t, first)) = self.samples.first() else { return 0.0 };
        if t <= first_t {
            return first;
        }
        for pair in self.samples.windows(2) {
            let ((t0, u0), (t1, u1)) = (pair[0], pair[1]);
            if t <= t1 {
                return u0 + (u1 - u0) * (t - t0) as f64 / (t1 - t0).max(1) as f64;
            }
        }
        self.samples.last().map(|s| s.1).unwrap_or(first)
    }

    /// `None` when there's no current window or it's too early to say.
    pub fn forecast(&self, limit: &Limit, now: i64) -> Option<Forecast> {
        if self.resets_at <= now {
            return None;
        }
        let used = self.samples.last()?.1;
        if used >= 100.0 {
            return Some(Forecast { runs_out_at: Some(now), warn: true });
        }
        let opened = self.resets_at - limit.window;
        if now - opened < limit.min_age {
            return None;
        }
        let from = (now - limit.lookback).max(opened);
        let gained = used - self.used_at(from);
        let lasts = Forecast { runs_out_at: None, warn: false };
        if gained <= 0.0 {
            return Some(lasts);
        }
        let left = (100.0 - used) * (now - from) as f64 / gained;
        if left >= (self.resets_at - now) as f64 {
            return Some(lasts);
        }
        let left = left as i64;
        Some(Forecast { runs_out_at: Some(now + left), warn: left <= limit.warn_within })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPEN: i64 = 1_000_000;
    const RESET: i64 = OPEN + 5 * 3600;

    fn at(min: i64) -> i64 {
        OPEN + min * 60
    }

    fn history(reports: &[(i64, f64)]) -> History {
        let mut h = History::default();
        for (min, used) in reports {
            h.record(&FIVE_HOUR, at(*min), Some(*used), Some(RESET));
        }
        h
    }

    #[test]
    fn steady_pace_that_runs_out() {
        // 40% per hour: 80% at 2h, so the last 20% takes 30 minutes.
        let f = history(&[(60, 40.0), (120, 80.0)]).forecast(&FIVE_HOUR, at(120)).unwrap();
        assert_eq!(f.runs_out_at, Some(at(150)));
        assert!(f.warn);
    }

    #[test]
    fn running_out_later_is_shown_but_does_not_interrupt() {
        let f = history(&[(60, 30.0)]).forecast(&FIVE_HOUR, at(60)).unwrap();
        assert_eq!(f.runs_out_at, Some(at(200)));
        assert!(!f.warn);
    }

    #[test]
    fn slow_pace_lasts_until_the_reset() {
        let f = history(&[(60, 10.0), (120, 20.0)]).forecast(&FIVE_HOUR, at(120)).unwrap();
        assert_eq!(f, Forecast { runs_out_at: None, warn: false });
    }

    #[test]
    fn a_break_calms_the_forecast() {
        let h = history(&[(60, 80.0)]);
        assert!(h.forecast(&FIVE_HOUR, at(60)).unwrap().warn);
        assert_eq!(h.forecast(&FIVE_HOUR, at(125)).unwrap().runs_out_at, None, "nothing used for an hour");
    }

    #[test]
    fn first_report_late_in_the_window_uses_the_average_so_far() {
        // Scuttle starts 3h in and sees 60%: 20% per hour, not 60% all at once.
        assert_eq!(history(&[(180, 60.0)]).forecast(&FIVE_HOUR, at(180)).unwrap().runs_out_at, None);
    }

    #[test]
    fn too_early_to_say() {
        assert_eq!(history(&[(5, 4.0)]).forecast(&FIVE_HOUR, at(5)), None);
        assert_eq!(History::default().forecast(&FIVE_HOUR, at(5)), None);
    }

    #[test]
    fn older_reports_from_other_sessions_are_ignored() {
        let h = history(&[(60, 40.0), (61, 25.0), (120, 80.0)]);
        assert_eq!(h, history(&[(60, 40.0), (120, 80.0)]));
        let mut h = h;
        let before = h.clone();
        h.record(&FIVE_HOUR, at(121), Some(99.0), Some(RESET - 5 * 3600 + 7300)); // earlier window
        assert_eq!(h, before);
    }

    #[test]
    fn a_new_window_starts_over() {
        let mut h = history(&[(240, 95.0)]);
        let reset2 = RESET + 5 * 3600;
        h.record(&FIVE_HOUR, at(330), Some(5.0), Some(reset2));
        assert_eq!(h.forecast(&FIVE_HOUR, at(330)).unwrap().runs_out_at, None);
        assert_eq!(h.forecast(&FIVE_HOUR, reset2), None, "window over");
    }

    #[test]
    fn hitting_the_limit_warns_at_once() {
        let f = history(&[(10, 100.0)]).forecast(&FIVE_HOUR, at(10)).unwrap();
        assert_eq!(f, Forecast { runs_out_at: Some(at(10)), warn: true });
    }

    #[test]
    fn weekly_limit() {
        let mut h = History::default();
        let reset = OPEN + 7 * 86400;
        h.record(&SEVEN_DAY, OPEN + 2 * 86400, Some(50.0), Some(reset));
        let f = h.forecast(&SEVEN_DAY, OPEN + 2 * 86400).unwrap();
        assert_eq!(f.runs_out_at, Some(OPEN + 4 * 86400));
        assert!(!f.warn, "two days away");
    }
}
