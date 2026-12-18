// Derived from CodexBar (MIT, (c) 2026 Peter Steinberger), UsageStore+QuotaWarnings.swift and UsageStore+LimitResetCelebration.swift
//! Persistent per-folder, per-lane observations. Replays and failed polls never enter this detector.
use crate::{
    runs_out::{self, RunsOut},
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
                *l = Lane { at: now, plan: r.codex_plan.clone(), posted: l.posted, ..Default::default() };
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
            if !l.forecast && matches!(runs_out::pace(w, now, len).map(|p| p.out), Some(RunsOut::In(_))) {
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
