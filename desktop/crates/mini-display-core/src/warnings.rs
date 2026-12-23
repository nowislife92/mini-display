// Derived from CodexBar (MIT, (c) 2026 Peter Steinberger), UsageStore+QuotaWarnings.swift and UsageStore+LimitResetCelebration.swift
//! Persistent per-folder, per-lane observations. Replays and failed polls never enter this detector.
use crate::{
    runs_out::{self, Restart, RunsOut},
    usage::{Provider, UsageReading},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
/// What happened on the latest live reading.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub enum Notice {
    /// Percentage used crossed 80 or 95.
    Threshold(u8),
    /// At this pace the window will run out early.
    Forecast,
    /// A previously depleted window became available.
    Back,
}
/// One event for the UI and the board.
#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Stable account identifier.
    pub folder: PathBuf,
    /// Session, week or a model name.
    pub lane: String,
    /// Event type.
    pub notice: Notice,
    /// Unix seconds.
    pub at: i64,
}
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Lane {
    plan: Option<String>,
    candidate: Option<i64>,
    posted: Option<i64>,
    at: i64,
    end: Option<i64>,
    highest: u8,
    forecast: bool,
    depleted: bool,
    low: bool,
    recovery: u8,
    above: bool,
    /// The extra reset the forecast counts from now.
    since: Option<i64>,
    /// The one the warnings last started over for.
    rearmed: Option<i64>,
}
/// State survives daemon restarts.
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Warnings(BTreeMap<PathBuf, BTreeMap<String, Lane>>);
impl Warnings {
    /// Record Copilot only for the Mac notification outbox. Never enters the device event queue.
    pub fn observe_copilot(&mut self, m: &crate::copilot::Monthly, now: i64) -> Option<Notice> {
        let duration = m.duration()?;
        let l = self.0.entry(crate::copilot::KEY.clone()).or_default().entry("monthly".into()).or_default();
        if now <= l.at || now >= m.reset {
            return None;
        }
        let back = l.depleted && l.end.is_some_and(|old| old <= now && old < m.reset) && m.pct < 100;
        let reached = l.at != 0 && !l.depleted && m.pct >= 100;
        let forecast = matches!(runs_out::metrics(m.pct, Some(m.reset), now, duration).forecast, Some(RunsOut::In(_)));
        let warn = forecast && (l.end != Some(m.reset) || !l.forecast);
        l.forecast = forecast || (l.end == Some(m.reset) && l.forecast);
        l.end = Some(m.reset);
        l.at = now;
        l.depleted = m.pct >= 100;
        if back {
            Some(Notice::Back)
        } else if reached {
            Some(Notice::Threshold(100))
        } else if warn {
            Some(Notice::Forecast)
        } else {
            None
        }
    }

    /// An extra reset leaves the window's end alone, which [`Self::observe`]
    /// reads as a wrong low. Once confirmed, start the lanes over: each
    /// warning can come again. Call it before `observe` with the same reading.
    pub fn restarted(
        &mut self,
        dir: &Path,
        r: &UsageReading,
        now: i64,
        week: &Restart,
        session: &Restart,
    ) -> Vec<Event> {
        let map = self.0.entry(dir.to_owned()).or_default();
        let lanes = [("session", r.session.as_ref(), session), ("week", r.week.as_ref(), week)];
        let mut out = vec![];
        for (lane, w, restart) in lanes.into_iter().chain(r.models.iter().map(|(m, w)| (m.as_str(), Some(w), week))) {
            let Some(w) = w else { continue };
            let l = map.entry(format!("{:?}/{lane}", r.provider)).or_default();
            // Only a sure one: a forecast can't be taken back either.
            l.since = restart.confirmed().and(restart.since_for(w.resets_at.map(|t| t.timestamp())));
            let Some(since) = l.since.filter(|s| l.rearmed != Some(*s)) else { continue };
            l.rearmed = Some(since);
            // Found only now (the app was off): no news any more.
            if l.depleted && w.pct < 100 && now - since <= 3600 {
                out.push(Event { folder: dir.to_owned(), lane: lane.to_owned(), notice: Notice::Back, at: now });
            }
            (l.highest, l.recovery) = (0, 0);
            (l.forecast, l.depleted, l.above, l.low) = (false, false, false, false);
            // Codex's own check for its week has nothing left to announce.
            (l.candidate, l.posted) = (None, l.end);
        }
        out
    }

    /// Consume only actual measurements. Missing windows keep their prior state.
    pub fn observe(&mut self, dir: &Path, r: &UsageReading, now: i64, probe: bool) -> Vec<Event> {
        let mut out = vec![];
        let map = self.0.entry(dir.to_owned()).or_default();
        let lanes = [("session", r.session.as_ref(), 18000), ("week", r.week.as_ref(), runs_out::WEEK_SECS)];
        for (lane, w, len) in
            lanes.into_iter().chain(r.models.iter().map(|(m, w)| (m.as_str(), Some(w), runs_out::WEEK_SECS)))
        {
            let Some(w) = w else { continue };
            let end = w.resets_at.map(|d| d.timestamp());
            if end.is_some_and(|t| t <= now) {
                continue;
            }
            let l = map.entry(format!("{:?}/{lane}", r.provider)).or_default();
            if l.at >= now {
                continue;
            }
            let mut emit = |notice| out.push(Event { folder: dir.to_owned(), lane: lane.to_owned(), notice, at: now });
            let had_reading = l.at != 0;
            l.at = now;
            let claude = r.provider == Provider::Claude;
            let codex_week = !claude && lane == "week";
            // Older sources can omit the tier consistently. Never combine
            // a named plan with an unnamed one, or two different named plans.
            if codex_week && l.plan != r.codex_plan {
                *l = Lane {
                    at: now,
                    plan: r.codex_plan.clone(),
                    posted: l.posted,
                    since: l.since,
                    rearmed: l.rearmed,
                    ..Default::default()
                };
            }
            let advanced = matches!((l.end,end),(Some(old),Some(new)) if new.saturating_sub(old)>120);
            let low = w.pct <= if codex_week { 5 } else { 1 };
            if low && l.above {
                // Don't move the baseline on an unconfirmed low. Codex sometimes
                // restores the same week without moving its reset timestamp.
                if codex_week {
                    let Some(boundary) = end else {
                        l.candidate = None;
                        continue;
                    };
                    if l.posted.is_some_and(|t| t.abs_diff(boundary) <= 1) {
                        continue;
                    }
                    if !advanced {
                        if !l.depleted || l.end != end {
                            l.candidate = None;
                            continue;
                        }
                        let first = *l.candidate.get_or_insert(now);
                        if !(60..=1800).contains(&(now - first)) {
                            continue;
                        }
                    }
                    l.posted = end;
                } else if l.end.is_some() && !advanced {
                    l.low = false;
                    continue;
                }
                if claude && probe && !l.low {
                    l.low = true;
                    continue;
                }
                if l.depleted {
                    emit(Notice::Back);
                }
                l.above = false;
                l.depleted = false;
                l.highest = 0;
                l.forecast = false;
                l.recovery = if claude && lane == "week" { 2 } else { 0 };
            } else if advanced && l.end.is_some_and(|old| old <= now) {
                // An unseen rollover can rearm thresholds, but a high reading
                // is never evidence of restored capacity.
                *l = Lane { at: now, plan: l.plan.take(), posted: l.posted, ..Default::default() };
            } else if advanced && l.depleted && !low {
                // A corrected future deadline alone cannot consume the reset.
                l.candidate = None;
                l.low = false;
                continue;
            }
            l.candidate = None;
            l.low = false;
            if end.is_some() {
                l.end = end;
            }
            if !low {
                l.recovery = l.recovery.saturating_sub(1);
                if l.recovery == 0 {
                    l.above = true;
                }
            } else if l.recovery > 0 {
                l.recovery = 2;
            }
            let reached = had_reading && w.pct >= 100 && !l.depleted;
            l.depleted |= w.pct >= 100;
            if let Some(t) = [95, 80].into_iter().find(|&t| t > l.highest && w.pct >= u32::from(t)) {
                l.highest = t;
                if !reached {
                    emit(Notice::Threshold(t));
                }
            }
            if reached {
                emit(Notice::Threshold(100));
            }
            if !l.forecast && matches!(runs_out::pace(w, now, len, l.since).map(|p| p.out), Some(RunsOut::In(_))) {
                l.forecast = true;
                emit(Notice::Forecast);
            }
        }
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage::Window;
    /// Feed a week's readings (minutes, %) the way the engine does.
    fn week(provider: Provider, series: &[(i64, u32)]) -> (Warnings, Vec<(i64, Notice)>) {
        let end = 48 * 60;
        let (mut ws, mut restart, mut got) = (Warnings::default(), Restart::default(), vec![]);
        for &(at, pct) in series {
            let r = UsageReading {
                provider,
                week: Some(Window { pct, resets_at: chrono::DateTime::from_timestamp(end * 60, 0) }),
                ..Default::default()
            };
            restart.observe(at * 60, pct, Some(end * 60));
            let mut events = ws.restarted(Path::new("a"), &r, at * 60, &restart, &Restart::default());
            events.extend(ws.observe(Path::new("a"), &r, at * 60, false));
            got.extend(events.into_iter().map(|e| (at, e.notice)));
        }
        (ws, got)
    }

    #[test]
    fn an_extra_reset_warns_again_and_a_correction_does_not() {
        use Notice::*;
        for provider in [Provider::Claude, Provider::Codex] {
            let (_, got) = week(provider, &[(1, 90), (2, 99), (10, 1), (12, 2), (22, 2), (600, 80), (900, 95)]);
            let after: Vec<_> = got.into_iter().filter(|(at, _)| *at > 2).collect();
            assert_eq!(after, [(600, Threshold(80)), (600, Forecast), (900, Threshold(95))], "{provider:?}");
            let (_, got) = week(provider, &[(1, 90), (2, 100), (3, 95), (9, 95), (10, 100), (60, 100)]);
            assert!(got.iter().all(|(at, _)| *at <= 2), "{provider:?}: {got:?}");
        }
        for provider in [Provider::Claude, Provider::Codex] {
            let (_, got) = week(provider, &[(1, 99), (6, 100), (11, 20), (16, 0), (21, 100), (26, 100)]);
            assert_eq!(got.iter().filter(|(_, n)| *n == Threshold(100)).count(), 1, "{provider:?}: {got:?}");
        }
        let (_, got) = week(Provider::Claude, &[(1, 90), (2, 100), (10, 0), (12, 0), (22, 1), (32, 1)]);
        assert_eq!(got.last(), Some(&(22, Back)), "once, when it's sure");
        // Seen late, already in use again: one forecast, once it's sure.
        for provider in [Provider::Claude, Provider::Codex] {
            let (_, got) = week(provider, &[(1, 40), (180, 20), (186, 20), (196, 21)]);
            assert_eq!(got, [(186, Forecast)], "{provider:?}");
            let (_, got) = week(provider, &[(1, 90), (2, 100), (10, 20), (16, 21), (400, 100)]);
            let after: Vec<_> = got.into_iter().filter(|(at, _)| *at > 2).collect();
            assert!(after.contains(&(16, Back)) && after.contains(&(400, Threshold(100))), "{provider:?}: {after:?}");
        }
    }

    #[test]
    fn a_wrong_low_leaves_no_clock_behind() {
        let (ws, got) = week(Provider::Codex, &[(1, 40), (2, 0), (3, 0), (4, 40), (124, 41)]);
        assert!(got.is_empty(), "{got:?}");
        assert!(ws.0.values().flat_map(|m| m.values()).all(|l| l.since.is_none()));
    }

    #[test]
    fn distinct_accounts_windows_and_no_replays() {
        let mut ws = Warnings::default();
        let a = Path::new("a");
        let b = Path::new("b");
        let read = |pct, end| UsageReading {
            week: Some(Window { pct, resets_at: chrono::DateTime::from_timestamp(end, 0) }),
            ..Default::default()
        };
        let end = 300000;
        assert_eq!(ws.observe(a, &read(81, end), 1, false).len(), 2);
        assert!(ws.observe(a, &read(85, end + 10), 2, false).is_empty());
        assert_eq!(ws.observe(b, &read(96, end), 3, false)[0].notice, Notice::Threshold(95));
        assert_eq!(ws.observe(a, &read(100, end), 3, false)[0].notice, Notice::Threshold(100));
        assert!(ws.observe(a, &read(0, end), 4, false).is_empty());
        assert!(ws.observe(a, &read(0, end + 604800), end, true).is_empty());
        assert_eq!(ws.observe(a, &read(0, end + 604800), end + 1, true)[0].notice, Notice::Back);
        assert!(ws.observe(a, &read(100, end), 3, false).is_empty());
    }
}
