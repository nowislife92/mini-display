//! The optional GitHub CLI account is independent of folder accounts and the board.
use crate::{usage::Provider, Settings};
use chrono::{DateTime, Months, Utc};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::LazyLock};

/// NUL cannot occur in a filesystem path. Only Mac view models and IPC use this ID.
pub const ID: &str = "\0github-copilot";
/// A key for controls shared with folder accounts. Never passed to filesystem APIs.
pub static KEY: LazyLock<PathBuf> = LazyLock::new(|| PathBuf::from(ID));

impl Settings {
    /// Insert the single Mac-only account without ever mutating board or log order.
    pub fn mac_accounts(&self, menu: bool) -> Vec<(&PathBuf, Provider)> {
        let mut list = if menu { self.menu_accounts() } else { self.accounts_in_order() };
        if self.copilot {
            list.insert(self.copilot_index(list.len()), (&KEY, Provider::Copilot));
        }
        list
    }
    /// Invalid or absent positions append.
    pub fn copilot_index(&self, len: usize) -> usize {
        self.copilot_position.unwrap_or(len).min(len)
    }
    /// Display name, independent of the CLI's login or system user.
    pub fn copilot_title(&self) -> &str {
        if self.copilot_name.is_empty() {
            "Copilot"
        } else {
            &self.copilot_name
        }
    }
    /// Moving Copilot with Option–Up/Down only changes its own position.
    pub fn move_menu_account(&mut self, from: usize, to: usize) {
        let mut rows = self.mac_accounts(true);
        if from >= rows.len() || to >= rows.len() || from == to {
            return;
        }
        let row = rows.remove(from);
        if row.1 == Provider::Copilot {
            self.copilot_position = Some(to);
            return;
        }
        rows.insert(to, row);
        let position = rows.iter().position(|(_, p)| *p == Provider::Copilot);
        self.menu_order = rows.into_iter().filter(|(_, p)| *p != Provider::Copilot).map(|(d, _)| d.clone()).collect();
        // Let a folder row cross Copilot without inserting its ID into a folder list.
        if let Some(i) = position.filter(|&i| i != self.copilot_index(self.menu_order.len())) {
            self.copilot_position = Some(i);
        }
    }
}

/// Only the displayable quota crosses the process boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading {
    /// A tier is known only if both independent plan fields agree.
    pub plan: Option<String>,
    /// None means every reported quota was explicitly unlimited.
    pub monthly: Option<Monthly>,
}

/// Metered credits in the calendar month ending at reset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Monthly {
    /// Rounded percent consumed.
    pub pct: u32,
    /// Unix timestamp of the reset.
    pub reset: i64,
    /// Reported credits, not an estimate from a rounded percentage.
    pub credits: Option<(u64, u64)>,
}
impl Monthly {
    /// Calendar length in UTC, including February and leap years.
    pub fn duration(&self) -> Option<i64> {
        let end = DateTime::<Utc>::from_timestamp(self.reset, 0)?;
        Some((end - end.checked_sub_months(Months::new(1))?).num_seconds())
    }
    /// Use the date GitHub gives, even west of UTC at midnight.
    pub fn reset_label(&self) -> String {
        DateTime::<Utc>::from_timestamp(self.reset, 0)
            .map(|d| d.format("Resets %b %-d").to_string())
            .unwrap_or_default()
    }
}

#[derive(Deserialize)]
struct Wire {
    copilot_plan: Option<String>,
    access_type_sku: Option<String>,
    quota_reset_date_utc: Option<DateTime<Utc>>,
    quota_snapshots: std::collections::BTreeMap<String, Quota>,
}
#[derive(Deserialize)]
struct Quota {
    unlimited: bool,
    percent_remaining: Option<f64>,
    entitlement: Option<u64>,
    remaining: Option<u64>,
    credits_used: Option<u64>,
}
impl Reading {
    /// Decode only the filtered CLI result. No invented percentages or tier guesses.
    pub fn parse(bytes: &[u8], now: i64) -> Option<Self> {
        let Wire { copilot_plan, access_type_sku, quota_reset_date_utc, quota_snapshots } =
            serde_json::from_slice(bytes).ok()?;
        let plan = match (copilot_plan.as_deref(), access_type_sku.as_deref()) {
            (Some("individual_pro"), Some("pro_monthly_subscriber_quota" | "pro_yearly_subscriber_quota")) => {
                Some("Pro")
            }
            (Some("individual_pro_plus"), Some("plus_monthly_subscriber_quota" | "plus_yearly_subscriber_quota")) => {
                Some("Pro+")
            }
            _ => None,
        }
        .map(str::to_owned);
        let q = quota_snapshots.get("premium_interactions")?;
        if q.unlimited {
            return quota_snapshots.values().all(|x| x.unlimited).then_some(Self { plan, monthly: None });
        }
        let remaining = q.percent_remaining.filter(|n| (0.0..=100.0).contains(n))?;
        let reset = quota_reset_date_utc?.timestamp();
        let credits = match q.entitlement {
            Some(0) => return None,
            Some(total) => {
                if q.remaining.is_some_and(|v| v > total) {
                    return None;
                }
                q.credits_used.or_else(|| q.remaining.map(|v| total - v)).map(|used| (used, total))
            }
            None => None,
        };
        let monthly = Monthly { pct: (100. - remaining).round() as u32, reset, credits };
        if !(reset - monthly.duration()?..reset).contains(&now) {
            return None;
        }
        Some(Self { plan, monthly: Some(monthly) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::ConfigFile, Paths};
    use serde_json::json;
    fn time(s: &str) -> i64 {
        s.parse::<DateTime<Utc>>().unwrap().timestamp()
    }
    #[test]
    fn premium_credits_prefer_exact_count_and_hide_uncertain_plan() {
        let now = time("2026-12-15T04:00:00Z");
        let mut json = json!({"quota_reset_date_utc":"2027-01-01T00:00:00.000Z","copilot_plan":"individual_pro","access_type_sku":"plus_monthly_subscriber_quota","quota_snapshots":{
    "premium_interactions":{"unlimited":false,"percent_remaining":78.0,"entitlement":1000,"remaining":780,"credits_used":220,"token_based_billing":true},
    "completions":{"unlimited":true},"chat":{"unlimited":true}}});
        let read = |json: &serde_json::Value| Reading::parse(&serde_json::to_vec(json).unwrap(), now);
        let r = read(&json).unwrap();
        let m = r.monthly.unwrap();
        assert_eq!((m.pct, m.credits, m.reset_label()), (22, Some((220, 1000)), "Resets Jan 1".into()));
        assert!(r.plan.is_none());
        json["access_type_sku"] = json!("pro_monthly_subscriber_quota");
        assert_eq!(read(&json).unwrap().plan.as_deref(), Some("Pro"));
        for val in [json!(null), json!(-1), json!("99"), json!(100.1)] {
            json["quota_snapshots"]["premium_interactions"]["percent_remaining"] = val;
            assert!(read(&json).is_none());
        }
    }
    #[test]
    fn unlimited_is_explicit_and_missing_is_not_zero() {
        let now = time("2026-12-15T00:00:00Z");
        let read = |j: &serde_json::Value| Reading::parse(&serde_json::to_vec(j).unwrap(), now);
        let mut v = json!({"quota_snapshots":{"premium_interactions":{"unlimited":true},"chat":{"unlimited":true}}});
        assert_eq!(read(&v).unwrap().monthly, None);
        v["quota_snapshots"]["chat"]["unlimited"] = json!(false);
        assert!(read(&v).is_none());
        for odd in [
            json!({}),
            json!([]),
            json!({"chat":{"unlimited":true}}),
            json!({"premium_interactions":{"unlimited":false,"percent_remaining":100}}),
            json!({"premium_interactions":{"unlimited":"true"}}),
        ] {
            assert!(read(&json!({"quota_snapshots":odd})).is_none());
        }
    }
    #[test]
    fn calendar_lengths_drive_the_forecast() {
        for (end, days) in [("2027-03-01T00:00:00Z", 28), ("2028-03-01T00:00:00Z", 29), ("2027-01-01T00:00:00Z", 31)] {
            let reset = time(end);
            let m = Monthly { pct: 75, reset, credits: None };
            let period = m.duration().unwrap();
            assert_eq!(period, days * 86400);
            let metrics = crate::runs_out::metrics(m.pct, Some(reset), reset - period / 2, period);
            assert_eq!(metrics.expected, Some(50));
            assert_eq!(metrics.forecast, Some(crate::runs_out::RunsOut::In(period / 6)));
        }
    }
    #[test]
    fn monthly_warnings_fire_once_per_event_and_survive_restart() {
        use crate::warnings::{Notice, Warnings};
        let reset = time("2027-01-01T00:00:00Z");
        let mut m = Monthly { reset, pct: 74, credits: None };
        let now = reset - 31 * 43200;
        let mut warnings = Warnings::default();
        assert_eq!(warnings.observe_copilot(&m, now), Some(Notice::Forecast));
        let bytes = serde_json::to_vec(&warnings).unwrap();
        let mut warnings: Warnings = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(warnings.observe_copilot(&m, now + 300), None);
        m.pct = 100;
        assert_eq!(warnings.observe_copilot(&m, now + 600), Some(Notice::Threshold(100)));
        assert_eq!(warnings.observe_copilot(&m, now + 900), None);
        m.reset = time("2027-02-01T00:00:00Z");
        m.pct = 1;
        assert_eq!(warnings.observe_copilot(&m, reset + 1), Some(Notice::Back));
        assert_eq!(warnings.observe_copilot(&m, reset + 301), None);
    }
    #[test]
    fn old_config_round_trip_and_mac_only_order() {
        let original="# Old preferences\nconfig_dirs = ~/a, ~/b\ncodex_dirs = ~/x\naccount_order = ~/b, ~/a, ~/x\nmenu_used = on\npercent_used = on\nunknown_key = keep\n";
        let paths = Paths::under(Path::new("/fixture"));
        let mut cfg = ConfigFile::parse(original);
        let mut s = Settings::from_config(&cfg, &paths, None);
        assert!(!s.copilot);
        s.apply_to(&mut cfg, &paths);
        assert_eq!(cfg.render(), original);
        s.copilot = true;
        let board = s.account_order.clone();
        assert_eq!(s.mac_accounts(false)[3].1, Provider::Copilot);
        s.copilot_position = Some(500);
        assert_eq!(s.mac_accounts(false)[3].1, Provider::Copilot);
        s.move_menu_account(3, 1);
        assert_eq!(s.mac_accounts(false)[1].1, Provider::Copilot);
        assert_eq!(s.account_order, board);
        assert!(s.menu_order.is_empty());
        s.copilot_name = "Assistant".into();
        s.copilot_menu = true;
        s.apply_to(&mut cfg, &paths);
        assert!(!cfg.render().contains(ID));
        assert_eq!(cfg.get("account_order"), Some("~/b, ~/a, ~/x"));
        let s = Settings::from_config(&cfg, &paths, None);
        assert!(s.copilot && s.copilot_menu && s.menu_used && s.percent_used);
        assert_eq!(s.copilot_title(), "Assistant");
        assert_eq!(s.copilot_position, Some(1));
        assert!(!s.accounts().any(|(_, p)| p == Provider::Copilot));
    }
    use std::path::Path;
}
