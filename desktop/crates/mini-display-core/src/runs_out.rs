// Derived from CodexBar (MIT, (c) 2026 Peter Steinberger), UsagePace.swift and UsagePaceText.swift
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

impl RunsOut {
    /// Account-list field `o`. A positive value tells the board to draw
    /// an amber forecast, including when less than a minute remains.
    pub fn board_minutes(self) -> Option<i64> {
        match self {
            Self::LimitReached => Some(0),
            Self::In(secs) => Some(crate::payload::minutes_left(secs).max(1)),
            Self::OnPace => None,
        }
    }
}

/// A single calculation for the board tick, the projection and both Mac views.
/// A tick can be meaningful before there is enough history for a forecast.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WindowMetrics {
    /// Percentage of the window elapsed, rounded for the pace tick.
    pub expected: Option<u32>,
    /// Projection after the initial 3% of the window.
    pub forecast: Option<RunsOut>,
    /// Average percentage points per hour, only while forecasting.
    pub per_hour: Option<f64>,
}

/// Inputs are the measured percentage, reset and observation in Unix seconds,
/// and the duration of this particular limit.
pub fn metrics(used: u32, reset: Option<i64>, now: i64, duration: i64) -> WindowMetrics {
    let mut result = WindowMetrics::default();
    if used >= 100 {
        result.forecast = Some(RunsOut::LimitReached);
    }
    let Some(left) = reset.and_then(|t| t.checked_sub(now)).filter(|l| (1..=duration).contains(l)) else {
        return result;
    };
    let elapsed = duration - left;
    // Round the displayed tick once, but use exact elapsed time for the
    // forecast threshold and exhaustion. A tie with reset isn't a warning.
    let hundredths = i128::from(elapsed) * 100;
    let length = i128::from(duration);
    result.expected = Some(((hundredths + length / 2) / length) as u32);
    if hundredths >= 3 * length && used < 100 {
        result.per_hour = Some(3600. * f64::from(used) / elapsed as f64);
        result.forecast = Some(if i128::from(used) * length > hundredths {
            RunsOut::In((hundredths / i128::from(used)) as i64 - elapsed)
        } else {
            RunsOut::OnPace
        });
    }
    result
}

/// Weekly metrics for the account list and the desktop snapshot.
pub fn weekly(w: &Window, now: i64) -> WindowMetrics {
    metrics(w.pct, w.resets_at.map(|t| t.timestamp()), now, WEEK_SECS)
}

/// Wording uses the same rounded tick as the meter, including the ±1 deadband.
pub fn pace_label(delta: i32) -> String {
    match delta {
        -1..=1 => "On pace".into(),
        2.. => format!("{delta}% over pace"),
        _ => format!("{}% under pace", delta.unsigned_abs()),
    }
}

/// The signed difference from the displayed tick, plus the exact projection.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Pace {
    /// Actual minus expected percentage points.
    pub delta: f64,
    /// Signed intensity, from -3 (far under) through 0 to 3 (far over).
    pub stage: i8,
    /// Forecast before the reset or sufficient allowance.
    pub out: RunsOut,
}
impl Pace {
    /// Human-readable pace including the projected duration.
    pub fn describe(self) -> String {
        let left = pace_label(self.delta.round() as i32);
        let right = match self.out {
            RunsOut::OnPace => "lasts until reset".into(),
            x => label(x),
        };
        format!("{left} · {right}")
    }
}
/// Session (18,000 s), weekly or scoped pace, after 3% of the window.
pub fn pace(w: &Window, now: i64, seconds: i64) -> Option<Pace> {
    let m = metrics(w.pct, w.resets_at.map(|at| at.timestamp()), now, seconds);
    let out = m.forecast.filter(|f| *f != RunsOut::LimitReached)?;
    let delta = f64::from(w.pct) - f64::from(m.expected?);
    let stage = [1., 6., 12.].into_iter().filter(|n| delta.abs() > *n).count() as i8 * if delta < 0. { -1 } else { 1 };
    Some(Pace { delta, stage, out })
}
/// The weekly projection, if the window is known and old enough.
pub fn runs_out(week: &Window, now: DateTime<Utc>) -> Option<RunsOut> {
    weekly(week, now.timestamp()).forecast
}

/// The app's words for it: "limit reached", "on pace", "out in 12h",
/// "out in 1d 3h", "out in 40m".
pub fn label(r: RunsOut) -> String {
    match r {
        RunsOut::LimitReached => "limit reached".into(),
        RunsOut::OnPace => "on pace".into(),
        RunsOut::In(secs) => {
            let mins = crate::payload::minutes_left(secs);
            if mins == 0 {
                return "out in <1m".into();
            }
            let (d, h, m) = (mins / 1440, mins % 1440 / 60, mins % 60);
            if d > 0 {
                if h > 0 {
                    format!("out in {d}d {h}h")
                } else {
                    format!("out in {d}d")
                }
            } else if h > 0 {
                if m == 0 {
                    format!("out in {h}h")
                } else {
                    format!("out in {h}h {m}m")
                }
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
    fn wording_and_forecast_use_the_same_window_but_different_precision() {
        for (delta, words) in
            [(-2, "2% under pace"), (-1, "On pace"), (0, "On pace"), (1, "On pace"), (2, "2% over pace")]
        {
            assert_eq!(pace_label(delta), words);
        }
        let early = metrics(4, Some(WEEK_SECS), 3600, WEEK_SECS);
        assert_eq!((early.expected, early.forecast, early.per_hour), (Some(1), None, None));
        assert_eq!(metrics(10, Some(200), 5, 200).forecast, None);
        assert_eq!(metrics(10, Some(200), 6, 200).forecast, Some(RunsOut::In(54)));
        assert_eq!(metrics(0, Some(200), 6, 200).forecast, Some(RunsOut::OnPace));
        let half = metrics(51, Some(WEEK_SECS), WEEK_SECS / 2, WEEK_SECS);
        assert!(matches!(half.forecast, Some(RunsOut::In(_))));
        assert_eq!(half.per_hour, Some(51. / 84.));
        assert_eq!(metrics(50, Some(18000), 9000, 18000).forecast, Some(RunsOut::OnPace));
    }

    #[test]
    fn expected_mid_window() {
        assert_eq!(weekly(&week(10, WEEK_SECS / 2), now().timestamp()).expected, Some(50));
        assert_eq!(weekly(&week(10, WEEK_SECS), now().timestamp()).expected, Some(0));
        assert_eq!(weekly(&week(10, 1), now().timestamp()).expected, Some(100));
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
        assert_eq!(label(RunsOut::In(4 * 3600 + 32 * 60)), "out in 4h 32m");
        assert_eq!(label(RunsOut::In(27 * 3600)), "out in 1d 3h");
        assert_eq!(label(RunsOut::In(48 * 3600)), "out in 2d");
        assert_eq!(label(RunsOut::In(40 * 60)), "out in 40m");
        assert_eq!(label(RunsOut::OnPace), "on pace");
        assert_eq!(label(RunsOut::LimitReached), "limit reached");
    }

    #[test]
    fn a_short_forecast_never_rounds_up_or_claims_the_limit_was_reached() {
        assert_eq!(label(RunsOut::In(59)), "out in <1m");
        assert_eq!(RunsOut::In(59).board_minutes(), Some(1), "zero means limit reached");
        assert_eq!(label(RunsOut::In(119)), "out in 1m");
        assert_eq!(label(RunsOut::In(3599)), "out in 59m");
        assert_eq!(label(RunsOut::In(86399)), "out in 23h 59m");
    }

    #[test]
    fn unknown_without_reset_time() {
        let w = Window { pct: 50, resets_at: None };
        assert_eq!(weekly(&w, now().timestamp()).expected, None);
        assert_eq!(runs_out(&w, now()), None);
        assert_eq!(weekly(&week(50, -10), now().timestamp()).expected, None, "a reset in the past");
    }
}
