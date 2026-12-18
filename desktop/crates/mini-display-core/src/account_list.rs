//! The account list (`{"ma":[…]}`): every account's numbers in one small
//! write of its own, for firmware that draws one card per account (its INFO
//! says `"ma":1`). The usage payload is unchanged beside it; see
//! `docs/protocol.md` "Account list".

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::payload::Payload;
use crate::usage::UsageReading;

/// The longest label the device keeps (`MA_LABEL_MAX` in the firmware).
pub const LABEL_MAX: usize = 12;
/// The most cards the device draws (`MA_MAX`); later accounts aren't sent.
pub const LIST_MAX: usize = 4;

/// One account's card. Every number is absent when unknown, never 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    /// Label.
    pub n: String,
    /// Weekly % (a spend-capped account: spend %).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub w: Option<u32>,
    /// Minutes to the weekly reset, -1 unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wr: Option<i64>,
    /// Fable's weekly % (Claude only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wf: Option<u32>,
    /// Session %, for an account with a 5-hour window.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub s: Option<u32>,
    /// Minutes to the session's reset, -1 not started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sr: Option<i64>,
    /// 1 = a Codex account.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cx: Option<u8>,
    /// 1 = the account in use (the one the usage payload shows).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub u: Option<u8>,
    /// 1 = these are its last numbers, and they're stale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub st: Option<u8>,
    /// Where the weekly bar should be by now, % (board v2's pace tick).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub e: Option<u32>,
    /// Board v2's "Out in": minutes until the week runs out at this rate,
    /// when that's before its reset; 0 = the limit is reached. Absent: on
    /// pace, or not known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub o: Option<i64>,
}

/// The write itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccountList {
    /// The cards, in [`crate::config::Settings::accounts`] order.
    pub ma: Vec<Entry>,
}

/// A label the device keeps as it is: printable ASCII (anything else `?`),
/// at most [`LABEL_MAX`] bytes, its start kept.
pub fn label(raw: &str) -> String {
    raw.chars().map(|c| if (' '..='~').contains(&c) { c } else { '?' }).take(LABEL_MAX).collect()
}

/// One card from an account's last reading (`None`: never read).
pub fn entry(
    label_text: &str,
    r: Option<&UsageReading>,
    provider: crate::usage::Provider,
    in_use: bool,
    stale: bool,
    now: DateTime<Utc>,
) -> Entry {
    let mut e = Entry {
        n: label(label_text),
        w: None,
        wr: None,
        wf: None,
        s: None,
        sr: None,
        cx: (provider == crate::usage::Provider::Codex).then_some(1),
        u: in_use.then_some(1),
        st: None,
        e: None,
        o: None,
    };
    let Some(r) = r else { return e };
    let p = Payload::from_reading(r, now);
    // The usage payload fills a missing week with 0 for older firmware;
    // a card shows only a week that was read.
    let week = r.week.is_some();
    match p.acct.as_deref() {
        Some("ent") => e.w = p.s,
        Some("pro") => {
            if week {
                e.w = p.w;
                e.wr = p.wr;
            }
            e.s = p.s;
            e.sr = p.sr;
        }
        _ if week => {
            e.w = p.w;
            e.wr = p.wr;
        }
        _ => {}
    }
    e.wf = p.wf;
    e.st = stale.then_some(1);
    e
}

impl AccountList {
    /// The bytes written to the device.
    pub fn encode(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("account list serializes")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widest_list_fits() {
        let e = Entry {
            n: "x".repeat(LABEL_MAX),
            w: Some(100),
            wr: Some(10_080),
            wf: Some(100),
            s: Some(100),
            sr: Some(300),
            cx: Some(1),
            u: Some(1),
            st: Some(1),
            e: Some(100),
            o: Some(10_079),
        };
        let l = AccountList { ma: vec![e; LIST_MAX] };
        assert!(l.encode().len() <= 500, "{} bytes", l.encode().len());
    }

    #[test]
    fn no_week_is_no_weekly_number() {
        use crate::usage::{SessionLimit, Window};
        let now = chrono::DateTime::from_timestamp(1_760_000_000, 0).unwrap();
        let session_only = UsageReading {
            session: Some(Window { pct: 35, resets_at: Some(now + chrono::Duration::hours(2)) }),
            week: None,
            session_limit: SessionLimit::Applies,
            provider: crate::usage::Provider::Codex,
            ..Default::default()
        };
        let e = entry("Codex", Some(&session_only), crate::usage::Provider::Codex, false, false, now);
        assert_eq!((e.w, e.wr), (None, None), "no week: unknown, never 0 %");
        assert_eq!(e.s, Some(35));
    }

    #[test]
    fn label_is_ascii_and_cut() {
        assert_eq!(label("Personal"), "Personal");
        assert_eq!(label("caf\u{e9} account long"), "caf? account");
    }
}
