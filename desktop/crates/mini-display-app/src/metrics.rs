//! Shared presentation for the weekly meter in the panel and on Usage.
use crate::{
    ipc::{AccountRowSnap, StatusSnapshot},
    ui::theme::{meter_parts, MeterState},
};
use mini_display_core::{
    runs_out::{self, RunsOut, WEEK_SECS},
    usage::{fable_reaches_week, FABLE_WEEKLY_SHARE_PCT},
};

pub(crate) const FABLE_INK: u32 = 0x9775C7;

/// Normalized time and usage coordinates. Only actual readings go in the solid line.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Curve {
    pub points: Vec<[f64; 2]>,
    pub projection: Option<[f64; 2]>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Metrics {
    pub state: MeterState,
    pub caption_state: MeterState,
    pub caption: String,
    pub brief: String,
    pub pace: String,
    pub out: String,
    pub rate: String,
    pub out_note: &'static str,
    pub rate_note: &'static str,
    pub expected: Option<u32>,
    pub delta: Option<i32>,
    pub fable: Option<f64>,
    pub curve: Curve,
}

fn duration(seconds: i64) -> String {
    runs_out::label(RunsOut::In(seconds)).trim_start_matches("out in ").to_owned()
}

/// The ceiling is present for a measured zero, absent for a missing limit.
pub(crate) fn overlay(week: u32, wf: u32, show_used: bool) -> f64 {
    let (fill, _) = meter_parts(Some(week), None, show_used);
    let share = f64::from(wf.min(100) * FABLE_WEEKLY_SHARE_PCT) / 10_000.;
    if wf > 0 && fable_reaches_week(wf, week) {
        (f64::from(week) / 100.).min(fill)
    } else {
        share.min(fill)
    }
}

impl Metrics {
    pub fn new(s: &StatusSnapshot, a: &AccountRowSnap, now: i64, period: i64, show_used: bool) -> Self {
        let detail = s.usage.limits.get(&a.folder);
        let has_period = detail.is_none_or(|d| d.spend_period.is_none());
        let measured = a.pct.filter(|_| !a.stale && has_period);
        let m = measured.map(|p| runs_out::metrics_since(p, a.resets_at, now, period, a.since)).unwrap_or_default();
        let state = match (a.pct, m.forecast) {
            (None, _) => MeterState::Missing,
            (Some(100..), _) => MeterState::Limit,
            (_, Some(RunsOut::In(_))) => MeterState::RunningOut,
            _ => MeterState::Normal,
        };
        let expected = m.expected.or(a.expected);
        let delta = measured.zip(expected).map(|(p, e)| p.min(100) as i32 - e.min(100) as i32);
        let pace = match state {
            MeterState::Limit if !a.stale => "Hit limit".into(),
            _ => delta.map_or_else(
                || "—".into(),
                |d| match d.cmp(&0) {
                    std::cmp::Ordering::Greater => format!("+{d}%"),
                    std::cmp::Ordering::Less => format!("−{}%", d.unsigned_abs()),
                    _ => "0%".into(),
                },
            ),
        };
        let average = if a.since.is_some() { "average since it reset" } else { "average this window" };
        let (out, out_note, rate_note) = match m.forecast {
            Some(RunsOut::In(t)) => (duration(t), "before the reset", average),
            Some(RunsOut::OnPace) => ("After reset".into(), "at this pace", average),
            _ if a.stale || matches!(state, MeterState::Missing | MeterState::Limit) || !has_period => {
                ("—".into(), "", "")
            }
            _ => ("Too early".into(), "needs a few hours of use", "window just started"),
        };
        let rate = m.per_hour.map_or_else(|| "—".into(), |rate| format!("{rate:.1}%/h"));
        let mut caption_state = state;
        let mut brief = if a.stale {
            a.last_update(now)
        } else {
            match state {
                MeterState::Missing => "Waiting for usage".into(),
                MeterState::Limit => "Limit reached".into(),
                _ => delta.map_or_else(|| "Too early".into(), runs_out::pace_label),
            }
        };
        if a.unlimited() && !a.stale {
            brief.clear()
        } else if a.provider == mini_display_core::usage::Provider::Copilot
            && a.pct.is_none()
            && s.errors.iter().any(|e| e.dir == a.folder)
        {
            brief = "Can’t read usage".into();
        }
        if (a.stale || a.pct.is_none()) && s.signed_out(a) {
            brief = "Signed out".into();
        }
        let mut caption = if let Some(RunsOut::In(t)) = m.forecast {
            format!("{brief} · {}", runs_out::label(RunsOut::In(t)))
        } else {
            brief.clone()
        };
        let fable = a
            .pct
            .filter(|&w| {
                w < 100 && a.provider == mini_display_core::usage::Provider::Claude && period == WEEK_SECS && has_period
            })
            .and_then(|week| {
                let f = detail?.other.iter().find(|l| l.name == "Fable")?;
                let warning = match runs_out::metrics_since(f.used, f.reset, now, WEEK_SECS, f.since).forecast {
                    Some(RunsOut::LimitReached) => Some((MeterState::Limit, "Fable used up".into())),
                    Some(RunsOut::In(t)) if !matches!(m.forecast, Some(RunsOut::In(w)) if w <= t) => {
                        Some((MeterState::RunningOut, format!("Fable out in {}", duration(t))))
                    }
                    _ => None,
                };
                if let Some((ink, line)) = warning.filter(|_| !a.stale) {
                    caption_state = ink;
                    brief = line.clone();
                    caption = line;
                }
                Some(overlay(week, f.used, show_used))
            });
        let mut curve = Curve::default();
        if let (Some(end), Some(pct)) = (a.resets_at.filter(|_| has_period), a.pct) {
            let start = end.saturating_sub(period);
            let position = |at: i64| (at.saturating_sub(start) as f64 / period as f64).clamp(0., 1.);
            for &(at, used) in &a.samples {
                if (start..end).contains(&at) && at <= now {
                    curve.points.push([position(at), f64::from(used.min(100)) / 100.]);
                }
            }
            if let Some(at) = a.read_at.filter(|t| (start..end).contains(t) && *t <= now) {
                let point = [position(at), f64::from(pct.min(100)) / 100.];
                if curve.points.last().is_none_or(|last| last[0] < point[0]) {
                    curve.points.push(point);
                }
            }
            // Ignore subpixel motion. Rebuilding AppKit buttons on every
            // timer tick loses hover and focus.
            curve.projection = match m.forecast {
                Some(RunsOut::In(t)) => Some([position(now.saturating_add(t)), 1.]),
                Some(RunsOut::OnPace) => m.per_hour.map(|r| {
                    let left = end.saturating_sub(now) as f64 / 3600.;
                    [1., ((f64::from(pct) + r * left) / 100.).min(1.)]
                }),
                _ => None,
            }
            .map(|[x, y]| [(x * 600.).round() / 600., (y * 80.).round() / 80.]);
        }
        Self {
            state,
            caption_state,
            caption,
            brief,
            pace,
            out,
            rate,
            out_note,
            rate_note,
            expected,
            delta,
            fable,
            curve,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_signed_out_account_says_so_instead_of_its_age() {
        let mut a = AccountRowSnap { pct: Some(9), stale: true, read_at: Some(0), ..Default::default() };
        a.folder = "/w".into();
        let mut s = StatusSnapshot::default();
        let brief = |s: &StatusSnapshot, a: &AccountRowSnap| Metrics::new(s, a, NOW, WEEK_SECS, true).brief;
        assert!(brief(&s, &a).starts_with("Updated "));
        let message = mini_display_core::usage::UsageError::NotLoggedIn("".into()).user_message(None);
        s.errors = vec![crate::ipc::AccountError { dir: "/w".into(), message, retrying: false }];
        assert_eq!(brief(&s, &a), "Signed out");
        a.pct = None;
        a.stale = false;
        assert_eq!(brief(&s, &a), "Signed out");
        a.pct = Some(9);
        assert_ne!(brief(&s, &a), "Signed out", "fresh numbers");
    }
    #[test]
    fn an_extra_reset_restarts_the_average() {
        let hour = 3600;
        let mut a = AccountRowSnap { pct: Some(52), resets_at: Some(WEEK_SECS), ..Default::default() };
        let now = WEEK_SECS - 36 * hour;
        let new = |a: &AccountRowSnap| Metrics::new(&StatusSnapshot::default(), a, now, WEEK_SECS, true);
        assert_eq!((new(&a).out.as_str(), new(&a).delta), ("After reset", Some(-27)));
        a.since = Some(now - 8 * hour);
        let m = new(&a);
        assert_eq!((m.state, m.delta, m.out.as_str()), (MeterState::RunningOut, Some(34), "7h 23m"));
        assert_eq!((m.rate.as_str(), m.rate_note), ("6.5%/h", "average since it reset"));
        a.pct = Some(9);
        let y = new(&a).curve.projection.unwrap();
        assert_eq!(y, [1., 0.5], "9 % and 40 more by the reset");
    }
    use mini_display_core::summary::Limit;
    const NOW: i64 = WEEK_SECS / 2;
    fn sample(used: u32, wf: Option<u32>, codex: bool) -> Metrics {
        let mut s = StatusSnapshot::default();
        let a = AccountRowSnap {
            pct: Some(used),
            resets_at: Some(WEEK_SECS),
            provider: if codex {
                mini_display_core::usage::Provider::Codex
            } else {
                mini_display_core::usage::Provider::Claude
            },
            ..Default::default()
        };
        if let Some(w) = wf {
            s.usage.limits.entry(a.folder.clone()).or_default().other.push(Limit {
                since: None,
                name: "Fable".into(),
                used: w,
                reset: Some(WEEK_SECS),
                expected: Some(50),
                pace: None,
            });
        }
        Metrics::new(&s, &a, NOW, WEEK_SECS, true)
    }
    #[test]
    fn fable_tracks_only_measured_eligible_claude_weeks() {
        assert_eq!(sample(40, None, false).fable, None);
        assert_eq!(sample(40, Some(0), false).fable, Some(0.));
        assert_eq!(sample(100, Some(90), false).fable, None);
        assert_eq!(sample(40, Some(70), true).fable, None);
        assert_eq!(overlay(60, 60, true), 0.30);
        assert_eq!(overlay(31, 61, true), 0.31);
        assert_eq!(overlay(31, 59, true), 0.31);
        assert_eq!(overlay(31, 58, true), 0.29);
        assert_eq!(overlay(30, 99, true), 0.30);
        assert_eq!(overlay(98, 60, false), 0.02);
    }
    #[test]
    fn fable_changes_only_the_caption_when_it_runs_out_first() {
        let f = sample(49, Some(80), false);
        assert_eq!(f.caption, "Fable out in 21h");
        assert_eq!((f.state, f.caption_state), (MeterState::Normal, MeterState::RunningOut));
        let f = sample(50, Some(100), false);
        assert_eq!(f.brief, "Fable used up");
        assert_eq!((f.state, f.caption_state), (MeterState::Normal, MeterState::Limit));
        assert_eq!(sample(100, Some(100), false).caption, "Limit reached");
        assert_eq!(sample(80, Some(60), false).caption, "30% over pace · out in 21h");
        assert_eq!(sample(49, None, false).caption, "On pace");
        assert_eq!(sample(48, None, false).caption, "2% under pace");
        assert_eq!(sample(47, None, false).pace, "−3%");
        assert_eq!(sample(51, None, false).brief, "On pace");
    }
    #[test]
    fn early_windows_do_not_project_or_invent_measurements() {
        let a = AccountRowSnap { pct: Some(4), read_at: Some(3600), resets_at: Some(WEEK_SECS), ..Default::default() };
        let s = StatusSnapshot::default();
        let early = Metrics::new(&s, &a, 3600, WEEK_SECS, true);
        assert_eq!((&*early.pace, &*early.out, &*early.rate), ("+3%", "Too early", "—"));
        assert_eq!(early.curve.projection, None);
        assert_eq!(early.curve.points.len(), 1);
        assert_eq!(early.state, MeterState::Normal);
        let late = sample(80, None, false);
        assert_eq!((&*late.out, &*late.rate), ("21h", "1.0%/h"));
        assert_eq!(late.curve.projection, Some([0.625, 1.]));
        let safe = sample(40, None, false);
        assert_eq!(safe.out, "After reset");
        assert_eq!(safe.curve.projection, Some([1., 0.8]));
    }
}
