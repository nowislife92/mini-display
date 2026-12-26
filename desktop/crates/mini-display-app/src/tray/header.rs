//! What the macOS tray panel shows: the link and the chats waiting, the
//! Desk Status switcher, the waiting chats, and a compact row per account
//! (the board's rows). Pure, so it's tested on every OS; `mac_menu` draws it.

use crate::ago;
use crate::ipc::StatusSnapshot;
use crate::ui::overview::RefreshState;
use mini_display_core::usage::Provider;

/// One waiting chat.
#[derive(Debug, Clone, PartialEq)]
pub struct Chat {
    /// Project thumbnail in full colour, when Orca has one.
    pub icon: Option<Vec<u8>>,
    /// The project's initials, in the badge.
    pub initials: String,
    /// Project, workspace and reason for waiting.
    pub meta: String,
    /// Elapsed time in the current waiting episode.
    pub age: String,
    /// The chat's title ("Waiting" when it has none).
    pub title: String,
}

/// One account's compact row.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub(crate) metrics: crate::metrics::Metrics,
    /// Subscription tier from this account’s reading, when known.
    pub plan: Option<String>,
    /// Profile identity for navigation.
    pub page: crate::Page,
    /// Provider mark.
    pub provider: Provider,
    /// Display the track and chart only for a known Copilot meter.
    pub metered: bool,
    /// Its name.
    pub label: String,
    /// The chosen unit, or a dash for an unread account.
    pub value: String,
    /// Countdown to the reset or recovery.
    pub reset: String,
    /// The fill, 0..=1.
    pub frac: f64,
    /// The pace tick, 0..=1, with a reading.
    pub tick: Option<f64>,
    /// The account the board shows (a dot after the name).
    pub in_use: bool,
    /// The caption indicates a cached reading instead of a live prediction.
    pub stale: bool,
}

/// The Desk Status switcher.
#[derive(Debug, Clone, PartialEq)]
pub struct DeskRow {
    /// `here`, `phone`, `away`, or "" (none set); `None`: the Desk Status
    /// server doesn't answer, so the buttons are off.
    pub current: Option<String>,
    /// A press not yet confirmed: the lit button is faded.
    pub pending: bool,
    /// The note under the buttons.
    pub note: &'static str,
}

/// The panel's content.
#[derive(Debug, Clone, PartialEq)]
pub struct Header {
    /// Profile of the clicked status item, if any.
    pub focus: Option<crate::Page>,
    /// Actual connection transport.
    pub lan: bool,
    /// Usage is flowing over the cable.
    pub usb: bool,
    /// The board has an active transport.
    pub connected: bool,
    /// Age of the newest successful reading across the panel's accounts.
    pub usage_age: String,
    /// What the reload button in the corner can do.
    pub refresh: RefreshState,
    /// The Desk Status switcher.
    pub desk: DeskRow,
    /// Every chat waiting, oldest first.
    pub chats: Vec<Chat>,
    /// Every account in the owner's order.
    pub rows: Vec<Row>,
    /// Provider named when a refresh is paused.
    pub provider: Provider,
    /// When the sounds come back, while muted: "11:45 PM", or empty for
    /// when someone turns them on.
    pub muted: Option<String>,
}

impl Header {
    /// Build from the latest snapshot and the local refresh button state.
    pub fn new(s: &StatusSnapshot, refresh: RefreshState, now: i64, menu_used: bool) -> Self {
        let connected = s.link == "connected";
        let chats: Vec<Chat> = s.chats.iter().filter(|c| !c.hidden).map(|c| chat(c, now)).collect();
        Header {
            focus: None,
            lan: s.displayed_link() == Some("Wi-Fi"),
            usb: s.displayed_link() == Some("USB"),
            connected,
            usage_age: usage_age(s, &refresh, now),
            refresh,
            desk: desk(s),
            chats,
            rows: s.accounts.iter().map(|a| row(s, a, now, menu_used)).collect(),
            provider: super::provider(s),
            muted: None,
        }
    }

    /// Show the mute that is on at `now`, if any.
    pub fn mute(&mut self, settings: &mini_display_core::config::Settings, now: i64) {
        self.muted = settings.muted(now).map(crate::mute::end_text);
    }

    /// The speaker button's tooltip.
    pub fn mute_tip(&self) -> String {
        match self.muted.as_deref() {
            None => "Mute sounds…".into(),
            Some("") => "Muted · Click to turn sounds back on".into(),
            Some(end) => format!("Muted until {end} · Click to turn sounds back on"),
        }
    }

    /// The clicked account leads. Keep the original order so subsequent
    /// clicks (including the plain mark) can always restore it.
    pub(crate) fn display_rows(&self) -> impl Iterator<Item = &Row> {
        let focus = self.focus;
        self.rows
            .iter()
            .filter(move |r| Some(r.page) == focus)
            .chain(self.rows.iter().filter(move |r| Some(r.page) != focus))
    }

    /// Clear a stale selection when a profile has been removed.
    pub fn focus_on(&mut self, page: Option<crate::Page>) {
        self.focus = page.filter(|p| self.rows.iter().any(|r| r.page == *p));
    }

    /// The reload button's tooltip.
    pub fn refresh_tip(&self) -> String {
        match self.refresh {
            RefreshState::Ready => "Refresh ⌘R".into(),
            RefreshState::Checking => "Checking usage…".into(),
            RefreshState::Paused(until) => mini_display_core::usage::paused_message_by(
                self.provider,
                until,
                mini_display_core::platform::utc_offset_secs(),
            )
            .trim_end_matches('.')
            .to_owned(),
        }
    }
}

/// Indicate visible chats only. A generic hook alert is not a waiting chat.
pub fn glyph_state(s: &StatusSnapshot) -> (bool, bool) {
    (s.link == "connected", s.chats.iter().any(|c| !c.hidden))
}

fn desk(s: &StatusSnapshot) -> DeskRow {
    let note = if s.desk.is_none() {
        "Desk Status isn’t answering."
    } else if s.desk_failed {
        "That didn’t go through. Try again."
    } else {
        "Also tells your PM chat, like your Desk Status page."
    };
    DeskRow { current: s.desk.clone(), pending: s.desk_pending, note }
}

fn chat(c: &crate::ipc::ChatSnap, now: i64) -> Chat {
    let mut meta = mini_display_core::orca::project_label(&c.project, &c.workspace);
    if !c.activity.is_empty() {
        let action = c.activity.split_once(' ').map_or(c.activity.as_str(), |(_, action)| action);
        meta.push_str(" · ");
        meta.push_str(action);
    }
    Chat {
        age: waited(now - c.since),
        icon: c.icon_png.as_deref().and_then(mini_display_core::icon::b64_decode),
        initials: mini_display_core::orca::initials(&c.project),
        meta,
        title: if c.title.is_empty() { "Waiting".into() } else { c.title.clone() },
    }
}

fn row(s: &StatusSnapshot, account: &crate::ipc::AccountRowSnap, now: i64, show_used: bool) -> Row {
    let (a, period) = s.panel_meter(account, now);
    let metrics = crate::metrics::Metrics::new(s, &a, now, period, show_used);
    let plan = a.copilot.as_ref().and_then(|r| r.plan.clone()).or_else(|| {
        s.usage.limits.get(&a.folder).and_then(|d| d.plan.as_ref()).filter(|p| !p.trim().is_empty()).cloned()
    });
    let (frac, tick) = crate::ui::theme::meter_parts(a.pct, metrics.expected, show_used);
    let spent = a.pct.is_some_and(|x| x >= 100);
    let reset = if let Some(m) = a.monthly() {
        m.reset_label()
    } else {
        a.resets_at
            .filter(|&end| end > now)
            .map(|end| format!("{} {}", if spent { "Back in" } else { "Resets in" }, crate::countdown(end - now)))
            .unwrap_or_default()
    };
    Row {
        metrics,
        plan,
        page: crate::Page::detail(&a.folder),
        provider: a.provider,
        metered: a.provider != Provider::Copilot || a.pct.is_some(),
        label: a.label.clone(),
        value: if a.unlimited() {
            "Unlimited".to_owned()
        } else {
            a.pct.map_or_else(
                || "–".to_owned(),
                |p| {
                    if show_used {
                        format!("{}% used", p.min(100))
                    } else {
                        format!("{}% left", 100u32.saturating_sub(p))
                    }
                },
            )
        },
        frac,
        tick,
        in_use: a.in_use,
        stale: a.stale,
        reset,
    }
}

/// The tray heartbeat and the selected account can both be newer or older
/// than the last successful read of the accounts actually in this panel.
fn usage_age(s: &StatusSnapshot, refresh: &RefreshState, now: i64) -> String {
    if *refresh == RefreshState::Checking {
        return "Updating…".into();
    }
    let Some(at) = s.accounts.iter().filter_map(|a| a.read_at).max() else {
        return "Updating…".into();
    };
    let offline = s.offline || s.accounts.iter().all(|a| s.errors.iter().any(|e| e.dir == a.folder));
    let prefix = if offline { "Offline · updated" } else { "Updated" };
    format!("{prefix} {}", ago(now.saturating_sub(at)))
}

fn waited(secs: i64) -> String {
    let m = secs.max(0) / 60;
    match m {
        0 => "just now".into(),
        1..=59 => format!("{m} min"),
        _ => format!("{} h {} min", m / 60, m % 60),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn mini_review_percent_left() {
        assert_eq!(h(&snap()).rows[0].value, "9% left");
    }
    use super::*;
    use crate::ipc::{AccountRowSnap, ChatSnap};

    const NOW: i64 = 1_000_000;

    fn account(label: &str, pct: Option<u32>, expected: Option<u32>, in_use: bool) -> AccountRowSnap {
        AccountRowSnap {
            folder: format!("/h/{label}"),
            label: label.into(),
            pct,
            expected,
            in_use,
            ..Default::default()
        }
    }

    fn chat(ep: &str, title: &str, hidden: bool) -> ChatSnap {
        ChatSnap {
            agent: "claude".into(),
            icon_png: None,
            episode: ep.into(),
            activity: "Claude asked a question".into(),
            project: "Mini Display".into(),
            workspace: "dev".into(),
            title: title.into(),
            since: NOW - 120,
            hidden,
        }
    }

    fn snap() -> StatusSnapshot {
        StatusSnapshot {
            link: "connected".into(),
            tray: "Connected".into(),
            device_env: Some("waveshare_amoled_216".into()),
            account: Some("/home/u/.claude".into()),
            read_at: Some(NOW - 60),
            desk: Some("phone".into()),
            accounts: vec![
                account("Personal", Some(91), Some(80), false),
                account("Work", Some(89), Some(40), false),
                account("Dev", Some(100), Some(52), true),
                account("Codex", Some(0), Some(30), false),
                account("Fifth", Some(5), None, false),
            ],
            ..Default::default()
        }
    }

    fn h(s: &StatusSnapshot) -> Header {
        Header::new(s, RefreshState::Ready, NOW, false)
    }

    #[test]
    fn claude_survives_two_minutes_offline_then_recovers_after_unlock() {
        use mini_display_core::{ConfigFile, Engine, Paths, Settings, UsageError, UsageReading, Window};
        let cfg = ConfigFile::parse("config_dirs = /h/p\nmenu_used = on");
        let settings = Settings::from_config(&cfg, &Paths::under(std::path::Path::new("/h")), None);
        let mut e = Engine::new(settings.clone());
        let dir = std::path::PathBuf::from("/h/p");
        let reading = |pct| UsageReading { week: Some(Window { pct, resets_at: None }), ..Default::default() };
        let snapshot = |e: &Engine, at| {
            let status = crate::daemon::Status { engine: e.status(at), ..Default::default() };
            StatusSnapshot::from_status(&status, at)
        };
        let item = |s: &StatusSnapshot, at| super::super::menubar::items(&settings, s, at).remove(0);
        assert_eq!(item(&snapshot(&e, NOW), NOW).title, "–");
        e.on_poll_results(NOW - 3300, vec![(dir.clone(), Ok(reading(99)))]);
        e.network_changed(NOW);
        for t in NOW..NOW + 120 {
            if e.begin_poll(t).is_some() {
                e.on_poll_results(
                    t,
                    vec![(dir.clone(), Err(UsageError::Offline("failed to lookup address information".into())))],
                );
            }
            let snap = snapshot(&e, t);
            assert_eq!(item(&snap, t).title, "99%");
            assert!(item(&snap, t).stale);
            assert_eq!(snap.accounts[0].pct, Some(99));
            assert!(snap.accounts[0].stale);
            if t == NOW {
                let panel = Header::new(&snap, RefreshState::Ready, t, true);
                assert_eq!(panel.usage_age, "Offline · updated 55 min ago");
                assert_eq!(panel.rows[0].value, "99% used");
                assert_eq!(panel.rows[0].metrics.caption, "Updated 55 min ago");
            }
        }
        let unlock = NOW + 120;
        e.network_changed(unlock);
        assert!(e.begin_poll(unlock).is_some());
        e.on_poll_results(
            unlock,
            vec![(dir.clone(), Err(UsageError::Offline("received fatal alert: HandshakeFailure".into())))],
        );
        assert_eq!(item(&snapshot(&e, unlock), unlock).title, "99%");
        let retry = (1..=20).find(|i| e.begin_poll(unlock + i).is_some()).expect("retry by 20s");
        assert_eq!(retry, 15);
        let t = unlock + retry + 1;
        e.on_poll_results(t, vec![(dir, Ok(reading(76)))]);
        let fresh = snapshot(&e, t);
        assert_eq!(item(&fresh, t).title, "76%");
        assert!(!item(&fresh, t).stale);
        assert!(!fresh.accounts[0].stale);
    }

    #[test]
    fn panel_and_board_floor_the_same_countdowns() {
        use mini_display_core::{
            config::{ConfigFile, Settings},
            engine::Engine,
            usage::{UsageReading, Window},
            Paths,
        };

        let paths = Paths::under(std::path::Path::new("/h"));
        let cfg = ConfigFile::parse("config_dirs = /h/p");
        let mut engine = Engine::new(Settings::from_config(&cfg, &paths, None));
        engine.set_device_multi(true);
        engine.set_device_mini(true);
        // 99% used with 2h 30m 59s until reset projects 1h 40m 17s until the limit.
        let reading = UsageReading {
            week: Some(Window { pct: 99, resets_at: chrono::DateTime::from_timestamp(NOW + 9059, 0) }),
            session: Some(Window { pct: 12, resets_at: chrono::DateTime::from_timestamp(NOW + 419, 0) }),
            ..Default::default()
        };
        engine.on_poll_results(NOW, vec![("/h/p".into(), Ok(reading))]);
        let list = engine.next_list_write(NOW).unwrap();
        let card = &list.ma[0];
        let status = crate::daemon::Status { engine: engine.status(NOW), ..Default::default() };
        let panel = h(&StatusSnapshot::from_status(&status, NOW));
        let first = &panel.rows[0];
        assert_eq!((card.o, first.metrics.out.as_str()), (Some(100), "1h 40m"));
        assert_eq!((card.wr, first.reset.as_str()), (Some(150), "Resets in 2h 30m"));
        assert_eq!(card.sr, Some(6));
    }

    #[test]
    fn footer_tracks_the_newest_shown_reading_without_a_new_snapshot() {
        let mut s = snap();
        // Neither the active account nor the daemon heartbeat sets the panel's age.
        s.read_at = Some(NOW);
        s.updated_at = NOW;
        assert_eq!(h(&s).usage_age, "Updating…");
        s.accounts[0].read_at = Some(NOW - 7200);
        s.accounts[3].read_at = Some(NOW);
        s.accounts[3].stale = true;
        for (seconds, expected) in [
            (-1, "Updated just now"),
            (0, "Updated just now"),
            (59, "Updated just now"),
            (60, "Updated 1 min ago"),
            (779, "Updated 12 min ago"),
            (3599, "Updated 59 min ago"),
            (3600, "Updated 1 h ago"),
            (3900, "Updated 1 h ago"),
            (48 * 3600 - 1, "Updated 47 h ago"),
            (48 * 3600, "Updated 2 d ago"),
        ] {
            let panel = Header::new(&s, RefreshState::Ready, NOW + seconds, true);
            assert_eq!(panel.usage_age, expected);
            assert_eq!(panel.rows[3].metrics.caption, expected);
        }
        s.offline = true;
        let last_hour = Header::new(&s, RefreshState::Ready, NOW + 48 * 3600 - 1, true);
        assert_eq!(last_hour.usage_age, "Offline · updated 47 h ago");
        s.offline = false;
        s.accounts.remove(3);
        assert_eq!(h(&s).usage_age, "Updated 2 h ago");
    }

    #[test]
    fn footer_distinguishes_polls_from_outages_and_partial_failures() {
        use crate::ipc::AccountError;
        use crate::ui::overview::refresh_state;
        let mut s = snap();
        s.offline = true;
        assert_eq!(h(&s).usage_age, "Updating…");
        s.accounts[0].read_at = Some(NOW - 3300);
        s.accounts[0].stale = true;
        let panel = h(&s);
        assert_eq!(panel.usage_age, "Offline · updated 55 min ago");
        assert_eq!(panel.rows[0].metrics.caption, "Updated 55 min ago");
        for (manual, scheduled) in [(true, false), (false, true)] {
            s.polling = scheduled;
            let panel = Header::new(&s, refresh_state(&s, manual, NOW), NOW, false);
            assert_eq!(panel.usage_age, "Updating…");
            assert_eq!(panel.refresh, RefreshState::Checking);
        }
        s.polling = false;
        s.offline = false;
        s.errors = s.accounts.iter().map(|a| AccountError { dir: a.folder.clone(), ..Default::default() }).collect();
        assert_eq!(h(&s).usage_age, "Offline · updated 55 min ago");
        s.errors.pop();
        assert_eq!(h(&s).usage_age, "Updated 55 min ago");
    }

    #[test]
    fn clicked_profile_leads_and_the_rest_keep_their_saved_order() {
        let mut h = h(&snap());
        let rows = h.rows.clone();
        for i in [Some(0), Some(3), Some(1), None] {
            h.focus_on(i.map(|n: usize| rows[n].page));
            let mut expected = rows.clone();
            if let Some(n) = i {
                let first = expected.remove(n);
                expected.insert(0, first);
            }
            assert!(h.display_rows().eq(expected.iter()));
            assert_eq!(h.focus, i.map(|n| rows[n].page));
            assert_eq!(h.rows, rows);
        }
    }

    #[test]
    fn menu_used_flips_number_fill_and_tick_but_not_exhaustion_or_unknown() {
        let mut s = snap();
        s.accounts.push(account("Unread", None, Some(60), false));
        let used = Header::new(&s, RefreshState::Ready, NOW, true);
        let rows = &used.rows;
        assert_eq!((rows[0].value.as_str(), rows[0].frac, rows[0].tick), ("91% used", 0.91, Some(0.8)));
        assert_eq!((rows[2].value.as_str(), rows[2].frac, rows[2].tick), ("100% used", 1., None));
        assert_eq!((rows[3].value.as_str(), rows[3].frac, rows[3].tick), ("0% used", 0., Some(0.3)));
        assert_eq!((rows[5].value.as_str(), rows[5].frac, rows[5].tick), ("–", 0., None));
        assert_eq!(h(&s).rows[2].metrics.state, rows[2].metrics.state);
    }

    #[test]
    fn only_a_connected_link_is_shown_as_online() {
        assert!(h(&snap()).connected);
        for link in ["starting", "searching", "no_adapter", "connecting"] {
            let mut s = StatusSnapshot { link: link.into(), ..snap() };
            s.connections.ble_connecting = true;
            s.connections.wifi_connecting = true;
            assert!(!h(&s).connected);
            assert!(!glyph_state(&s).0);
        }
    }

    #[test]
    fn exhausted_short_limit_overrides_healthy_week_until_reset() {
        let mut s = snap();
        s.accounts[0].pct = Some(10);
        let limit = mini_display_core::summary::Limit {
            since: None,
            name: "5-hour limit".into(),
            used: 100,
            reset: Some(NOW + 900),
            expected: None,
            pace: None,
        };
        s.usage.limits.entry(s.accounts[0].folder.clone()).or_default().other.push(limit);
        assert_eq!(h(&s).rows[0].value, "0% left");
        assert_eq!(s.menu_row(&s.accounts[0], NOW + 901).pct, Some(10));
    }
    #[test]
    fn waiting_project_thumbnail_survives_ipc_and_a_standby_cable() {
        let mut s = snap();
        s.connections.usb = true;
        s.connections.wifi = true;
        s.using_lan = true;
        s.chats = vec![chat("a", "Waiting", false)];
        let initial = h(&s);
        assert!(initial.lan && !initial.usb);
        assert!(initial.chats[0].icon.is_none());
        assert_eq!(initial.chats[0].initials, "MD");
        s.chats[0].icon_png = Some(mini_display_core::icon::b64_encode(b"thumbnail"));
        let updated: StatusSnapshot = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(h(&updated).chats[0].icon.as_deref(), Some(&b"thumbnail"[..]));
    }

    #[test]
    fn four_rows_in_order_with_the_tick() {
        let rows = h(&snap()).rows;
        assert_eq!(rows.len(), 5, "the board’s four");
        let names: Vec<_> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(names, ["Personal", "Work", "Dev", "Codex", "Fifth"]);
        assert_eq!((rows[0].value.as_str(), rows[0].frac, rows[0].tick), ("9% left", 0.09, Some(0.2)));
        assert!(rows[2].in_use && !rows[0].in_use);
        assert_eq!((rows[3].value.as_str(), rows[3].frac), ("100% left", 1.0), "a real zero");
    }

    #[test]
    fn a_fifth_account_in_use_takes_the_last_row() {
        let mut s = snap();
        s.accounts[2].in_use = false;
        s.accounts[4].in_use = true;
        let names: Vec<_> = h(&s).rows.iter().map(|r| r.label.clone()).collect();
        assert_eq!(names, ["Personal", "Work", "Dev", "Codex", "Fifth"]);
    }

    #[test]
    fn depleted_rows_show_a_full_spent_bar_without_a_pace_tick() {
        for used in [100, 107] {
            let mut a = account("Work", Some(used), Some(50), false);
            for stale in [false, true] {
                a.stale = stale;
                let r = row(&StatusSnapshot::default(), &a, NOW, false);
                assert_eq!((r.value.as_str(), r.frac, r.tick), ("0% left", 1., None));
                assert_eq!(r.metrics.caption, if stale { "Last reading" } else { "Limit reached" });
            }
        }
    }

    #[test]
    fn no_reading_is_never_a_zero() {
        let s = StatusSnapshot { accounts: vec![account("Personal", None, Some(50), false)], ..snap() };
        let r = &h(&s).rows[0];
        assert_eq!((r.value.as_str(), r.tick), ("–", None), "no reading, no tick");
    }

    #[test]
    fn hidden_chats_drop_out_and_the_count_follows() {
        let s = StatusSnapshot {
            chats: vec![chat("a1", "Bugs & Testing", false), chat("b2", "", false), chat("c3", "x", true)],
            ..snap()
        };
        let h = h(&s);
        assert_eq!(h.chats[0].meta, "Mini Display / dev · asked a question");
        assert_eq!(h.chats[0].age, "2 min");
        assert_eq!((h.chats[0].initials.as_str(), h.chats[1].title.as_str()), ("MD", "Waiting"));
        assert_eq!(h.chats.len(), 2);
        let three = StatusSnapshot {
            chats: vec![chat("a", "1", false), chat("b", "2", false), chat("c", "3", false)],
            ..snap()
        };
        assert_eq!(super::Header::new(&three, RefreshState::Ready, NOW, false).chats.len(), 3);
    }

    #[test]
    fn the_desk_note_says_what_happened() {
        assert_eq!(h(&snap()).desk.current.as_deref(), Some("phone"));
        assert!(h(&snap()).desk.note.starts_with("Also tells"));
        let failed = StatusSnapshot { desk_failed: true, ..snap() };
        assert!(h(&failed).desk.note.starts_with("That didn’t"));
        let down = StatusSnapshot { desk: None, ..snap() };
        assert_eq!((h(&down).desk.current, h(&down).desk.note), (None, "Desk Status isn’t answering."));
    }

    #[test]
    fn dot_only_for_visible_chats() {
        assert_eq!(glyph_state(&snap()), (true, false));
        let mut waiting = StatusSnapshot {
            chats: vec![chat("a", "t", false), chat("b", "s", false), chat("c", "t", true)],
            link: "searching".into(),
            ..snap()
        };
        assert_eq!(glyph_state(&waiting), (false, true));
        waiting.chats.clear();
        waiting.tray = "Attention".into();
        assert_eq!(glyph_state(&waiting), (false, false));
    }

    #[test]
    fn the_reload_button_says_what_it_can_do() {
        let h = |r| Header::new(&snap(), r, NOW, false);
        assert_eq!(h(RefreshState::Ready).refresh_tip(), "Refresh ⌘R");
        assert_eq!(h(RefreshState::Checking).refresh_tip(), "Checking usage…");
        let paused = h(RefreshState::Paused(NOW + 600));
        assert!(paused.refresh_tip().starts_with("Usage paused by Anthropic until "));
    }
}
