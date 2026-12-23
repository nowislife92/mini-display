//! The Mac usage view. A shared transcript root contributes one series, regardless of
//! how many account profiles point to it. No log contents cross the IPC boundary.
use crate::{
    cost::{Report, Totals},
    runs_out::{self, Restart, RunsOut, WEEK_SECS},
    usage::{Provider, UsageReading, Window},
};
use chrono::{Days, NaiveDate};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
/// Account limits and a compact 30-day snapshot, keyed independently of row order.
pub struct UsageSummary {
    /// Additional details for each account, by folder.
    pub limits: BTreeMap<String, AccountDetail>,
    /// One series per unique log source.
    pub sources: Vec<SpendSeries>,
    /// Day on which the snapshot ends.
    pub through: Option<NaiveDate>,
    /// Top model by API list spend, absent for incomplete histories.
    pub top_model: Option<String>,
    /// Configured accounts whose logs weren't available.
    pub missing: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
/// Only fields the user can see, never provider credentials.
pub struct AccountDetail {
    /// Display label from a verified subscription tier.
    pub plan: Option<String>,
    /// The primary meter is a spend cap instead of weekly usage.
    #[serde(default)]
    pub spend_period: Option<String>,
    /// Current weekly forecast, if enough of the window has elapsed.
    pub pace: Option<String>,
    /// Additional measured limits.
    pub other: Vec<Limit>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
/// A measured secondary limit.
pub struct Limit {
    /// Name on the detail row.
    pub name: String,
    /// Used percentage, before clamping the visual.
    pub used: u32,
    /// Expected percentage at this point in the window.
    pub expected: Option<u32>,
    /// Pace relative to the reset.
    pub pace: Option<String>,
    /// Reset instant, where known.
    pub reset: Option<i64>,
    /// When an extra reset started it over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
}
fn describe(w: &Window, now: i64, length: i64, since: Option<i64>) -> Option<String> {
    if w.pct >= 100 {
        return Some("Limit reached".into());
    }
    let p = runs_out::pace(w, now, length, since)?;
    Some(if p.stage == 0 && p.out == RunsOut::OnPace { "On pace".into() } else { p.describe() })
}
impl AccountDetail {
    /// Derive all numbers from the same account sample.
    pub fn new(r: &UsageReading, now: i64, week: &Restart, session: &Restart) -> Self {
        let mut other = Vec::new();
        for (name, w, len, restart) in
            [("Fable", r.fable(), WEEK_SECS, week), ("5-hour limit", r.session.as_ref(), 18000, session)]
        {
            let Some(w) = w else { continue };
            let reset = w.resets_at.map(|t| t.timestamp());
            let since = restart.since_for(reset);
            let expected = runs_out::metrics_since(w.pct, reset, now, len, since).expected;
            let pace = describe(w, now, len, since);
            other.push(Limit { name: name.into(), used: w.pct, expected, reset, since, pace });
        }
        let plan = match r.provider {
            Provider::Claude => r.claude_plan.clone(),
            Provider::Copilot => None,
            Provider::Codex => r.codex_plan.as_deref().and_then(|plan| {
                Some(
                    match plan {
                        "pro" => "Pro",
                        "plus" => "Plus",
                        "prolite" => "Pro Lite",
                        "team" => "Team",
                        "business" => "Business",
                        "enterprise" => "Enterprise",
                        "free" => "Free",
                        "edu" => "Edu",
                        _ => return None,
                    }
                    .to_owned(),
                )
            }),
        };
        let spend_period = r.spend.as_ref().filter(|_| r.is_spend_only()).map(|cap| {
            use crate::usage::SpendPeriod::*;
            match cap.period {
                Some(Daily) => "day",
                Some(Weekly) => "week",
                _ => "month",
            }
            .to_owned()
        });
        let pace = r.week.as_ref().and_then(|w| describe(w, now, WEEK_SECS, week.since()));
        Self { plan, spend_period, pace, other }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
/// Compact report for one history. Only metering totals are exposed.
pub struct SpendSeries {
    /// Account folders which share this history.
    pub folders: Vec<String>,
    /// Whether the source is Codex.
    pub codex: bool,
    /// Local calendar days, oldest first, ending today.
    pub daily: Vec<Totals>,
    /// Provider windows, most recent first, aligned to the next known reset.
    pub windows: Vec<(i64, Totals)>,
    /// A file was unreadable, or a fork may include a parent session.
    pub partial: bool,
}
impl UsageSummary {
    /// Select only accounts still configured, also when a scan raced a removal.
    pub fn collect<'a>(
        accounts: impl Iterator<Item = (&'a PathBuf, Provider)>,
        index: &BTreeMap<PathBuf, PathBuf>,
        reports: &BTreeMap<PathBuf, Report>,
        today: NaiveDate,
    ) -> Self {
        let mut out = Self { through: Some(today), ..Default::default() };
        let mut seen = BTreeSet::new();
        let mut models = BTreeMap::<&str, Totals>::new();
        let accounts: Vec<_> = accounts.collect();
        for &(dir, provider) in &accounts {
            let codex = provider == Provider::Codex;
            let Some(root) = index.get(dir) else {
                out.missing += 1;
                continue;
            };
            if !seen.insert(root) {
                continue;
            }
            let folders: Vec<_> = accounts
                .iter()
                .filter(|(d, _)| index.get(*d) == Some(root))
                .map(|(d, _)| d.display().to_string())
                .collect();
            let Some(r) = reports.get(root) else {
                out.missing += folders.len();
                continue;
            };
            let daily: Vec<_> =
                (0..30).rev().map(|i| r.days.get(&(today - Days::new(i))).cloned().unwrap_or_default()).collect();
            let partial = r.partial
                || r.estimated_forks
                || daily.iter().any(|t| t.incomplete > 0 || t.unpriced > 0)
                || !r.days.contains_key(&today);
            let windows = r.windows.iter().filter(|(_, t)| !partial || *t != Totals::default()).cloned().collect();
            out.sources.push(SpendSeries { folders, codex, daily, windows, partial });
            for (_, values) in r.models.range((today - Days::new(29))..=today) {
                for (name, tot) in values {
                    models.entry(name).or_default().merge(tot);
                }
            }
        }
        if out.missing == 0 && !out.sources.iter().any(|s| s.partial) {
            out.top_model = models
                .into_iter()
                .filter(|(_, t)| t.usd.is_some())
                .max_by(|a, b| {
                    a.1.usd
                        .unwrap_or_default()
                        .total_cmp(&b.1.usd.unwrap_or_default())
                        .then(a.1.tokens.cmp(&b.1.tokens))
                })
                .map(|(name, _)| name.to_owned());
        }
        out
    }

    /// Combined spend across distinct roots over the last local calendar days.
    pub fn totals(&self, provider: Option<bool>, days: usize) -> Option<Totals> {
        let mut sum = Totals::default();
        let mut seen = false;
        for s in self.sources.iter().filter(|s| provider.is_none_or(|codex| s.codex == codex)) {
            for t in s.daily.iter().rev().take(days) {
                if s.partial && t == &Totals::default() {
                    continue;
                }
                seen = true;
                sum.merge(t);
            }
        }
        seen.then_some(sum)
    }
    /// Quota windows must align before adding them across multiple folders.
    pub fn windows(&self, codex: bool) -> Vec<(i64, Totals)> {
        let mut sources = self.sources.iter().filter(|s| s.codex == codex);
        let Some(first) = sources.next() else { return vec![] };
        let mut windows = first.windows.clone();
        for s in sources {
            windows.retain_mut(|(end, total)| {
                if let Some((_, v)) = s.windows.iter().find(|(e, _)| e.abs_diff(*end) < 120) {
                    total.merge(v);
                    true
                } else {
                    false
                }
            });
        }
        windows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_history_and_provider_windows_contribute_once() {
        let a = PathBuf::from("first");
        let b = PathBuf::from("second");
        let c = PathBuf::from("third");
        let day = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        let index = BTreeMap::from([(a.clone(), a.clone()), (b.clone(), a.clone())]);
        let mut r = Report::default();
        let totals = Totals { usd: Some(2.75), tokens: 100, ..Default::default() };
        r.days.insert(day, totals.clone());
        r.windows.push((123, totals.clone()));
        r.models.insert(day, BTreeMap::from([("test model".to_owned(), totals)]));
        let reports = BTreeMap::from([(a.clone(), r)]);
        let s =
            UsageSummary::collect([(&b, Provider::Claude), (&a, Provider::Claude)].into_iter(), &index, &reports, day);
        assert_eq!(s.sources.len(), 1);
        assert_eq!(s.sources[0].folders, ["second", "first"]);
        assert_eq!(s.sources[0].windows[0].1.tokens, 100);
        assert_eq!(s.totals(None, 30).unwrap().tokens, 100);
        assert_eq!(s.windows(false)[0].1.tokens, 100);
        assert!(s.totals(Some(true), 30).is_none());
        assert_eq!(s.sources[0].daily[29].tokens, 100);
        assert_eq!(s.top_model.as_deref(), Some("test model"));
        let incomplete =
            UsageSummary::collect([(&a, Provider::Claude), (&c, Provider::Codex)].into_iter(), &index, &reports, day);
        assert_eq!(incomplete.missing, 1);
        assert!(incomplete.top_model.is_none());
    }
    #[test]
    fn missing_scan_does_not_invent_zero_spend_today() {
        let mut s = UsageSummary::default();
        s.sources.push(SpendSeries {
            partial: true,
            daily: vec![Totals { tokens: 1, ..Default::default() }, Totals::default()],
            ..Default::default()
        });
        assert!(s.totals(None, 1).is_none());
        assert_eq!(s.totals(None, 30).unwrap().tokens, 1);
    }
    #[test]
    fn missing_week_does_not_create_a_week_or_hide_the_session() {
        let r = UsageReading {
            provider: Provider::Codex,
            codex_plan: Some("pro".into()),
            session: Some(Window { pct: 37, resets_at: None }),
            ..Default::default()
        };
        let d = AccountDetail::new(&r, 123, &Restart::default(), &Restart::default());
        assert_eq!(d.plan.as_deref(), Some("Pro"));
        assert!(d.pace.is_none());
        assert_eq!(d.other[0].used, 37);
    }
}
