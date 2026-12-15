//! The weekly meter's pace (board v2, CodexBar style): where the bar should
//! be by now (the red tick) and, from the week's use so far, when it would
//! run out. Both from the weekly window alone: `rate = used / elapsed`,
//! `out in = (100 - used) / rate`, and "on pace" when that lands after the
//! reset.

use chrono::{DateTime, Utc};

use crate::usage::Window;

/// A weekly window's length.
pub const WEEK_SECS: i64 = 7 * 24 * 3600;

/// When the week would run out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunsOut {
    /// It's at (or over) 100 %.
    LimitReached,
    /// At this rate it lasts until the reset.
    OnPace,
    /// It runs out in this many seconds.
    In(i64),
}

fn elapsed_secs(week: &Window, now: DateTime<Utc>) -> Option<i64> {
    let left = (week.resets_at? - now).num_seconds();
    if left <= 0 || left > WEEK_SECS {
        return None;
    }
    Some(WEEK_SECS - left)
}

/// The share of the week gone by now, as a percent (0–100): where the pace
/// tick goes. `None` without a reset time (or one that's passed).
pub fn expected_pct(week: &Window, now: DateTime<Utc>) -> Option<u32> {
    let elapsed = elapsed_secs(week, now)?;
    Some(((elapsed * 100 + WEEK_SECS / 2) / WEEK_SECS) as u32)
}

/// When the week runs out at its rate so far. `None` when that can't be
/// told (no reset time, or the week has only just begun with nothing used).
pub fn runs_out(week: &Window, now: DateTime<Utc>) -> Option<RunsOut> {
    if week.pct >= 100 {
        return Some(RunsOut::LimitReached);
    }
    let elapsed = elapsed_secs(week, now)?;
    let left = WEEK_SECS - elapsed;
    if week.pct == 0 {
        return Some(RunsOut::OnPace);
    }
    if elapsed < 60 {
        return None;
    }
    // Seconds to use the remaining percent at pct/elapsed per second.
    let secs = (i64::from(100 - week.pct) * elapsed) / i64::from(week.pct);
    Some(if secs >= left { RunsOut::OnPace } else { RunsOut::In(secs) })
}

/// The app's words for it: "limit reached", "on pace", "out in 12h",
/// "out in 1d 3h", "out in 40m".
pub fn label(r: RunsOut) -> String {
    match r {
        RunsOut::LimitReached => "limit reached".into(),
        RunsOut::OnPace => "on pace".into(),
        RunsOut::In(secs) => {
            let mins = (secs.max(0) + 59) / 60;
            let (d, h, m) = (mins / 1440, mins % 1440 / 60, mins % 60);
            if d > 0 {
                if h > 0 {
                    format!("out in {d}d {h}h")
                } else {
                    format!("out in {d}d")
                }
            } else if h > 0 {
                format!("out in {h}h")
            } else {
                format!("out in {m}m")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 14, 12, 0, 0).unwrap()
    }

    fn week(pct: u32, left_secs: i64) -> Window {
        Window { pct, resets_at: Some(now() + chrono::Duration::seconds(left_secs)) }
    }

    #[test]
    fn expected_mid_window() {
        assert_eq!(expected_pct(&week(10, WEEK_SECS / 2), now()), Some(50));
        assert_eq!(expected_pct(&week(10, WEEK_SECS), now()), Some(0));
        assert_eq!(expected_pct(&week(10, 1), now()), Some(100));
    }

    #[test]
    fn limit_reached_at_100() {
        assert_eq!(runs_out(&week(100, 3600), now()), Some(RunsOut::LimitReached));
        assert_eq!(runs_out(&week(130, 3600), now()), Some(RunsOut::LimitReached));
    }

    #[test]
    fn on_pace_when_after_reset() {
        // Half the week gone, 40 % used: the rest lasts past the reset.
        assert_eq!(runs_out(&week(40, WEEK_SECS / 2), now()), Some(RunsOut::OnPace));
        assert_eq!(runs_out(&week(0, WEEK_SECS / 2), now()), Some(RunsOut::OnPace));
    }

    #[test]
    fn in_hours() {
        // Half the week gone (84 h), 80 % used: 20 % more at 80 %/84 h is 21 h.
        let r = runs_out(&week(80, WEEK_SECS / 2), now());
        assert_eq!(r, Some(RunsOut::In(21 * 3600)));
        assert_eq!(label(r.unwrap()), "out in 21h");
        assert_eq!(label(RunsOut::In(27 * 3600)), "out in 1d 3h");
        assert_eq!(label(RunsOut::In(48 * 3600)), "out in 2d");
        assert_eq!(label(RunsOut::In(40 * 60)), "out in 40m");
        assert_eq!(label(RunsOut::OnPace), "on pace");
        assert_eq!(label(RunsOut::LimitReached), "limit reached");
    }

    #[test]
    fn unknown_without_reset_time() {
        let w = Window { pct: 50, resets_at: None };
        assert_eq!(expected_pct(&w, now()), None);
        assert_eq!(runs_out(&w, now()), None);
        assert_eq!(expected_pct(&week(50, -10), now()), None, "a reset in the past");
    }
}
