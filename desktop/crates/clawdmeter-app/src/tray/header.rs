//! What the macOS tray panel shows: the link and the chats waiting, the
//! Desk Status switcher, the waiting chats, and a compact row per account
//! (the board's rows). Pure, so it's tested on every OS; `mac_menu` draws it.

use crate::ago;
use crate::ipc::StatusSnapshot;
use crate::ui::overview::{state_title, wait_text, RefreshState};
use clawdmeter_core::usage::Provider;

/// The most chat rows the panel lists; "View all N in Clawdmeter" follows
/// when more are waiting.
pub const CHAT_ROWS: usize = 2;
/// The most account rows (the board's four).
pub const ACCOUNT_ROWS: usize = 4;

/// One waiting chat.
#[derive(Debug, Clone, PartialEq)]
pub struct Chat {
    /// What Hide sends.
    pub episode: String,
    /// The project's initials, in the badge.
    pub initials: String,
    /// "Project / workspace / 2 min".
    pub meta: String,
    /// The chat's title ("Waiting" when it has none).
    pub title: String,
}

/// One account's compact row.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// Its name.
    pub label: String,
    /// "91%", or "--%" unread (no data is never a zero).
    pub value: String,
    /// The fill, 0..=1.
    pub frac: f64,
    /// The pace tick, 0..=1, with a reading.
    pub tick: Option<f64>,
    /// The account the board shows (a dot after the name).
    pub in_use: bool,
    /// Old numbers: drawn dim.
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
    /// "Connected", "Board disconnected", "Bluetooth unavailable", …
    pub title: &'static str,
    /// The board is linked (the dot before the title is green).
    pub connected: bool,
    /// Chats waiting (not hidden): " · N chats waiting" after the title.
    pub waiting: usize,
    /// The board's name, or what to do about missing data.
    pub detail: String,
    /// "updated 6 min ago", after the detail.
    pub age: Option<String>,
    /// What the reload button in the corner can do.
    pub refresh: RefreshState,
    /// The Desk Status switcher.
    pub desk: DeskRow,
    /// Every chat waiting, oldest first; the panel lists [`CHAT_ROWS`].
    pub chats: Vec<Chat>,
    /// Up to [`ACCOUNT_ROWS`], in the owner's order.
    pub rows: Vec<Row>,
    /// The footer's speaker: the chime on this computer is on
    /// (`desktop_chime`, the Overview's switch).
    pub chime: bool,
    /// The footer's update icon: what it offers (`tray::update_offer`; the
    /// tray sets it).
    pub update: Option<super::Update>,
    /// Whose endpoint the numbers come from: the paused text names it.
    pub provider: Provider,
}

impl Header {
    /// Build from the tray's snapshot. `desktop_chime` is the chime on this
    /// computer (the footer's speaker); `refresh` is the reload button's
    /// state (`overview::refresh_state`, a press included).
    pub fn new(s: &StatusSnapshot, desktop_chime: bool, refresh: RefreshState, now: i64) -> Self {
        let connected = s.link == "connected";
        let title = match s.link.as_str() {
            "connected" | "no_adapter" => state_title(s),
            _ => "Board disconnected",
        };
        let board = s
            .device_env
            .as_deref()
            .and_then(crate::boards::board)
            .map_or_else(|| "Clawdmeter".to_owned(), |b| b.name.to_owned());
        let (detail, age) = if s.logged_out {
            ("Open Claude Code to sign in".into(), None)
        } else if s.account.is_none() {
            (board, Some("no usage data yet".to_owned()))
        } else {
            // A pause outlasts any check, so it takes the age's place: it
            // says why the numbers are old and until when.
            let age = match refresh {
                RefreshState::Paused(until) => Some(format!("paused until {}", clock(until))),
                _ => s.age(now).map(|age| format!("updated {}", ago(age))),
            };
            (board, age)
        };
        let chats: Vec<Chat> = s.chats.iter().filter(|c| !c.hidden).map(|c| chat(c, now)).collect();
        Header {
            title,
            connected,
            waiting: chats.len(),
            detail,
            age,
            refresh,
            desk: desk(s),
            chats,
            rows: board_rows(&s.accounts).into_iter().map(row).collect(),
            chime: desktop_chime,
            update: None,
            provider: super::provider(s),
        }
    }

    /// " · 3 chats waiting", or nothing.
    pub fn waiting_text(&self) -> Option<String> {
        match self.waiting {
            0 => None,
            1 => Some(" · 1 chat waiting".into()),
            n => Some(format!(" · {n} chats waiting")),
        }
    }

    /// "View all 3 in Clawdmeter", when more are waiting than listed.
    pub fn view_all(&self) -> Option<String> {
        (self.chats.len() > CHAT_ROWS).then(|| format!("View all {} in Clawdmeter ›", self.chats.len()))
    }

    /// The reload button's tooltip.
    pub fn refresh_tip(&self) -> String {
        match self.refresh {
            RefreshState::Ready => "Refresh usage".into(),
            RefreshState::Checking => "Checking usage…".into(),
            RefreshState::Wait(secs) => format!("Can check again in {}", wait_text(secs)),
            RefreshState::Paused(until) => clawdmeter_core::usage::paused_message_by(
                self.provider,
                until,
                clawdmeter_core::platform::utc_offset_secs(),
            )
            .trim_end_matches('.')
            .to_owned(),
        }
    }
}

/// The menu bar glyph's state: the outline fades while the board is away,
/// and the dot shows while a chat waits (or a hook alert is up).
pub fn glyph_state(s: &StatusSnapshot) -> (bool, bool) {
    let waiting = s.chats.iter().any(|c| !c.hidden) || s.tray_state() == crate::art::TrayState::Attention;
    (s.link == "connected", waiting)
}

fn desk(s: &StatusSnapshot) -> DeskRow {
    let note = if s.desk.is_none() {
        "Desk Status isn't answering."
    } else if s.desk_failed {
        "That didn't go through. Try again."
    } else {
        "Also tells your PM chat, like your Desk Status page."
    };
    DeskRow { current: s.desk.clone(), pending: s.desk_pending, note }
}

fn chat(c: &crate::ipc::ChatSnap, now: i64) -> Chat {
    let mut meta = c.project.clone();
    if !c.workspace.is_empty() && c.workspace != c.project {
        meta.push_str(&format!(" / {}", c.workspace));
    }
    meta.push_str(&format!(" / {}", waited(now - c.since)));
    Chat {
        episode: c.episode.clone(),
        initials: clawdmeter_core::orca::initials(&c.project),
        meta,
        title: if c.title.is_empty() { "Waiting".into() } else { c.title.clone() },
    }
}

/// The board's four: the first in the owner's order, with the account in
/// use in the last place when it's further down (`Engine::board_accounts`).
fn board_rows(all: &[crate::ipc::AccountRowSnap]) -> Vec<&crate::ipc::AccountRowSnap> {
    let mut rows: Vec<&crate::ipc::AccountRowSnap> = all.iter().take(ACCOUNT_ROWS).collect();
    if rows.len() == ACCOUNT_ROWS && !rows.iter().any(|a| a.in_use) {
        if let Some(used) = all.iter().skip(ACCOUNT_ROWS).find(|a| a.in_use) {
            rows[ACCOUNT_ROWS - 1] = used;
        }
    }
    rows
}

fn row(a: &crate::ipc::AccountRowSnap) -> Row {
    Row {
        label: a.label.clone(),
        value: a.pct.map_or_else(|| "--%".to_owned(), |p| format!("{p}%")),
        frac: f64::from(a.pct.unwrap_or(0).min(100)) / 100.0,
        tick: a.expected.filter(|_| a.pct.is_some()).map(|e| f64::from(e.min(100)) / 100.0),
        in_use: a.in_use,
        stale: a.stale,
    }
}

/// "just now", "12 min", "2 h 5 min".
fn waited(secs: i64) -> String {
    let m = secs.max(0) / 60;
    match m {
        0 => "just now".into(),
        1..=59 => format!("{m} min"),
        _ => format!("{} h {} min", m / 60, m % 60),
    }
}

/// "14:20", local time: when a pause ends (`usage::paused_clock`).
fn clock(at: i64) -> String {
    clawdmeter_core::usage::paused_clock(at, clawdmeter_core::platform::utc_offset_secs())
}

#[cfg(test)]
mod tests {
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
            episode: ep.into(),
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
        Header::new(s, false, RefreshState::Ready, NOW)
    }

    #[test]
    fn the_status_line_names_the_board_and_its_age() {
        let h = h(&snap());
        assert_eq!((h.title, h.connected), ("Connected", true));
        assert_eq!((h.detail.as_str(), h.age.as_deref()), ("AMOLED 2.16", Some("updated 1 min ago")));
        assert_eq!(h.waiting_text(), None);
    }

    #[test]
    fn a_board_away_says_disconnected() {
        let s = StatusSnapshot { link: "searching".into(), tray: "Searching".into(), ..snap() };
        assert_eq!((h(&s).title, h(&s).connected), ("Board disconnected", false));
        let off = StatusSnapshot { link: "no_adapter".into(), ..s };
        assert_eq!(h(&off).title, "Bluetooth unavailable");
    }

    #[test]
    fn signed_out_says_what_to_do() {
        let s = StatusSnapshot { logged_out: true, ..snap() };
        assert_eq!((h(&s).detail.as_str(), h(&s).age), ("Open Claude Code to sign in", None));
    }

    #[test]
    fn four_rows_in_order_with_the_tick() {
        let rows = h(&snap()).rows;
        assert_eq!(rows.len(), ACCOUNT_ROWS, "the board's four");
        let names: Vec<_> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(names, ["Personal", "Work", "Dev", "Codex"]);
        assert_eq!((rows[0].value.as_str(), rows[0].frac, rows[0].tick), ("91%", 0.91, Some(0.8)));
        assert!(rows[2].in_use && !rows[0].in_use);
        assert_eq!((rows[3].value.as_str(), rows[3].frac), ("0%", 0.0), "a real zero");
    }

    #[test]
    fn a_fifth_account_in_use_takes_the_last_row() {
        let mut s = snap();
        s.accounts[2].in_use = false;
        s.accounts[4].in_use = true;
        let names: Vec<_> = h(&s).rows.iter().map(|r| r.label.clone()).collect();
        assert_eq!(names, ["Personal", "Work", "Dev", "Fifth"]);
    }

    #[test]
    fn no_reading_is_never_a_zero() {
        let s = StatusSnapshot { accounts: vec![account("Personal", None, Some(50), false)], ..snap() };
        let r = &h(&s).rows[0];
        assert_eq!((r.value.as_str(), r.tick), ("--%", None), "no reading, no tick");
    }

    #[test]
    fn hidden_chats_drop_out_and_the_count_follows() {
        let s = StatusSnapshot {
            chats: vec![chat("a1", "Bugs & Testing", false), chat("b2", "", false), chat("c3", "x", true)],
            ..snap()
        };
        let h = h(&s);
        assert_eq!(h.waiting, 2);
        assert_eq!(h.waiting_text().as_deref(), Some(" · 2 chats waiting"));
        assert_eq!(h.chats[0].meta, "Mini Display / dev / 2 min");
        assert_eq!((h.chats[0].initials.as_str(), h.chats[1].title.as_str()), ("MD", "Waiting"));
        assert_eq!(h.view_all(), None, "both listed");
        let three = StatusSnapshot {
            chats: vec![chat("a", "1", false), chat("b", "2", false), chat("c", "3", false)],
            ..snap()
        };
        assert_eq!(
            super::Header::new(&three, false, RefreshState::Ready, NOW).view_all().as_deref(),
            Some("View all 3 in Clawdmeter ›")
        );
        let one = StatusSnapshot { chats: vec![chat("a", "1", false)], ..snap() };
        assert_eq!(
            super::Header::new(&one, false, RefreshState::Ready, NOW).waiting_text().as_deref(),
            Some(" · 1 chat waiting")
        );
    }

    #[test]
    fn the_desk_note_says_what_happened() {
        assert_eq!(h(&snap()).desk.current.as_deref(), Some("phone"));
        assert!(h(&snap()).desk.note.starts_with("Also tells"));
        let failed = StatusSnapshot { desk_failed: true, ..snap() };
        assert!(h(&failed).desk.note.starts_with("That didn't"));
        let down = StatusSnapshot { desk: None, ..snap() };
        assert_eq!((h(&down).desk.current, h(&down).desk.note), (None, "Desk Status isn't answering."));
    }

    #[test]
    fn the_glyph_dot_follows_chats_and_alerts() {
        assert_eq!(glyph_state(&snap()), (true, false));
        let waiting = StatusSnapshot { chats: vec![chat("a", "t", false)], link: "searching".into(), ..snap() };
        assert_eq!(glyph_state(&waiting), (false, true), "the dot stays while the board is away");
        let hidden = StatusSnapshot { chats: vec![chat("a", "t", true)], ..snap() };
        assert_eq!(glyph_state(&hidden), (true, false));
        let alert = StatusSnapshot { tray: "Attention".into(), ..snap() };
        assert_eq!(glyph_state(&alert), (true, true));
    }

    #[test]
    fn the_reload_button_says_what_it_can_do() {
        let h = |r| Header::new(&snap(), false, r, NOW);
        assert_eq!(h(RefreshState::Ready).refresh_tip(), "Refresh usage");
        assert_eq!(h(RefreshState::Checking).refresh_tip(), "Checking usage…");
        assert_eq!(h(RefreshState::Wait(100)).refresh_tip(), "Can check again in 1 min 40 s");
        let paused = h(RefreshState::Paused(NOW + 600));
        assert!(paused.refresh_tip().starts_with("Usage paused by Anthropic until "));
        assert!(paused.age.as_deref().is_some_and(|a| a.starts_with("paused until ")), "{:?}", paused.age);
    }

    #[test]
    fn the_footer_shows_the_chime() {
        assert!(!Header::new(&snap(), false, RefreshState::Ready, NOW).chime);
        assert!(Header::new(&snap(), true, RefreshState::Ready, NOW).chime);
    }
}
