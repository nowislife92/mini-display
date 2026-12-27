//! The daemon's decisions, with no I/O: what to poll, when, and what to write
//! to the device. The runtime (app crate) feeds it events, poll results and
//! the clock, and performs the writes it asks for.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::SystemTime;

use crate::account_list::{self, AccountList};
use crate::board_v2::{BoardV2, NightClock, V2Settings, V2Write};
use crate::desk::DeskView;
use crate::orca::{RepoBadge, Snapshot};
use crate::runs_out::Restart;
use chrono::{DateTime, TimeZone, Utc};

use crate::attention::{Alert, AttentionState};
use crate::backoff::SavedBlock;
use crate::cadence::{heartbeat_due, AccountClock, Cadence, PollReason, Scheduler};
use crate::config::{ButtonAction, ClockMode, DeviceLayout, DisplaySleep, Palette, QuietHours, ResetTime, Settings};
use crate::events::{Activity, HookEvent, Signal};
use crate::payload::{account_name, clock_fields, quiet_countdown, Payload};
use crate::platform::Appearance;
use crate::probe::{self, Plan as ProbePlan, Source};
use crate::rate::{Mood, RateTracker};
use crate::selector::PlanSelector;
use crate::usage::{AccountState, Provider, UsageError, UsageReading, STALE_AFTER_MISSES};

/// `a` changes are sent at most this often (s).
pub const ACTIVITY_MIN_INTERVAL: i64 = 5;
/// `e`/`es` ride along for this long after the event (s), so a device that
/// reconnects or reboots later doesn't react to an old event.
pub const EVENT_FRESH_SECS: i64 = 60;

/// An unchanged account list goes out again this often, well inside the
/// board's five minutes (`MA_TTL_MS`) before it drops one.
pub const LIST_RESEND_SECS: i64 = 60;

/// Why a write happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteKind {
    /// Fresh `/usage` numbers.
    Poll,
    /// Attention alert or clear.
    Attention,
    /// A hook event / activity / session-count change.
    Event,
    /// Keep-alive replay.
    Heartbeat,
    /// Every account is logged out: `{"ok":false}`.
    NoData,
}

/// A write the runtime should perform.
#[derive(Debug, Clone, PartialEq)]
pub struct Write {
    /// What to send.
    pub payload: Payload,
    /// Why.
    pub kind: WriteKind,
}

/// Host facts the payload needs at write time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HostClock {
    /// Local UTC offset (s), for `t`.
    pub utc_offset_secs: i64,
    /// `clock = auto` resolves to 12h.
    pub prefers_12h: bool,
}

/// A `/usage` poll to run now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PollPlan {
    /// Why (the earliest-due account's reason).
    pub reason: PollReason,
    /// The accounts due now; the rest wait (cadence, gap or backoff).
    pub accounts: Vec<PathBuf>,
    /// How to read each of `accounts` (same order): the probe, `/usage`, or
    /// a reading known without a call ([`crate::probe::choose_source`]).
    pub plans: Vec<ProbePlan>,
}

/// One account's last poll error, for the settings window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountError {
    /// The account (config dir).
    pub dir: PathBuf,
    /// What to tell the user.
    pub message: String,
    /// The app is retrying on its own (rate limit, timeout, odd output);
    /// otherwise the user has to act.
    pub retrying: bool,
}

/// Snapshot for the tray / status output.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EngineStatus {
    /// Account shown on the device.
    pub active_account: Option<PathBuf>,
    /// Orca or the automatic selection, independent of a board pin.
    pub menu_account: Option<PathBuf>,
    /// Its latest numbers.
    pub reading: Option<UsageReading>,
    /// Seconds since those numbers were read.
    pub age_secs: Option<i64>,
    /// Three misses in a row on the shown account.
    pub stale: bool,
    /// Every account failed with a login problem.
    pub logged_out: bool,
    /// Per-account last error, for the settings window.
    pub errors: Vec<AccountError>,
    /// An attention alert is up.
    pub attention: bool,
    /// Hook activity level 0-3.
    pub activity: u8,
    /// Sessions active in the last 5 min.
    pub sessions: u32,
    /// Hooks have been seen (fast clock available).
    pub hooks: bool,
    /// Mood from the rate math.
    pub mood: Option<Mood>,
    /// Unix seconds of the next scheduled poll.
    pub next_poll_at: Option<i64>,
    /// Earliest scheduled board refresh. A Mac click checks immediately.
    pub refresh_at: Option<i64>,
    /// At least one endpoint could not be reached.
    pub offline: bool,
    /// First disconnected retry (Unix seconds).
    pub retry_at: Option<i64>,
    /// The usage endpoint has blocked the shown account (a 429) until then:
    /// nothing asks it before.
    pub paused_until: Option<i64>,
    /// At least one Claude or Codex usage check is in progress.
    pub polling: bool,
    /// The newest sign of Claude working on any Claude account, as unix
    /// seconds: now, while a Claude Code turn is running by the hook events
    /// ([`Activity::working`]); else the latest prompt or tool hook event
    /// or rise in an account's usage on a real poll ([`UsageMark`], the
    /// only sign without the hooks). `None`: none seen. A replay, a failed
    /// poll, a reading with nothing to compare and a Codex account's usage
    /// are no sign. A reader takes any change of the value as work (the
    /// order of two values means nothing after a step of the clock). Read
    /// by the tray for `keep_awake = claude`; nothing is polled for it.
    pub claude_work_at: Option<i64>,
    /// Every account in `account_order`, as the board's rows and the
    /// Overview show them.
    pub accounts: Vec<AccountRow>,
    /// Host-only usage and spend details, separate from the board payload.
    pub usage: crate::summary::UsageSummary,
    /// Every waiting Orca chat, oldest first (hidden ones flagged).
    pub chats: Vec<ChatRow>,
    /// Desk Status as shown.
    pub desk: DeskView,
    /// The board's night clock is up (the computer is locked, or the
    /// board's own toggle).
    pub night: bool,
}

/// One account's row (board v2 and the app's Overview).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRow {
    /// Its folder.
    pub folder: PathBuf,
    /// Its name (`account_labels`, else the folder's).
    pub label: String,
    /// Weekly % (spend % for a spend-capped account); `None` unread.
    pub pct: Option<u32>,
    /// Where the bar should be by now (the pace tick).
    pub expected: Option<u32>,
    /// When the week resets (unix seconds).
    pub resets_at: Option<i64>,
    /// When an extra reset started the week over.
    pub since: Option<i64>,
    /// "out in 12h", "on pace", "limit reached".
    pub runs_out: Option<String>,
    /// The account the device shows.
    pub in_use: bool,
    /// A Codex account.
    pub provider: Provider,
    /// Last successful reading for this account, independent of the active account.
    pub read_at: Option<i64>,
    /// Its numbers are stale or a newer poll failed.
    pub stale: bool,
    /// What the next start needs to know an extra reset again.
    pub restarts: (Restart, Restart),
}

/// One waiting chat (board v2 and the app).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRow {
    /// Provider reported by Orca. The CLI does not expose a per-chat account ID.
    pub agent: String,
    /// Base64-encoded 36px PNG, absent until the project icon has been prepared.
    pub icon_png: Option<String>,
    /// The episode id (what Hide names).
    pub episode: String,
    /// Brief description of the wait, without message contents.
    pub activity: String,
    /// Project.
    pub project: String,
    /// Workspace.
    pub workspace: String,
    /// Title.
    pub title: String,
    /// When it started waiting (unix seconds).
    pub since: i64,
    /// Hidden by the owner.
    pub hidden: bool,
}

fn sound_event(e: &crate::warnings::Event) -> Option<usize> {
    use crate::warnings::Notice;
    match e.notice {
        Notice::Back => Some(1),
        Notice::Threshold(100) => Some(3),
        Notice::Forecast if e.lane == "week" => Some(2),
        _ => None,
    }
}

/// A write to the board, of any kind ([`Engine::next_outgoing`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Outgoing {
    /// The usage payload.
    Usage(Box<Write>),
    /// The account list.
    List(AccountList),
    /// A board v2 write.
    V2(V2Write),
    /// Metadata, or one ephemeral event with its delivery receipt.
    Mini(Vec<u8>, Option<crate::warnings::Event>),
}

/// Where a Claude account's main meter stood at its last answer, and how
/// many probe messages have gone out since, to tell the next rise
/// ([`UsageMark::rose`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct UsageMark {
    pct: u32,
    /// Probe messages sent since `pct` was read (a probe that missed
    /// counts: its message may have gone out).
    probes: u32,
}

impl UsageMark {
    /// Take a new reading of the meter (`probed`: a probe message was sent
    /// for it). True when usage rose since the last reading by more than
    /// the probes sent in between explain. The mark follows the meter
    /// either way, so what the probes added never adds up.
    ///
    /// The allowance is one point for each probe: its messages are tiny,
    /// but they are usage, and an idle account's meter ticks over on them
    /// alone. Without it, or with one point in all, those ticks would read
    /// as work for as long as the 5-hour window runs.
    fn rose(&mut self, pct: u32, probed: bool) -> bool {
        let probes = self.probes + u32::from(probed);
        let rose = pct > self.pct.saturating_add(probes);
        *self = UsageMark { pct, probes: 0 };
        rose
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Immediate {
    Network,
    Manual,
}

/// The daemon state machine.
#[derive(Debug)]
pub struct Engine {
    /// Saved alert receipts per account.
    pub warnings: crate::warnings::Warnings,
    /// Recent notices, for the app and the device.
    pub notices: std::collections::VecDeque<crate::warnings::Event>,
    /// Local metering results keyed by distinct resolved root.
    pub reports: BTreeMap<PathBuf, crate::cost::Report>,
    /// Maps each account to its history. A shared root must only be totaled once.
    pub histories: BTreeMap<PathBuf, PathBuf>,
    settings: Settings,
    scheduler: Scheduler,
    // One outstanding request per folder. A press or path change arriving
    // during a poll must survive that poll's result, even in the same second.
    immediate: BTreeMap<PathBuf, Immediate>,
    last_network_edge: Option<i64>,
    activity: Activity,
    attention: AttentionState,
    selector: PlanSelector<PathBuf>,
    accounts: BTreeMap<PathBuf, AccountState>,
    in_flight: Vec<PathBuf>,
    /// Codex accounts being polled ([`Engine::begin_codex_poll`]).
    codex_in_flight: Vec<PathBuf>,
    /// The shown Codex account's sign-in died and no account has a reading
    /// left: the device gets "no data" rather than keep its numbers.
    codex_gone: bool,
    /// The shown account: [`Engine::shown_choice`].
    active: Option<PathBuf>,
    /// The selector's pick: the account whose usage rose most recently.
    auto_active: Option<PathBuf>,
    /// The shown account changed to numbers read earlier (a new choice for
    /// the device, an account removed, the shown one dropping out), or
    /// a reconnect resends an account the device never had as a poll: the
    /// next write sends them as a replay.
    shown_changed: bool,
    /// The shown account is the selector's pick (`al`), as last worked
    /// out, so a change is noticed.
    shown_auto: bool,
    /// Only `al` changed (the same account picked another way): it goes
    /// out at once like a device setting, so not while the numbers are
    /// stale, as any ok write would keep the device from showing them
    /// stale; the next poll or alert carries it then.
    mode_changed: bool,
    /// The account whose numbers last went out as a poll, so in the
    /// device's rate math.
    polled_account: Option<PathBuf>,
    rate: RateTracker,
    /// The Claude account whose readings are in `rate`.
    rate_account: Option<PathBuf>,
    /// The user's home, so the device's account name reads `~/.codex`
    /// ([`Engine::set_home`]).
    home: Option<PathBuf>,
    hooks_installed: bool,
    /// The connected board takes the account list (its INFO's `ma`).
    device_multi: bool,
    mac_brightness: Option<u8>,
    device_mini: bool,
    supports_limit_alert: bool,
    supports_bell: bool,
    mini_sent: Vec<u8>,
    mini_at: i64,
    mini_events: std::collections::VecDeque<crate::warnings::Event>,
    mac_sounds: std::collections::VecDeque<usize>,
    /// The account list the board last got, and when.
    sent_list: Option<AccountList>,
    sent_list_at: i64,
    /// Board v2: chats, Desk Status, night clock, brightness, icons.
    v2: BoardV2,
    /// The board's own night-clock toggle, until the next lock or unlock.
    board_night: Option<bool>,
    /// The last write was the usage payload (it doesn't take two ticks in
    /// a row while something else waits).
    last_out_usage: bool,
    fresh_poll: bool,
    logged_out: bool,
    last_write: Option<i64>,
    sent_seq: u32,
    sent_a: Option<u8>,
    sent_a_at: i64,
    sent_n: Option<u32>,
    /// The liveliness the device last got (`lv`).
    sent_lv: Option<u8>,
    /// The attention animation the device last got (`aa`).
    sent_aa: Option<u16>,
    /// The pace marker the device last got (`pm`).
    sent_pm: Option<u8>,
    /// How the meters say when a window resets, as the device last got it (`rt`).
    sent_rt: Option<u8>,
    /// The screensaver minutes the device last got (`ss`).
    sent_ss: Option<u8>,
    /// Face on tap as the device last got it (`pk`).
    sent_pk: Option<u8>,
    /// Display sleep as the device last got it (`ds`).
    sent_ds: Option<u8>,
    /// The quiet hours its last `qs`/`qe` counted down to; `None` when it
    /// got none.
    sent_quiet: Option<QuietHours>,
    /// The button actions the device last got (`k1`, `k2`, `k3`).
    sent_k: Option<[u32; 3]>,
    /// Last `th` sent.
    sent_th: Option<Palette>,
    /// The OS's light/dark mode, which picks System's or Solarized's palette.
    appearance: Appearance,
    /// The clock's hour format the device last got (`tf`; 0 = no clock).
    sent_tf: Option<u8>,
    /// Whether that write carried the title clock (`t`), not just `lt`.
    sent_clock_on: Option<bool>,
    last_event_ts: Option<i64>,
    /// When a Claude account's usage last rose on a real poll
    /// ([`EngineStatus::claude_work_at`]).
    claude_rise_at: Option<i64>,
    /// Each Claude account's meter at its last sign of work.
    usage_marks: BTreeMap<PathBuf, UsageMark>,
    /// Latest prompt or tool activity that names no configured account.
    unattributed_activity: Option<i64>,
    /// A `claude` binary was found, so the probe can run.
    claude_found: bool,
    /// Listed folders that don't exist: planned as the idle source, never
    /// the probe ([`Engine::set_missing_folders`]).
    missing_folders: Vec<PathBuf>,
    /// A new alert should chime on this computer (`desktop_chime`).
    desktop_chime_due: bool,
    desktop_event: usize,
    /// The Claude account Orca launches new chats with ([`Engine::set_orca_active`]).
    orca_active: Option<PathBuf>,
}

/// A Codex account that can't be read until its sign-in is renewed: no
/// sign-in, or a token that has expired or was refused (never refreshed here).
fn codex_signed_out(e: &UsageError) -> bool {
    e.is_auth() || matches!(e, UsageError::TokenExpired | UsageError::TokenRejected)
}

/// `mini-2.10.5` as numbers. `None` for any other kind of version.
pub fn board_version(v: &str) -> Option<(u32, u32, u32)> {
    let mut parts = v.strip_prefix("mini-")?.split('.').map(|n| n.parse().ok());
    Some((parts.next()??, parts.next()??, parts.next()??))
}

/// The longest one round of polls takes with the Mac awake: other accounts
/// may each wait a minute for the Keychain.
const ALERT_HANDOVER_SECS: i64 = 180;

fn utc(now: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(now, 0).single().unwrap_or_default()
}

impl Engine {
    /// A fresh engine; the first `poll_due` fires immediately.
    pub fn new(settings: Settings) -> Self {
        let cadence = Cadence::from_settings(settings.poll_interval, settings.poll_interval_explicit);
        Engine {
            settings,
            warnings: Default::default(),
            notices: Default::default(),
            reports: Default::default(),
            histories: Default::default(),
            scheduler: Scheduler::new(cadence),
            immediate: BTreeMap::new(),
            last_network_edge: None,
            activity: Activity::default(),
            attention: AttentionState::default(),
            selector: PlanSelector::default(),
            accounts: BTreeMap::new(),
            in_flight: Vec::new(),
            codex_in_flight: Vec::new(),
            codex_gone: false,
            active: None,
            auto_active: None,
            orca_active: None,
            shown_changed: false,
            shown_auto: false,
            mode_changed: false,
            polled_account: None,
            rate: RateTracker::default(),
            rate_account: None,
            home: None,
            hooks_installed: false,
            device_multi: false,
            mac_brightness: None,
            device_mini: false,
            supports_limit_alert: false,
            supports_bell: false,
            mini_sent: Vec::new(),
            mini_at: 0,
            mini_events: Default::default(),
            mac_sounds: Default::default(),
            sent_list: None,
            sent_list_at: 0,
            v2: BoardV2::default(),
            board_night: None,
            last_out_usage: false,
            fresh_poll: false,
            logged_out: false,
            last_write: None,
            sent_seq: 0,
            sent_a: None,
            sent_a_at: i64::MIN / 2,
            sent_n: None,
            sent_lv: None,
            sent_aa: None,
            sent_pm: None,
            sent_rt: None,
            sent_ss: None,
            sent_pk: None,
            sent_ds: None,
            sent_quiet: None,
            sent_k: None,
            sent_th: None,
            appearance: Appearance::default(),
            sent_tf: None,
            sent_clock_on: None,
            last_event_ts: None,
            claude_rise_at: None,
            usage_marks: BTreeMap::new(),
            unattributed_activity: None,
            claude_found: true,
            missing_folders: Vec::new(),
            desktop_chime_due: false,
            desktop_event: 0,
        }
    }

    /// The user's home folder: account names on the device (`an`) are
    /// written under it as `~/…`, as the app writes them.
    pub fn set_home(&mut self, home: PathBuf) {
        self.home = Some(home);
    }

    /// Current settings.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The OS's light/dark mode. With a theme that follows it (System,
    /// Solarized), a change goes out as a new `th` on the next write check.
    pub fn set_appearance(&mut self, appearance: Appearance) {
        self.appearance = appearance;
    }

    /// The palette the device gets as `th`, a following theme resolved.
    pub fn colors(&self) -> Palette {
        self.settings.colors(self.appearance)
    }

    /// The quiet hours the device counts down to (`qs`/`qe`), when display
    /// sleep goes by them.
    fn quiet_hours(&self) -> Option<QuietHours> {
        (self.settings.display_sleep == DisplaySleep::QuietHours || self.settings.quiet_sound)
            .then_some(self.settings.quiet_hours)
    }

    /// Apply re-read settings (the config is re-read every few seconds).
    pub fn update_settings(&mut self, settings: Settings) {
        if settings == self.settings {
            return;
        }
        self.scheduler.cadence = Cadence::from_settings(settings.poll_interval, settings.poll_interval_explicit);
        // A newly added account has never been polled, so it is due at once.
        let accounts_changed =
            settings.config_dirs != self.settings.config_dirs || settings.codex_dirs != self.settings.codex_dirs;
        if accounts_changed {
            self.accounts.retain(|k, _| settings.config_dirs.contains(k) || settings.codex_dirs.contains(k));
            self.usage_marks.retain(|k, _| settings.config_dirs.contains(k));
        }
        self.mini_events
            .retain(|e| !settings.warnings_off.contains(&e.folder) && settings.accounts().any(|(d, _)| d == &e.folder));
        self.settings = settings;
        // Chats turned off: a ding waiting for them goes too.
        let s = self.v2_settings();
        self.v2.settle_ding(&s);
        if !self.settings.project_icons {
            self.v2.clear_icons();
        } else if !self.settings.orca_chats {
            self.v2.stop_icons();
        }
        // A removed account leaves the automatic choice now, not at the next
        // poll. The others' values haven't changed, so no rise is recorded.
        if accounts_changed {
            self.immediate.retain(|dir, _| self.settings.accounts().any(|(d, _)| d == dir));
            self.auto_active = self.pick_auto();
        }
        self.reshow();
    }

    /// The Claude account Orca launches new chats with (`orca account
    /// list`), or `None`. With "Show on device" on automatic it's the account
    /// in use: the one shown, and the dot on the board and in the app.
    pub fn set_orca_active(&mut self, home: Option<PathBuf>) {
        if home != self.orca_active {
            if let Some(h) = &home {
                log::info!("orca's account: {}", h.display());
            }
            self.orca_active = home;
            self.reshow();
        }
    }

    /// Put the shown account right after a change of choice.
    fn reshow(&mut self) {
        // A new choice on the Overview or in the tray, or the shown account removed,
        // shows at once with the numbers already read for that account. They
        // go out as a replay: they aren't a new reading.
        let shown = self.shown_choice();
        let auto = self.shows_auto_named();
        if shown != self.active {
            if let Some(a) = &shown {
                log::info!("active plan: {}", a.display());
            }
            // With only unread accounts on the board, the hidden one's
            // numbers must leave it too.
            self.shown_changed |= shown.is_some() || self.auto_active.is_some();
            self.active = shown;
        } else if auto != self.shown_auto {
            // The same account picked another way (`al`: the selector's
            // pick, then chosen) goes out like a device setting, so the
            // device names it.
            self.mode_changed |= shown.is_some();
        }
        self.shown_auto = auto;
    }

    /// Whether events.log exists.
    pub fn set_hooks_installed(&mut self, installed: bool) {
        self.hooks_installed = installed;
    }

    /// History from events.log at start-up (no `e` is emitted for it).
    pub fn seed_events(&mut self, events: &[HookEvent]) {
        self.activity.seed(events);
    }

    /// The extra resets known before this start.
    pub fn seed_restarts(&mut self, folder: &std::path::Path, week: &Restart, session: &Restart) {
        if let Some(dir) = self.settings.accounts().map(|(d, _)| d).find(|d| *d == folder).cloned() {
            let st = self.accounts.entry(dir).or_default();
            (st.week_restart, st.session_restart) = (week.clone(), session.clone());
        }
    }

    /// Readings kept by a version that didn't look for them, to find an extra reset in the
    /// windows still running (`(series, end)` for the week and the session).
    pub fn seed_readings(
        &mut self,
        folder: &std::path::Path,
        week: (&[(i64, u32)], Option<i64>),
        session: (&[(i64, u32)], Option<i64>),
    ) {
        let Some(dir) = self.settings.accounts().map(|(d, _)| d).find(|d| *d == folder).cloned() else { return };
        let st = self.accounts.entry(dir).or_default();
        for (restart, (series, end)) in [(&mut st.week_restart, week), (&mut st.session_restart, session)] {
            series.iter().for_each(|&(at, used)| restart.observe(at, used, end));
        }
    }

    /// One live hook event.
    pub fn on_hook_event(&mut self, ev: &HookEvent, now: i64) {
        if ev.kind.sends_messages() {
            match ev.account.as_ref().and_then(|a| self.settings.config_dirs.iter().find(|d| *d == a)) {
                Some(d) => self.accounts.entry(d.clone()).or_default().note_activity(ev.ts),
                None => self.unattributed_activity = self.unattributed_activity.max(Some(ev.ts)),
            }
        }
        match self.activity.ingest(ev) {
            Signal::Prompt { .. } => {
                self.scheduler.on_prompt(now);
                self.last_event_ts = Some(now);
            }
            Signal::Stop => {
                self.scheduler.on_stop(now);
                self.last_event_ts = Some(now);
            }
            Signal::Tool | Signal::Other => {}
        }
    }

    /// One tick's attention files.
    /// Alerts of a kind the user turned off (`alert_on`) are dropped here,
    /// so neither the device nor the tray sees them.
    pub fn on_attention(&mut self, alert: Option<Alert>, clears: &HashMap<String, SystemTime>) -> bool {
        let alert = alert.filter(|a| self.settings.alert_on.allows(a.kind));
        let raised = self.attention.ingest(alert, clears);
        if raised && self.settings.desktop_chime {
            self.desktop_event = 4;
            self.desktop_chime_due = true;
        }
        raised
    }

    /// A new alert went up since the last call and `desktop_chime` is on:
    /// play the chime on this computer.
    pub fn take_desktop_chime(&mut self) -> bool {
        std::mem::take(&mut self.desktop_chime_due)
    }

    /// End an alert past its time to live (see [`AttentionState::expire`]).
    pub fn expire_attention(&mut self, now: SystemTime) -> bool {
        self.attention.expire(now)
    }

    /// The device says the user dismissed the alert there (or it timed out).
    /// Returns the alert it ended, if it was up there.
    pub fn on_device_dismissed(&mut self) -> Option<Alert> {
        self.attention.dismissed()
    }

    /// A deliberate Mac refresh requests one fresh reading from each
    /// account, even if a previous attempt is still winding down.
    pub fn request_refresh(&mut self, _now: i64) {
        for (dir, _) in self.settings.accounts() {
            self.immediate.insert(dir.clone(), Immediate::Manual);
        }
    }

    /// Board REQ notifications follow the automatic polling cadence.
    pub fn request_device_refresh(&mut self, now: i64) {
        self.scheduler.request(now);
    }

    fn immediate_due(&self, dir: &PathBuf) -> bool {
        match self.immediate.get(dir) {
            Some(Immediate::Manual) => true,
            // A change of network cannot shorten an explicit provider rate limit.
            Some(Immediate::Network) => !self.accounts.get(dir).is_some_and(|a| a.backoff.throttled()),
            None => false,
        }
    }

    fn start_attempt(&mut self, dir: &PathBuf, now: i64) {
        let st = self.accounts.entry(dir.clone()).or_default();
        if self.immediate.remove(dir).is_some() && !st.backoff.throttled() {
            st.backoff = Default::default();
        }
        st.last_attempt_at = Some(now);
    }

    /// A (re)connection: resend everything the device needs.
    pub fn on_connected(&mut self) {
        self.attention.reset();
        self.sent_a = None;
        self.sent_n = None;
        self.sent_lv = None;
        self.sent_aa = None;
        self.sent_pm = None;
        self.sent_rt = None;
        self.sent_ss = None;
        self.sent_pk = None;
        self.sent_ds = None;
        self.sent_quiet = None;
        self.sent_k = None;
        self.sent_th = None;
        self.sent_tf = None;
        self.sent_clock_on = None;
        self.mini_sent.clear();
        self.sent_list = None;
        let v2 = self.v2.enabled;
        self.v2.on_connected(v2);
        self.last_out_usage = false;
        // A fresh poll still waiting for its write goes out as one.
        let resend = !self.fresh_poll;
        if self.active.is_some() || self.logged_out {
            self.fresh_poll = true;
        }
        // A resend is the numbers already read: as a poll only for the
        // account the device last had as one (the firmware keeps its rate
        // math across a reconnect), else as a replay. Before any poll write
        // there's nothing to compare with, as before.
        if resend && self.active.is_some() && self.polled_account.is_some() && self.active != self.polled_account {
            self.shown_changed = true;
        }
    }

    /// Listed folders that don't exist (the daemon's `probe::cli_may_run`
    /// check). The probe would create one, so these accounts follow the
    /// idle source: its cadence, and its backoff.
    pub fn set_missing_folders(&mut self, dirs: Vec<PathBuf>) {
        self.missing_folders = dirs;
    }

    /// Whether a `claude` binary was found. Without one the probe can't run,
    /// so the idle source (the usage endpoint) answers on its slower cadence
    /// even while a window runs.
    pub fn set_claude_found(&mut self, found: bool) {
        self.claude_found = found;
    }

    /// The accounts whose usage endpoint is blocked at `now` by a 429, to
    /// save across restarts. Other misses back off in memory only.
    pub fn blocks(&self, now: i64) -> BTreeMap<PathBuf, SavedBlock> {
        self.accounts
            .iter()
            .filter(|(_, a)| a.backoff.throttled())
            .filter_map(|(d, a)| {
                let until = a.backoff.until().filter(|u| *u > now)?;
                Some((d.clone(), SavedBlock { strikes: a.backoff.strikes(), until }))
            })
            .collect()
    }

    /// Restore saved blocks (at start-up). Expired ones are dropped; the
    /// rest keep the endpoint and `claude -p /usage` away from that account
    /// until they pass, whatever asks.
    pub fn restore_blocks(&mut self, blocks: &BTreeMap<PathBuf, SavedBlock>, now: i64) {
        let restore: Vec<(&PathBuf, &SavedBlock)> =
            blocks.iter().filter(|(d, b)| b.until > now && self.is_account(d)).collect();
        for (d, b) in restore {
            let st = self.accounts.entry(d.clone()).or_default();
            st.backoff = crate::backoff::Backoff::restore(b.strikes, b.until);
            st.last_error.get_or_insert(UsageError::Throttled { retry_after_secs: None });
        }
    }

    /// A configured account, Claude or Codex.
    fn is_account(&self, dir: &PathBuf) -> bool {
        self.settings.config_dirs.contains(dir) || self.is_codex(dir)
    }

    /// A Codex account ([`crate::codex`]); the rest are Claude config dirs.
    fn is_codex(&self, dir: &PathBuf) -> bool {
        self.settings.codex_dirs.contains(dir)
    }

    fn provider(&self, dir: &PathBuf) -> Provider {
        if self.is_codex(dir) {
            Provider::Codex
        } else {
            Provider::Claude
        }
    }

    /// When a Codex account is next due ([`crate::codex::due_at`]).
    fn codex_due(&self, dir: &PathBuf) -> i64 {
        if self.immediate_due(dir) {
            return 0;
        }
        let st = self.accounts.get(dir);
        if let Some(at) = st.and_then(|a| a.backoff.retry_at()) {
            return at;
        }
        crate::codex::due_at(
            st.and_then(|a| a.last_attempt_at),
            self.active.as_ref().is_none_or(|a| a == dir),
            st.and_then(|a| a.last.as_ref())
                .and_then(|r| if r.no_session_limit() { r.week.as_ref() } else { r.session.as_ref() })
                .and_then(|w| w.resets_at)
                .map(|t| t.timestamp()),
            self.scheduler.requested_at(),
            st.and_then(|a| a.backoff.until()),
        )
    }

    /// Start a Codex poll: the Codex accounts due now, stamped as attempted.
    /// `None` when none is due. Hand the results to
    /// [`Engine::on_codex_results`]. It runs beside the Claude poll, so a
    /// slow Codex endpoint never holds up a Claude account.
    pub fn begin_codex_poll(&mut self, now: i64) -> Option<Vec<PathBuf>> {
        let due: Vec<PathBuf> = self.settings.codex_dirs.iter().filter(|d| self.codex_due(d) <= now).cloned().collect();
        if due.is_empty() {
            return None;
        }
        for d in &due {
            self.start_attempt(d, now);
        }
        self.codex_in_flight = due.clone();
        Some(due)
    }

    /// Results of one Codex poll. They join the Claude accounts' readings in
    /// the choice of the shown account; the Claude poll's own bookkeeping
    /// is left as it is.
    pub fn on_codex_results(&mut self, now: i64, results: Vec<(PathBuf, probe::Polled)>) {
        let polled = !results.is_empty();
        let in_flight = std::mem::take(&mut self.codex_in_flight);
        let dirs: Vec<PathBuf> = results.iter().map(|(d, _)| d.clone()).collect();
        let (ok_dirs, rekinded) = self.record_results(now, results, &in_flight);
        // A dead Codex sign-in is no data, not the last numbers kept: the
        // account leaves the choice until it reads again.
        let mut dropped_shown = false;
        for d in &dirs {
            let st = self.accounts.get_mut(d);
            if let Some(st) = st.filter(|a| a.last.is_some() && a.last_error.as_ref().is_some_and(codex_signed_out)) {
                st.last = None;
                st.last_ok_at = None;
                self.selector.forget(d);
                dropped_shown |= self.active.as_ref() == Some(d);
            }
        }
        let active_fresh = self.choose_active(now, &ok_dirs, &rekinded);
        self.logged_out = self.all_auth();
        // With nothing left to show, say so once.
        let gone = dropped_shown && self.active.is_none();
        self.codex_gone |= gone;
        // A Claude poll's results may still be waiting for their write.
        self.fresh_poll |= active_fresh || (self.logged_out && polled) || gone;
    }

    /// Where this account's next reading would come from at `now`.
    fn source(&self, dir: &PathBuf, now: i64) -> Source {
        let empty = AccountState::default();
        match probe::choose_source(self.accounts.get(dir).unwrap_or(&empty), self.unattributed_activity, now) {
            Source::Probe if !self.claude_found || self.missing_folders.contains(dir) => Source::Usage,
            s => s,
        }
    }

    fn clock(&self, dir: &PathBuf, now: i64) -> AccountClock {
        let st = self.accounts.get(dir);
        let source = self.source(dir, now);
        AccountClock {
            shown: self.active.as_ref().is_none_or(|a| a == dir),
            last_attempt: st.and_then(|a| a.last_attempt_at),
            last_failed: st.is_some_and(|a| a.last_error.is_some()),
            // The backoff is `/usage`'s (its endpoint's rate limit).
            blocked_until: st.and_then(|a| a.backoff.until()).filter(|_| source == Source::Usage),
            usage_only: source == Source::Usage,
            // With no 5-hour limit the week's reset is the one to catch.
            wake_at: st
                .and_then(|a| a.last.as_ref())
                .and_then(|r| if r.no_session_limit() { r.week.as_ref() } else { r.session.as_ref() })
                .and_then(|w| w.resets_at)
                .map(|t| t.timestamp()),
        }
    }

    fn account_due(&self, dir: &PathBuf, now: i64) -> (i64, PollReason) {
        if self.immediate_due(dir) {
            return (now, PollReason::Requested);
        }
        if let Some(at) = self.accounts.get(dir).and_then(|a| a.backoff.retry_at()) {
            return (at, PollReason::Retry);
        }
        self.scheduler.account_due(&self.clock(dir, now), &self.activity, self.hooks_installed, now)
    }

    fn refresh_at(&self, dir: &PathBuf, now: i64) -> Option<i64> {
        self.scheduler.earliest_poll(&self.clock(dir, now))
    }

    /// One connectivity check per affected provider, even with many folders.
    pub fn network_check(&self, provider: Provider) -> Option<crate::usage::NetworkCheck> {
        let dirs = match provider {
            Provider::Claude => &self.settings.config_dirs,
            Provider::Codex => &self.settings.codex_dirs,
            Provider::Copilot => return None,
        };
        dirs.iter().find_map(|d| self.accounts.get(d)?.last_error.as_ref()?.network_check())
    }

    /// Wake, unlock, route change or a confirmed return of connectivity.
    /// Coalesce notifications from the lock and route watchers on one tick.
    pub fn network_changed(&mut self, now: i64) {
        if self.last_network_edge == Some(now) {
            return;
        }
        self.last_network_edge = Some(now);
        for (dir, _) in self.settings.accounts() {
            self.immediate.entry(dir.clone()).or_insert(Immediate::Network);
        }
    }

    /// The earliest account's next poll: (unix seconds, reason).
    fn next_due(&self, now: i64) -> Option<(i64, PollReason)> {
        self.settings.config_dirs.iter().map(|d| self.account_due(d, now)).min_by_key(|(t, _)| *t)
    }

    /// `Some(reason)` when some account's `/usage` poll is due now.
    pub fn poll_due(&self, now: i64) -> Option<PollReason> {
        self.next_due(now).filter(|(t, _)| *t <= now).map(|(_, why)| why)
    }

    /// Start a poll: the accounts due now, stamped as attempted. `None` when
    /// nothing is due. Hand the results to [`Engine::on_poll_results`].
    pub fn begin_poll(&mut self, now: i64) -> Option<PollPlan> {
        let reason = if self.settings.config_dirs.iter().any(|d| self.immediate_due(d)) {
            PollReason::Requested
        } else {
            self.poll_due(now)?
        };
        let accounts: Vec<PathBuf> =
            self.settings.config_dirs.iter().filter(|d| self.account_due(d, now).0 <= now).cloned().collect();
        let plans = accounts
            .iter()
            .map(|d| match self.source(d, now) {
                // A recovery must ask for new numbers, even at a window
                // boundary where a scheduled poll could reuse known data.
                _ if self.immediate_due(d) || self.accounts.get(d).is_some_and(|a| a.backoff.retry_at().is_some()) => {
                    ProbePlan::Usage
                }
                Source::Probe => ProbePlan::Probe {
                    usage_fallback: self.accounts.get(d).is_none_or(|a| a.backoff.remaining(now).is_none()),
                    until: self.accounts.get(d).map_or(now, |a| probe::probe_until(a, now)),
                },
                Source::Usage => ProbePlan::Usage,
                Source::NotStarted(r) => ProbePlan::Known(r),
            })
            .collect();
        for d in &accounts {
            self.start_attempt(d, now);
        }
        self.in_flight = accounts.clone();
        Some(PollPlan { reason, accounts, plans })
    }

    /// Results of one poll (the accounts of a [`PollPlan`]).
    /// A plain `Result` counts as the idle source's.
    pub fn on_poll_results<R: Into<probe::Polled>>(&mut self, now: i64, results: Vec<(PathBuf, R)>) {
        let results: Vec<(PathBuf, probe::Polled)> = results.into_iter().map(|(d, r)| (d, r.into())).collect();
        let polled = !results.is_empty();
        let in_flight = self.in_flight.clone();
        let (ok_dirs, rekinded) = self.record_results(now, results, &in_flight);
        let active_fresh = self.choose_active(now, &ok_dirs, &rekinded);
        self.in_flight.clear();
        self.logged_out = self.all_auth();
        self.fresh_poll = active_fresh || (self.logged_out && polled);
    }

    /// Store each account's result. Returns the accounts that answered and
    /// those whose main meter now measures something else.
    fn record_results(
        &mut self,
        now: i64,
        results: Vec<(PathBuf, probe::Polled)>,
        in_flight: &[PathBuf],
    ) -> (Vec<PathBuf>, Vec<PathBuf>) {
        // An account removed while it was being polled stays removed.
        let s = &self.settings;
        let results: Vec<(PathBuf, probe::Polled)> =
            results.into_iter().filter(|(d, _)| s.config_dirs.contains(d) || s.codex_dirs.contains(d)).collect();
        let ok_dirs: Vec<PathBuf> = results.iter().filter(|(_, r)| r.result.is_ok()).map(|(d, _)| d.clone()).collect();
        // Accounts whose main meter now measures something else (session,
        // week or spend: verified for no 5-hour limit, or a first reading
        // that couldn't tell). The jump is neither a rise nor a reset.
        let mut rekinded: Vec<PathBuf> = Vec::new();
        let handed = now;
        for (dir, r) in results {
            let now = r.at.map_or(handed, |at| at.min(handed));
            let st = self.accounts.entry(dir.clone()).or_default();
            // Results without a `begin_poll` (`--once`) count as attempted now.
            if !in_flight.contains(&dir) {
                st.last_attempt_at = Some(now);
            }
            let kind = st.last.as_ref().map(UsageReading::meter_kind);
            let (answered, probed) = (r.result.is_ok(), r.probe != probe::ProbeRun::NotRun);
            if let Ok(reading) = &r.result {
                let mut announced_limit = false;
                let mut announced_back = false;
                let (week, session) = st.restarts_after(now, reading, r.idle || probed);
                let mut events = self.warnings.restarted(&dir, reading, now, &week, &session);
                events.extend(self.warnings.observe(&dir, reading, now, !r.idle));
                for ev in events {
                    if self.settings.warnings_off.contains(&dir) {
                        continue;
                    }
                    // The alert and its sound identify an account, not a lane.
                    // Keep detector receipts for each lane but announce it only once.
                    if ev.notice == crate::warnings::Notice::Back {
                        if announced_back {
                            continue;
                        }
                        announced_back = true;
                    }
                    if ev.notice == crate::warnings::Notice::Threshold(100) {
                        if announced_limit {
                            continue;
                        }
                        announced_limit = true;
                    }
                    if let Some(which) = sound_event(&ev) {
                        if self.device_mini
                            && match which {
                                1 => self.settings.board_back,
                                3 => self.settings.board_limit,
                                _ => self.settings.board_warning,
                            }
                        {
                            // The board shows only fresh alerts. Waiting for
                            // the other accounts is no reason to miss one, a
                            // sleep is.
                            if handed - now <= ALERT_HANDOVER_SECS {
                                self.mini_events.push_back(crate::warnings::Event { at: handed, ..ev.clone() });
                            }
                        }
                        if self.settings.desktop_chime {
                            self.mac_sounds.push_back(which);
                        }
                    }
                    if match ev.notice {
                        crate::warnings::Notice::Threshold(100) => self.settings.notify_limit,
                        _ => self.settings.banner_enabled(&ev.folder, ev.notice == crate::warnings::Notice::Back),
                    } {
                        self.notices.push_back(ev);
                    }
                }
                while self.notices.len() > 64 {
                    self.notices.pop_front();
                }
            }
            st.record_read(now, handed, r);
            let rekind = kind.is_some_and(|k| st.last.as_ref().is_some_and(|l| l.meter_kind() != k));
            if rekind {
                rekinded.push(dir.clone());
            }
            // A Claude account's usage that rose since its mark is Claude
            // at work. A first reading, and a meter that now measures
            // something else, only set the mark.
            match st.last.as_ref().filter(|l| l.provider == Provider::Claude).map(UsageReading::session_pct) {
                Some(pct) if answered && !rekind => {
                    let mark = self.usage_marks.entry(dir.clone()).or_insert(UsageMark { pct, probes: 0 });
                    if mark.rose(pct, probed) {
                        self.claude_rise_at = Some(now);
                    }
                }
                Some(pct) if answered => {
                    self.usage_marks.insert(dir.clone(), UsageMark { pct, probes: 0 });
                }
                // A miss: the probe's message may still have been sent.
                _ => {
                    if let Some(mark) = self.usage_marks.get_mut(&dir) {
                        mark.probes += u32::from(probed);
                    }
                }
            }
            if let (Some(left), Some(e)) = (st.backoff.remaining(now), &st.last_error) {
                log::info!("{}: {e}; not polling it for {left}s", dir.display());
            }
        }
        for d in &rekinded {
            self.selector.forget(d);
        }
        (ok_dirs, rekinded)
    }

    /// Every configured account's latest answer is a login problem, Codex
    /// accounts included (for them an expired or refused token is one too).
    fn all_auth(&self) -> bool {
        let error = |d: &PathBuf| self.accounts.get(d).and_then(|a| a.last_error.as_ref());
        self.settings.accounts().next().is_some()
            && self.settings.config_dirs.iter().all(|d| error(d).is_some_and(UsageError::is_auth))
            && self.settings.codex_dirs.iter().all(|d| error(d).is_some_and(codex_signed_out))
    }

    /// Pick the shown account after new results. Returns whether it has
    /// numbers read in this cycle (a real poll).
    fn choose_active(&mut self, now: i64, ok_dirs: &[PathBuf], rekinded: &[PathBuf]) -> bool {
        let prev_active = self.active.clone();
        // The selector runs with an account chosen too, so going back to
        // automatic picks up from the latest rise.
        self.auto_active = self.pick_auto();
        self.active = self.shown_choice();
        if self.active != prev_active && self.settings.config_dirs.len() > 1 {
            if let Some(a) = &self.active {
                log::info!("active plan: {}", a.display());
            }
        }
        // Only numbers read in this cycle for the shown account are a real
        // poll. When it missed (another account answered), its last values
        // must not enter the rate math, here or on the device: no `Poll`
        // write, so they would only ride along on a replay.
        let active_fresh = self.active.as_ref().is_some_and(|a| ok_dirs.contains(a));
        // A switch to numbers read earlier (the shown account dropped out,
        // or the chosen one can't be shown) still goes out at once, as a
        // replay. The same account picked another way (`al`: a chosen
        // account that can't be read hands over to the selector's pick)
        // goes out like a device setting: that account is stale by then,
        // so it waits for the next poll or alert.
        let auto = self.shows_auto_named();
        if !active_fresh && (self.active.is_some() || self.auto_active.is_some()) {
            if self.active != prev_active {
                self.shown_changed = true;
            } else if auto != self.shown_auto {
                self.mode_changed = true;
            }
        }
        self.shown_auto = auto;
        if self.active.is_some() {
            self.codex_gone = false;
        }
        if active_fresh {
            // Only Claude readings feed the tracker, so only theirs restart
            // it: a meter that now measures something else, or another
            // Claude account's numbers (a jump between accounts isn't usage).
            if let Some(a) = self.active.clone().filter(|a| !self.is_codex(a)) {
                if rekinded.contains(&a) || self.rate_account.as_ref() != Some(&a) {
                    self.rate = RateTracker::default();
                    self.rate_account = Some(a);
                }
            }
            // Codex numbers aren't Claude's: the mood follows Claude only,
            // as the device's rate math does.
            if let Some(r) = self.active_reading().filter(|r| r.provider == Provider::Claude) {
                let pct = r.session_pct();
                self.rate.sample(now, pct, false);
            }
        }
        active_fresh
    }

    /// The selector's pick over every account's latest reading. Accounts
    /// that missed (or weren't polled) keep their last values, which don't
    /// count as a rise, so a miss, a rate limit or a backoff never flips the
    /// shown account. Only an account with no reading at all is left out.
    /// A Codex account is picked once its own meter rises, never just for a
    /// higher % than a Claude account's (a trial: Claude comes first).
    fn pick_auto(&mut self) -> Option<PathBuf> {
        let sessions: Vec<(PathBuf, u32)> =
            self.accounts.iter().filter_map(|(k, a)| a.last.as_ref().map(|r| (k.clone(), r.session_pct()))).collect();
        let codex = &self.settings.codex_dirs;
        self.selector.choose_preferring(&sessions, |k| !codex.contains(k))
    }

    /// The account to show: the one chosen for the device
    /// ([`Settings::chosen_account`]) while it is readable, else the
    /// selector's pick, which is what the device would show with no choice
    /// (it can be the chosen account itself). Readable: it has a reading,
    /// and its last [`STALE_AFTER_MISSES`] polls didn't all miss (signed
    /// out, failing). A miss or two keeps it, as a miss never moves the
    /// automatic choice: each move between accounts is a jump in the
    /// device's rate math.
    fn shown_choice(&self) -> Option<PathBuf> {
        self.shows(self.settings.chosen_account())
    }

    /// What `choice` (a listed account, or `None` for the most recent one)
    /// would put on the device: the account while it's readable, else the
    /// selector's pick ([`Engine::shown_choice`]).
    fn shows(&self, choice: Option<&PathBuf>) -> Option<PathBuf> {
        let rows = self.board_choices();
        let visible = |d: &PathBuf| rows.iter().any(|(dir, _)| *dir == d);
        choice
            .filter(|d| visible(d) && self.readable(d))
            .cloned()
            .or_else(|| self.orca_choice().filter(visible))
            .or_else(|| {
                // The automatic choice may be hidden: then the first one on
                // the board with numbers, a readable one before a stale one.
                let auto = self.auto_active.as_ref()?;
                let read = |d: &PathBuf| self.accounts.get(d).is_some_and(|a| a.last.is_some());
                std::iter::once(auto)
                    .filter(|d| visible(d))
                    .chain(rows.iter().map(|(d, _)| *d).filter(|d| self.readable(d)))
                    .chain(rows.iter().map(|(d, _)| *d).filter(|d| read(d)))
                    .next()
                    .cloned()
            })
    }

    /// Orca's account, while it's a listed Claude folder that can be read.
    fn orca_choice(&self) -> Option<PathBuf> {
        if !self.settings.follow_orca {
            return None;
        }
        let home = self.orca_active.as_ref()?;
        self.settings.config_dirs.iter().find(|d| *d == home).filter(|d| self.readable(d)).cloned()
    }

    /// Whether `choice` would show the most recent account: it is that
    /// choice (`None`), or a chosen account that can't be read.
    fn shows_auto(&self, choice: Option<&PathBuf>) -> bool {
        choice.is_none_or(|d| !self.readable(d) || !self.board_choices().iter().any(|(dir, _)| *dir == d))
    }

    /// `al` as the device gets it: whether the shown account is the latest
    /// active one, with two or more accounts (with one nothing is named, so
    /// a change there is nothing to send).
    fn shows_auto_named(&self) -> bool {
        self.board_choices().len() > 1 && self.shows_auto(self.settings.chosen_account())
    }

    /// An account with a reading whose last [`STALE_AFTER_MISSES`] polls
    /// didn't all miss.
    fn readable(&self, d: &PathBuf) -> bool {
        self.accounts.get(d).is_some_and(|a| a.last.is_some() && a.misses < STALE_AFTER_MISSES)
    }

    /// The choice the board's "Next account" button saves: the next one after
    /// the current choice in the order the Overview's drop-down lists them,
    /// the most recent account (`None`) then each account in
    /// [`Settings::accounts`] order, round again. A choice the device would
    /// show just as it shows now (the same account, picked the same way:
    /// `al`) is passed over, and so is an account that can't be read, so
    /// every press shows a change. While the shown numbers are stale `al`
    /// doesn't count: a change of it alone waits for the next poll
    /// ([`Engine::next_write`]), so the press goes on to another account.
    /// `None` when none would.
    pub fn next_device_account(&self, now: i64) -> Option<Option<PathBuf>> {
        // In the owner's order (the board's rows, the Accounts page).
        let accounts: Vec<&PathBuf> = self.board_choices().into_iter().map(|(d, _)| d).collect();
        if accounts.len() < 2 {
            return None;
        }
        let choices: Vec<Option<&PathBuf>> = std::iter::once(None).chain(accounts.into_iter().map(Some)).collect();
        let current = self.settings.chosen_account();
        let start = choices.iter().position(|c| *c == current).unwrap_or(0);
        let stale = self.stale(now);
        let looks = |c: Option<&PathBuf>| (self.shows(c), !stale && self.shows_auto(c));
        let shown = looks(current);
        (1..choices.len())
            .map(|i| choices[(start + i) % choices.len()])
            .find(|&c| c.is_none_or(|d| self.readable(d)) && looks(c) != shown)
            .map(|c| c.cloned())
    }

    fn active_state(&self) -> Option<&AccountState> {
        self.active.as_ref().and_then(|a| self.accounts.get(a))
    }

    /// A usage frame can be made: some account answered, or all are signed out.
    pub fn can_send_usage(&self) -> bool {
        self.logged_out || self.active_reading().is_some()
    }

    fn active_reading(&self) -> Option<&UsageReading> {
        self.active_state().and_then(|a| a.last.as_ref())
    }

    /// The shown account has missed three polls in a row.
    pub fn stale(&self, now: i64) -> bool {
        self.active_state().is_some_and(|a| a.is_stale(now))
    }

    /// Whether the connected board takes the account list (`ma` in its
    /// INFO). Stock firmware doesn't: it would read the list as no data.
    pub fn set_device_multi(&mut self, supported: bool) {
        if supported != self.device_multi {
            self.device_multi = supported;
            self.sent_list = None;
        }
    }

    /// Advertised in this connection's INFO. Never send md to a v2-only device.
    pub fn set_device_mini(&mut self, enabled: bool) {
        if !enabled {
            self.mini_sent.clear();
            self.mini_events.clear();
        }
        self.device_mini = enabled;
    }
    /// Older boards reject a frame they don't know: alert type three was
    /// added in mini-2.9.4, the Bell sound in mini-2.9.9.
    pub fn set_board_version(&mut self, version: Option<&str>) {
        let version = version.and_then(board_version);
        self.supports_limit_alert = version >= Some((2, 9, 4));
        self.supports_bell = version >= Some((2, 9, 9));
    }
    /// The number the connected board plays for `pick`.
    pub fn board_sound(&self, pick: u8) -> u8 {
        crate::config::sound_for_board(pick, self.supports_bell)
    }
    /// Gating for a sound preview requested by the user.
    pub fn sound_allowed(&self, now: i64, offset: i64) -> bool {
        !self.quiet_now(now, offset) && !self.night_shown()
    }

    /// Keep Mac playback behind the same quiet and lock gates as the display.
    pub fn next_mac_sound(&mut self, now: i64, offset: i64) -> Option<u8> {
        let chat = self.take_desktop_chime();
        if !self.sound_allowed(now, offset) {
            self.mac_sounds.clear();
            return None;
        }
        let i = if chat { self.desktop_event } else { self.mac_sounds.pop_front()? };
        Some(self.settings.event_sound(i)).filter(|&sound| sound != 0)
    }

    fn mini_write(&mut self, now: i64) -> Option<Outgoing> {
        if !self.device_mini {
            return None;
        }
        use serde_json::json;
        let today = utc(now).with_timezone(&chrono::Local).date_naive();
        let mut rows = Vec::new();
        let mut alert = None;
        // A poll can end during a tick, a moment after its `now`.
        self.mini_events
            .retain(|e| (-5..=30).contains(&(now - e.at)) && (self.supports_limit_alert || sound_event(e) != Some(3)));
        for (i, (dir, _)) in self.board_accounts().into_iter().enumerate() {
            let name = account_list::label(&self.label_for(dir));
            let reset = self
                .accounts
                .get(dir)
                .and_then(|a| a.last.as_ref())
                .and_then(|r| r.week.as_ref())
                .and_then(|w| w.resets_at)
                .map(|t| t.with_timezone(&chrono::Local).naive_local().and_utc().timestamp());
            let mut points = Vec::new();
            if let Some(root) = self.histories.get(dir) {
                // Shared log roots cannot be ascribed to any single account.
                if self.histories.values().filter(|d| *d == root).count() == 1 {
                    if let Some(report) = self.reports.get(root) {
                        let daily: Vec<_> = (0..7)
                            .rev()
                            .map(|n| report.days.get(&(today - chrono::Duration::days(n))).map_or(0, |t| t.tokens))
                            .collect();
                        if let Some(max) = daily.iter().copied().max().filter(|v| *v > 0) {
                            points = daily.iter().map(|n| n.saturating_mul(100) / max).collect();
                        }
                    }
                }
            }
            if let Some(ev) = self.mini_events.iter().find(|e| &e.folder == dir) {
                if self.sent_list.as_ref().and_then(|l| l.ma.get(i)).is_some_and(|e| e.n == name) {
                    alert = Some(Outgoing::Mini(
                        json!({"md":{"alert":[i,sound_event(ev),name]}}).to_string().into_bytes(),
                        Some(ev.clone()),
                    ));
                }
            }
            rows.push(json!([name, reset.unwrap_or(0), points]));
        }
        let s = &self.settings;
        let weather = if s.weather_enabled { s.weather_location } else { None };
        let wx = weather.map(|(lat, lon)| {
            [
                lat,
                lon,
                i32::from(s.weather_celsius),
                i32::from(s.board_weather),
                i32::from(s.notify_weather || s.desktop_chime),
            ]
        });
        let (sounds, extra) = s.board_sounds();
        let [sounds, extra] = [sounds, extra].map(|set| set.map(|pick| self.board_sound(pick)));
        let mut frame = json!({"md":{
            "sounds": sounds, "extra": extra, "wx":wx, "knock": self.settings.knock,
            "vol": s.board_volume, "sens": self.settings.knock_sensitivity, "clock": self.settings.offline_clock,
            "used": self.settings.percent_used, "rows": rows
        }});
        // Minutes left, counted down by the board too. Absent: not muted.
        if let Some(until) = s.muted(now) {
            frame["md"]["mute"] = ((until - now).min(24 * 3600) as u64).div_ceil(60).into();
            // The board's countdown ends after a day without the Mac, and at
            // its next start. A mute without an end is kept as no sounds.
            if until == crate::config::MUTE_ON {
                frame["md"]["sounds"] = json!([0, 0, 0]);
                frame["md"]["extra"] = json!([0, 0, 0]);
            }
        }
        let frame = frame.to_string().into_bytes();
        debug_assert!(frame.len() <= 500);
        if self.mini_sent != frame || now - self.mini_at >= 60 {
            Some(Outgoing::Mini(frame, None))
        } else if alert.is_some() {
            // A failed list write must retry before we flash the old reading.
            self.next_list_write(now).map(Outgoing::List).or(alert)
        } else {
            None
        }
    }

    // A board pin only changes the legacy/single-account usage frame. A
    // Codex rise must never displace the last active Claude profile.
    fn in_use(&self, codex: bool) -> Option<PathBuf> {
        let dirs = if codex { &self.settings.codex_dirs } else { &self.settings.config_dirs };
        if !codex && self.settings.follow_orca {
            if let Some(d) = self.orca_active.as_ref().filter(|d| dirs.contains(d)) {
                return Some(d.clone());
            }
        }
        self.auto_active
            .as_ref()
            .filter(|d| dirs.contains(d))
            .cloned()
            .or_else(|| self.selector.recent(dirs))
            .or_else(|| dirs.first().cloned())
    }

    /// The accounts the board may show. The Next button goes round these.
    fn board_choices(&self) -> Vec<(&PathBuf, Provider)> {
        self.settings.board_selection(&[self.in_use(false), self.in_use(true)])
    }

    /// The tiles on the board now, in order.
    fn board_accounts(&self) -> Vec<(&PathBuf, Provider)> {
        if !self.device_mini {
            return self.board_choices();
        }
        self.settings.board_rows(&[self.in_use(false), self.in_use(true)], self.active.as_deref())
    }

    fn label_for(&self, dir: &PathBuf) -> String {
        match self.settings.account_label(dir) {
            Some(l) => l.to_owned(),
            None => account_name(dir, self.home.as_deref()),
        }
    }

    /// Every account's card, in `account_order` (at most
    /// [`account_list::LIST_MAX`]), with the pace tick (`e`).
    fn account_list(&self, now: i64) -> AccountList {
        let active = [self.in_use(false), self.in_use(true)];
        let ma = self
            .board_accounts()
            .into_iter()
            .map(|(dir, provider)| {
                let st = self.accounts.get(dir);
                let last = st.and_then(|a| a.last.as_ref());
                let mut e = account_list::entry(
                    &self.label_for(dir),
                    last,
                    provider,
                    active[(provider == Provider::Codex) as usize].as_ref() == Some(dir),
                    st.is_some_and(|a| a.is_stale(now)),
                    utc(now),
                );
                if let Some(w) = last.and_then(|r| r.week.as_ref()).filter(|_| e.w.is_some()) {
                    let metrics = crate::runs_out::weekly(w, now, st.and_then(|a| a.week_restart.since()));
                    e.e = metrics.expected;
                    e.o = metrics.forecast.and_then(crate::runs_out::RunsOut::board_minutes);
                }
                e
            })
            .collect();
        AccountList { ma }
    }

    /// Mini always takes a list. On earlier boards, it goes out if
    /// every account is wanted on it (`device_layout = all`) and there are
    /// two or more; and the list changed, or the board hasn't had one on
    /// this link, or the last went out [`LIST_RESEND_SECS`] ago (the board
    /// drops a list after five minutes without one). Call
    /// [`Engine::mark_list_written`] after a successful write.
    pub fn next_list_write(&mut self, now: i64) -> Option<AccountList> {
        if !self.device_multi {
            return None;
        }
        // Mini also uses a list for the selected account so absent windows stay
        // absent and the detail metadata and alerts always share the same row.
        let single = self.device_mini && self.settings.accounts().next().is_some();
        if !single && (self.settings.device_layout != DeviceLayout::All || self.settings.accounts().nth(1).is_none()) {
            // Not wanted any more (One at a time, or one account left): an
            // empty list once, so the board drops the one it has now.
            let board_has_one = self.sent_list.as_ref().is_some_and(|l| !l.ma.is_empty());
            return board_has_one.then(|| AccountList { ma: Vec::new() });
        }
        let list = self.account_list(now);
        let due = match &self.sent_list {
            None => true,
            Some(sent) => *sent != list || now - self.sent_list_at >= LIST_RESEND_SECS,
        };
        due.then_some(list)
    }

    /// The list has waited twice [`LIST_RESEND_SECS`]: other writes kept
    /// every tick busy. It goes first then, before the board's five minutes
    /// without one run out; the write it displaces waits a tick.
    pub fn list_overdue(&mut self, now: i64) -> bool {
        // The first list on a link goes at once: nothing may keep the board
        // on its single-account screen.
        let waited = self.sent_list.is_none() || now - self.sent_list_at >= 2 * LIST_RESEND_SECS;
        waited && self.next_list_write(now).is_some()
    }

    /// `l` reached the board at `now`.
    pub fn mark_list_written(&mut self, now: i64, l: &AccountList) {
        self.sent_list = Some(l.clone());
        self.sent_list_at = now;
    }

    // ---- Board v2 ----

    /// Whether the board on this connection takes v2 writes (`"v2":1` in its
    /// INFO, read fresh on each connection). Going either way starts its
    /// writes over.
    pub fn set_device_v2(&mut self, enabled: bool) {
        if enabled != self.v2.enabled {
            self.v2.on_connected(enabled);
        }
    }

    /// The v2 side, for the daemon's icon fetches.
    pub fn v2(&self) -> &BoardV2 {
        &self.v2
    }

    /// A missing display (lid closed, sleeping or unsupported) uses local daylight.
    pub fn set_mac_brightness(&mut self, step: Option<u8>) {
        self.mac_brightness = step.filter(|&x| x < 10);
    }

    /// Acknowledge only after the config transaction has committed.
    pub fn brightness_saved(&mut self, revision: u32) {
        self.v2.brightness_saved(revision);
    }

    fn v2_settings(&self) -> V2Settings {
        V2Settings {
            orca_chats: self.settings.orca_chats && self.settings.board_chats,
            desk_status: self.settings.desk_status,
            night_clock: self.settings.night_clock,
            night_style: self.settings.night_style.code(),
            night_signals: self.settings.night_signals,
            brightness: (
                self.settings.brightness_day,
                self.settings.brightness_night,
                if self.device_mini { self.settings.brightness_mode } else { 2 },
                if self.device_mini && self.settings.brightness_mode == 0 { self.mac_brightness } else { None },
            ),
            ding: self.settings.board_sound
                && if self.device_mini { self.settings.event_sound(0) != 0 } else { self.settings.alert_chime },
        }
    }

    /// Muted, or the quiet hours are running now (no ding).
    fn quiet_now(&self, now: i64, utc_offset_secs: i64) -> bool {
        self.settings.muted(now).is_some()
            || self.quiet_hours().is_some_and(|q| {
                let (begins_in, ends_in) = quiet_countdown(q, utc(now), utc_offset_secs);
                ends_in < begins_in
            })
    }

    /// An Orca poll's answer (`Failed` changes nothing).
    pub fn on_orca(&mut self, snapshot: Snapshot, now: i64, utc_offset_secs: i64) {
        self.v2.tracker.update(snapshot, now);
        let quiet = self.quiet_now(now, utc_offset_secs);
        let mut s = self.v2_settings();
        // A Mac-only event still needs to consume its own episode.
        s.ding &= self.settings.board_chats;
        s.orca_chats = self.settings.orca_chats;
        if self.v2.note_ding(now, quiet, &s) && self.settings.desktop_chime {
            self.desktop_event = 0;
            self.desktop_chime_due = true;
        }
    }

    /// Time passing for the waiting chats (they go 90 s after Orca's last answer).
    pub fn orca_tick(&mut self, now: i64) {
        self.v2.tracker.tick(now);
        let s = self.v2_settings();
        self.v2.settle_ding(&s);
    }

    /// Orca's repos (project names, colours, icon sources).
    pub fn set_repos(&mut self, repos: Vec<RepoBadge>) {
        self.v2.set_repos(repos);
    }

    /// A project's icon, made by the app.
    pub fn set_board_icon(&mut self, repo_id: &str, bytes: Vec<u8>, thumbnail: String) {
        self.v2.set_icon(repo_id, bytes, thumbnail);
    }

    /// The board asked for an icon (`{"need":key}`).
    pub fn icon_needed(&mut self, key: &str) {
        self.v2.icon_needed(key);
    }

    /// The owner hid these chats (on the board or in the app).
    pub fn hide_chats(&mut self, episodes: &[String]) {
        self.v2.hide(episodes);
    }

    /// Desk Status as the app shows it.
    pub fn set_desk(&mut self, view: DeskView) {
        self.v2.set_desk(view);
    }

    /// The computer locked or unlocked. A change ends the board's own toggle.
    pub fn set_locked(&mut self, locked: bool) {
        if locked != self.v2.locked() {
            self.board_night = None;
        }
        self.v2.set_locked(locked);
    }

    /// The computer woke (or unlocked): say the night clock again.
    pub fn resend_night(&mut self) {
        self.v2.resend_night();
    }

    /// The board's own toggle (`{"night":1|0}`), until the next lock or unlock.
    pub fn board_night(&mut self, on: bool) {
        self.board_night = Some(on);
    }

    fn night_shown(&self) -> bool {
        self.board_night.unwrap_or(self.settings.night_clock && self.v2.locked())
    }

    /// The clock the board shows: board v2's header always has one, so
    /// "off" is Auto there (the Device page shows it so).
    fn clock_mode(&self) -> ClockMode {
        match self.settings.clock {
            ClockMode::Off if self.v2.enabled => ClockMode::Auto,
            c => c,
        }
    }

    fn night_clock(&self, now: i64, host: HostClock) -> NightClock {
        let twelve = match self.clock_mode() {
            ClockMode::H12 => true,
            ClockMode::H24 => false,
            ClockMode::Off | ClockMode::Auto => host.prefers_12h,
        };
        NightClock {
            epoch: now,
            utc_offset_min: (host.utc_offset_secs / 60) as i32,
            hour_format: if twelve { 12 } else { 24 },
            style: self.settings.night_style.code(),
            signals: self.settings.night_signals,
            quiet: self.quiet_hours().map(|q| [q.from.minutes(), q.to.minutes()]).unwrap_or_default(),
        }
    }

    /// The next write to the board, of any kind, one per tick:
    /// 1. urgent v2 writes (the night clock changing, chats going away, Desk
    ///    Status changing);
    /// 2. an account list that has waited too long;
    /// 3. a waiting card before its hook, then usage unless it went last tick and something else waits;
    /// 4. the chats, the account list, brightness;
    /// 5. icon chunks, only when nothing else is due.
    ///
    /// Call [`Engine::mark_outgoing`] after a successful write.
    pub fn next_outgoing(&mut self, now: i64, host: HostClock) -> Option<Outgoing> {
        // The board can only alert for a tile it shows. Looked at here, not when
        // the event comes: the same poll can put its account on the board.
        if !self.mini_events.is_empty() {
            let shown: Vec<PathBuf> = self.board_accounts().into_iter().map(|(d, _)| d.clone()).collect();
            self.mini_events.retain(|e| shown.contains(&e.folder));
        }
        let s = self.v2_settings();
        if let Some(w) = self.v2.next_urgent(&s, self.night_clock(now, host)) {
            return Some(Outgoing::V2(w));
        }
        if self.list_overdue(now) {
            if let Some(l) = self.next_list_write(now) {
                return Some(Outgoing::List(l));
            }
        }
        // A changed roster takes precedence over a usage replay or chat.
        // Metadata follows on the next tick, before any indexed alert.
        if self.device_mini {
            if let Some(list) = self.next_list_write(now) {
                if self
                    .sent_list
                    .as_ref()
                    .is_none_or(|old| old.ma.iter().map(|a| &a.n).ne(list.ma.iter().map(|a| &a.n)))
                {
                    return Some(Outgoing::List(list));
                }
            }
        }
        if let Some(m) = self.mini_write(now) {
            return Some(m);
        }
        // If the Orca poll and the hook are both ready, show the named
        // chat first. The next usage write can then share its ding.
        let chats = self.v2.next_chats(now, &s);
        if self.attention.pending() && self.attention.active() && s.orca_chats {
            if let Some(w) = chats {
                return Some(Outgoing::V2(w));
            }
        }
        let others_wait = chats.is_some() || self.next_list_write(now).is_some() || self.v2.next_bright(&s).is_some();
        if !(self.last_out_usage && others_wait) {
            if let Some(w) = self.next_write(now, host) {
                return Some(Outgoing::Usage(Box::new(w)));
            }
        }
        if let Some(w) = chats {
            return Some(Outgoing::V2(w));
        }
        if let Some(l) = self.next_list_write(now) {
            return Some(Outgoing::List(l));
        }
        if let Some(w) = self.v2.next_bright(&s) {
            return Some(Outgoing::V2(w));
        }
        if let Some(w) = self.next_write(now, host) {
            return Some(Outgoing::Usage(Box::new(w)));
        }
        if s.orca_chats {
            self.v2.next_icon().map(Outgoing::V2)
        } else {
            None
        }
    }

    /// `o` from [`Engine::next_outgoing`] reached the board.
    pub fn mark_outgoing(&mut self, now: i64, o: &Outgoing) {
        self.last_out_usage = matches!(o, Outgoing::Usage(_));
        match o {
            Outgoing::Mini(frame, None) => {
                self.mini_sent = frame.clone();
                self.mini_at = now;
            }
            Outgoing::Mini(_, Some(ev)) => self.mini_events.retain(|e| e != ev),
            Outgoing::Usage(w) => self.mark_written(now, w),
            Outgoing::List(l) => self.mark_list_written(now, l),
            Outgoing::V2(w) => self.v2.mark_written(now, w),
        }
    }

    fn usage_summary(&self, now: i64) -> crate::summary::UsageSummary {
        let mut summary = crate::summary::UsageSummary::collect(
            self.settings.accounts_in_order().into_iter(),
            &self.histories,
            &self.reports,
            utc(now).with_timezone(&chrono::Local).date_naive(),
        );
        for (dir, _) in self.settings.accounts() {
            let Some(a) = self.accounts.get(dir) else { continue };
            if let Some(r) = &a.last {
                let detail = crate::summary::AccountDetail::new(r, now, &a.week_restart, &a.session_restart);
                summary.limits.insert(dir.display().to_string(), detail);
            }
        }
        summary
    }

    /// Build the notification from the same measured lane that triggered it.
    pub fn notification(&self, event: &crate::warnings::Event) -> Option<(String, String, String)> {
        use crate::{
            runs_out::{pace, RunsOut, WEEK_SECS},
            warnings::Notice,
        };
        let state = self.accounts.get(&event.folder)?;
        let reading = state.last.as_ref()?;
        let name =
            self.settings.mac_label(&event.folder).map(str::to_owned).unwrap_or_else(|| self.label_for(&event.folder));
        let (window, period, lane) = match event.lane.as_str() {
            "week" => (reading.week.as_ref()?, WEEK_SECS, "weekly"),
            "session" => (reading.session.as_ref()?, 18000, "5-hour"),
            model => (&reading.models.iter().find(|(m, _)| m == model)?.1, WEEK_SECS, model),
        };
        let left = 100u32.saturating_sub(window.pct);
        let (subtitle, body) = match event.notice {
            Notice::Back => {
                let now =
                    if self.settings.menu_used { format!("{}% used", window.pct) } else { format!("{left}% left") };
                ("Is back".to_owned(), format!("Its {lane} limit reset. {now}."))
            }
            Notice::Threshold(100) => ("Limit reached".to_owned(), format!("Its {lane} limit is used up.")),
            Notice::Threshold(p) => (format!("Reached {p}%"), format!("{left}% of its {lane} limit is left.")),
            Notice::Forecast => {
                let restart = if event.lane == "session" { &state.session_restart } else { &state.week_restart };
                let since = restart.since_for(window.resets_at.map(|t| t.timestamp()));
                let RunsOut::In(seconds) = pace(window, event.at, period, since)?.out else { return None };
                let until = window.resets_at?.timestamp() - event.at;
                let hours = ((seconds + 1800) / 3600).max(1);
                let estimate = if seconds < 3600 {
                    "less than an hour".to_owned()
                } else if hours == 1 {
                    "about 1 hour".to_owned()
                } else {
                    format!("about {hours} hours")
                };
                let remaining = crate::runs_out::label(RunsOut::In(until));
                (
                    format!("Runs out in {estimate}"),
                    format!(
                        "At this pace, before its {lane} limit resets in {}.",
                        remaining.trim_start_matches("out in ")
                    ),
                )
            }
        };
        Some((name, subtitle, body))
    }

    fn account_rows(&self, now: i64) -> Vec<AccountRow> {
        let in_use = [self.in_use(false), self.in_use(true)];
        self.settings
            .accounts_in_order()
            .into_iter()
            .map(|(dir, provider)| {
                let st = self.accounts.get(dir);
                let last = st.and_then(|a| a.last.as_ref());
                let e = account_list::entry(&self.label_for(dir), last, provider, false, false, utc(now));
                let week = last.and_then(|r| r.week.as_ref()).filter(|_| e.w.is_some());
                let since = st.and_then(|a| a.week_restart.since()).filter(|_| week.is_some());
                let metrics = week.map(|w| crate::runs_out::weekly(w, now, since)).unwrap_or_default();
                let cap = last.filter(|r| r.is_spend_only()).and_then(|r| r.spend.as_ref());
                AccountRow {
                    folder: dir.clone(),
                    label: self.settings.mac_label(dir).map(str::to_owned).unwrap_or_else(|| self.label_for(dir)),
                    pct: e.w,
                    expected: metrics.expected,
                    resets_at: cap
                        .and_then(|s| s.resets_at)
                        .or_else(|| week.and_then(|w| w.resets_at))
                        .map(|t| t.timestamp()),
                    since,
                    runs_out: metrics.forecast.map(crate::runs_out::label),
                    in_use: in_use[(provider == Provider::Codex) as usize].as_ref() == Some(dir),
                    provider,
                    read_at: st.and_then(|a| a.last_ok_at),
                    stale: st.is_some_and(|a| a.misses > 0 && a.last.is_some()),
                    restarts: st.map(|a| (a.week_restart.clone(), a.session_restart.clone())).unwrap_or_default(),
                }
            })
            .collect()
    }

    /// Current waiting episodes, including hidden ones for delivery bookkeeping.
    pub fn chat_rows(&self) -> Vec<ChatRow> {
        // Orca off: no chats anywhere, at once (not after their 90 s).
        if !self.settings.orca_chats {
            return Vec::new();
        }
        self.waiting_episodes()
    }

    /// Notification preferences are independent of the board's chat display.
    pub fn waiting_episodes(&self) -> Vec<ChatRow> {
        let visible: Vec<&str> = self.v2.tracker.visible().iter().map(|w| w.id.as_str()).collect();
        self.v2
            .tracker
            .all()
            .iter()
            .map(|w| ChatRow {
                agent: w.chat.agent.clone(),
                icon_png: self.v2.thumbnail(&w.chat.repo_id).map(str::to_owned),
                episode: w.id.clone(),
                activity: w.chat.activity.clone(),
                project: w.chat.project.clone(),
                workspace: w.chat.workspace.clone(),
                title: w.chat.title.clone(),
                since: w.since,
                hidden: !visible.contains(&w.id.as_str()),
            })
            .collect()
    }

    /// The next write, if one is due. Call [`Engine::mark_written`] after a
    /// successful write; on failure just call this again next tick.
    pub fn next_write(&mut self, now: i64, host: HostClock) -> Option<Write> {
        self.activity.prune(now);
        let level = self.activity.level(now);
        let sessions = self.activity.sessions_active(now);
        let hooks = self.activity.hooks_seen;
        let event_fresh = self.last_event_ts.is_some_and(|t| now - t < EVENT_FRESH_SECS);

        let new_event = event_fresh && self.activity.seq != self.sent_seq;
        let a_changed = hooks && self.sent_a != Some(level) && now - self.sent_a_at >= ACTIVITY_MIN_INTERVAL;
        let n_changed = hooks && self.sent_n != Some(sessions);
        // A changed device setting goes out right away, like an event.
        let aa = self.settings.attention_anim.seconds();
        let pm = u8::from(self.settings.pace_marker);
        let rt = self.settings.reset_time.code();
        let ss = self.settings.screensaver.minutes();
        let pk = u8::from(self.settings.tap_face);
        let ds = self.settings.display_sleep.code();
        let quiet = self.quiet_hours();
        // Presets 8 and 9 are board v2's: another board would keep its old
        // action (or misread the code), so it gets "nothing" for them.
        let v2 = self.v2.enabled;
        let k = self.settings.buttons.map(|b| match b {
            ButtonAction::DeskCycle | ButtonAction::HideOrNight if !v2 => ButtonAction::None.code(),
            b => b.code(),
        });
        let th = self.colors();
        let clock = clock_fields(self.clock_mode(), utc(now), host.utc_offset_secs, host.prefers_12h);
        // With the title clock off, the reset lines still need the time to
        // say when a reset falls: `lt`, in this computer's hour format.
        let reset_times = self.settings.reset_time != ResetTime::Countdown;
        let reset_fields = (clock.is_none() && reset_times)
            .then(|| clock_fields(ClockMode::Auto, utc(now), host.utc_offset_secs, host.prefers_12h))
            .flatten();
        let tf = clock.as_ref().or(reset_fields.as_ref()).map_or(0, |cf| cf.hour_format);
        let prefs_changed = self.sent_lv != Some(self.settings.liveliness)
            || self.sent_aa != Some(aa)
            || self.sent_pm != Some(pm)
            || self.sent_rt != Some(rt)
            || self.sent_ss != Some(ss)
            || self.sent_pk != Some(pk)
            || self.sent_ds != Some(ds)
            || self.sent_quiet != quiet
            || self.sent_k != Some(k)
            || self.sent_th != Some(th)
            || self.sent_tf != Some(tf)
            || self.sent_clock_on != Some(clock.is_some());

        let (mut payload, kind) = if self.logged_out
            || ((self.codex_gone || self.shown_changed) && self.active.is_none())
        {
            if !(self.fresh_poll || self.attention.pending() || self.shown_changed) {
                return None;
            }
            (Payload::no_data(), WriteKind::NoData)
        } else {
            // Nothing to show until the first good poll.
            let reading = self.active_reading()?.clone();
            // Right after a switch the device gets the shown account's
            // numbers as a replay first, even fresh ones (a poll still
            // waiting from before the switch, or a reconnect's resend): the
            // jump from another account's numbers isn't usage.
            let kind = if self.fresh_poll && !self.shown_changed {
                WriteKind::Poll
            } else if self.attention.pending() {
                WriteKind::Attention
            } else if (new_event || a_changed || n_changed || prefs_changed || self.mode_changed) && !self.stale(now)
                || self.shown_changed
            {
                // Any ok payload refreshes the device's DATA_FRESH_MS, so
                // while the numbers are stale only alerts and polls go out
                // and the device can show its stale state. A switch goes out
                // even then, once, so the device shows the account the app
                // does; it goes stale on its own when nothing follows. A
                // change of `al` alone doesn't: the same account's numbers
                // are on the device already.
                WriteKind::Event
            } else if !self.stale(now) && heartbeat_due(self.last_write, self.settings.heartbeat_interval, now) {
                WriteKind::Heartbeat
            } else {
                return None;
            };
            let mut p = if reset_times && !self.device_mini {
                Payload::for_reset_clock(&reading, utc(now))
            } else {
                Payload::from_reading(&reading, utc(now))
            };
            // Which account, with two or more: the device names it when it
            // changes (and now and then), "Auto:" for the most recent one,
            // and starts its rate math over on another account's numbers.
            if self.board_choices().len() > 1 {
                p.an = self.active.as_ref().map(|a| crate::payload::account_name(a, self.home.as_deref()));
                p.al = p.an.as_ref().and(self.shows_auto_named().then_some(1));
            }
            if self.settings.reset_chime && !self.device_mini {
                p.c = Some(1);
            }
            if let Some(cf) = clock {
                p.t = Some(cf.local_epoch);
                p.tf = Some(cf.hour_format);
            } else if let Some(cf) = reset_fields {
                p.lt = Some(cf.local_epoch);
                p.tf = Some(cf.hour_format);
            }
            if !reset_times {
                (p.so, p.wo) = (None, None);
            }
            if kind != WriteKind::Poll {
                p.rp = Some(1);
            }
            p.lv = Some(self.settings.liveliness);
            p.aa = Some(aa);
            p.pm = Some(pm);
            p.rt = Some(rt);
            p.ss = Some(ss);
            p.pk = Some(pk);
            p.ds = Some(ds);
            if let Some(quiet) = quiet {
                let (begins_in, ends_in) = quiet_countdown(quiet, utc(now), host.utc_offset_secs);
                (p.qs, p.qe) = (Some(begins_in), Some(ends_in));
            }
            [p.k1, p.k2, p.k3] = k.map(Some);
            p.th = Some(th);
            // The Fable overlay's colour goes with Claude's numbers only; the
            // device keeps the last one, and the Codex screen draws no strip.
            if p.pv.is_none() {
                p.fc = Some(th.fable());
            }
            (p, kind)
        };

        let questions = if self.device_mini { self.settings.event_sound(4) != 0 } else { self.settings.alert_chime };
        let att = self.attention.fields(questions && self.settings.board_sound);
        // Board v2: a hook question and a new waiting chat share one ding,
        // and none rings under the night clock.
        let beep = self.settings.board_questions
            && att.beep
            && !(self.v2.enabled && self.night_shown())
            && !(self.v2.enabled && self.settings.orca_chats && !self.v2.tracker.hook_alert_may_ring(now));
        if beep {
            payload.b = Some(1);
        }
        payload.m = att.message.filter(|_| self.settings.board_questions);
        if att.clear {
            payload.x = Some(1);
        }
        if hooks {
            payload.a = Some(level);
            payload.n = Some(sessions);
            if event_fresh {
                if let Some(code) = self.activity.latest {
                    payload.e = Some(code.as_str().to_owned());
                    payload.es = Some(self.activity.seq);
                }
            }
        }
        Some(Write { payload, kind })
    }

    /// The write from [`Engine::next_write`] reached the device.
    pub fn mark_written(&mut self, now: i64, w: &Write) {
        self.last_write = Some(now);
        self.fresh_poll = false;
        if w.payload.b.is_some() || w.payload.m.is_some() || w.payload.x.is_some() || self.attention.pending() {
            self.attention.mark_sent();
        }
        // The hook's ding rang (it reached the board): Orca's episode for the
        // same question shares it.
        if w.payload.b.is_some() {
            self.v2.tracker.note_hook_ding(now);
        }
        if let Some(es) = w.payload.es {
            self.sent_seq = es;
        }
        if let Some(a) = w.payload.a {
            if self.sent_a != Some(a) {
                self.sent_a_at = now;
            }
            self.sent_a = Some(a);
        }
        if let Some(n) = w.payload.n {
            self.sent_n = Some(n);
        }
        if let Some(lv) = w.payload.lv {
            self.sent_lv = Some(lv);
        }
        if let Some(aa) = w.payload.aa {
            self.sent_aa = Some(aa);
        }
        if let Some(pm) = w.payload.pm {
            self.sent_pm = Some(pm);
        }
        if let Some(rt) = w.payload.rt {
            self.sent_rt = Some(rt);
        }
        if let Some(ss) = w.payload.ss {
            self.sent_ss = Some(ss);
        }
        if let Some(pk) = w.payload.pk {
            self.sent_pk = Some(pk);
        }
        if let Some(ds) = w.payload.ds {
            self.sent_ds = Some(ds);
            // `qs`/`qe` count down to the quiet hours without naming them, so
            // which ones went out is read from the settings they came from.
            self.sent_quiet = w.payload.qs.and(self.quiet_hours());
        }
        if let (Some(k1), Some(k2), Some(k3)) = (w.payload.k1, w.payload.k2, w.payload.k3) {
            self.sent_k = Some([k1, k2, k3]);
        }
        if let Some(th) = w.payload.th {
            self.sent_th = Some(th);
        }
        // Every data payload carries the clock (no `tf` means it's off).
        if w.kind != WriteKind::NoData {
            self.sent_tf = Some(w.payload.tf.unwrap_or(0));
            self.sent_clock_on = Some(w.payload.t.is_some());
        }
        // The switch reached the device: the shown account's numbers, or
        // "no data", after which it shows no account's. Every data write
        // carries `al`.
        self.shown_changed = false;
        self.mode_changed = false;
        if w.kind == WriteKind::Poll {
            self.polled_account = self.active.clone();
        }
    }

    /// Snapshot for the UI.
    pub fn status(&self, now: i64) -> EngineStatus {
        let st = self.active_state();
        let retry_at = self.settings.accounts().filter_map(|(dir, _)| self.accounts.get(dir)?.backoff.retry_at()).min();
        EngineStatus {
            offline: retry_at.is_some(),
            retry_at,
            active_account: self.active.clone(),
            menu_account: self.in_use(false).or_else(|| self.in_use(true)),
            reading: st.and_then(|a| a.last.clone()),
            age_secs: st.and_then(|a| a.age(now)),
            stale: self.stale(now),
            logged_out: self.logged_out,
            errors: self
                .accounts
                .iter()
                .filter_map(|(k, a)| {
                    // A 429's pause comes from the backoff, as the Overview's
                    // does: a probe's answer clears the error, not the pause.
                    let paused = a.backoff.until().filter(|u| a.backoff.throttled() && *u > now);
                    let provider = self.provider(k);
                    let (message, retrying) = match (paused, &a.last_error) {
                        (Some(until), _) => {
                            (crate::usage::paused_message_by(provider, until, crate::platform::utc_offset_secs()), true)
                        }
                        (None, Some(e)) => (e.user_message_for(provider, a.backoff.remaining(now)), e.is_transient()),
                        (None, None) => return None,
                    };
                    Some(AccountError { dir: k.clone(), message, retrying })
                })
                .collect(),
            attention: self.attention.active(),
            activity: self.activity.level(now),
            sessions: self.activity.sessions_active(now),
            hooks: self.activity.hooks_seen,
            mood: st.and_then(|a| a.last.as_ref()).map(|_| self.rate.mood(self.activity.level(now))),
            claude_work_at: if self.activity.working(now) {
                Some(now)
            } else {
                self.activity.last_prompt_ts.max(self.activity.last_tool_ts).max(self.claude_rise_at)
            },
            next_poll_at: self
                .next_due(now)
                .map(|(t, _)| t)
                .into_iter()
                .chain(self.settings.codex_dirs.iter().map(|d| self.codex_due(d).max(now)))
                .min(),
            refresh_at: self.active.as_ref().and_then(|a| {
                if let Some(t) = self.accounts.get(a)?.backoff.retry_at() {
                    return Some(t);
                }
                if self.is_codex(a) {
                    let st = self.accounts.get(a)?;
                    let gap = st.last_attempt_at.map(|t| t + crate::codex::MIN_GAP_SECS);
                    gap.max(st.backoff.until())
                } else {
                    self.refresh_at(a, now)
                }
            }),
            // The shown account, or the first one while nothing is shown yet.
            paused_until: self
                .active
                .as_ref()
                .or(self.settings.config_dirs.first())
                .and_then(|d| self.accounts.get(d))
                .filter(|a| a.backoff.throttled())
                .and_then(|a| a.backoff.until())
                .filter(|u| *u > now),
            polling: !self.in_flight.is_empty() || !self.codex_in_flight.is_empty(),
            accounts: self.account_rows(now),
            usage: self.usage_summary(now),
            chats: self.chat_rows(),
            desk: self.v2.desk_view(),
            night: self.night_shown(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attention::AlertKind;
    use crate::config::{ConfigFile, Settings};
    use crate::events::HookKind;
    use crate::paths::Paths;
    use crate::usage::Window;
    use std::path::Path;
    use std::time::Duration;

    const T0: i64 = 1_760_000_000;

    fn settings(text: &str) -> Settings {
        Settings::from_config(&ConfigFile::parse(text), &Paths::under(Path::new("/h")), None)
    }

    fn reading(s: u32) -> UsageReading {
        UsageReading {
            session: Some(Window { pct: s, resets_at: Some(utc(T0 + 3600)) }),
            week: Some(Window { pct: 10, resets_at: Some(utc(T0 + 86_400)) }),
            // As `AccountState::record` labels a reading with a session
            // window, so recorded readings compare equal.
            session_limit: crate::usage::SessionLimit::Applies,
            ..Default::default()
        }
    }

    fn ev(ts: i64, kind: &str) -> HookEvent {
        HookEvent { ts, kind: HookKind::parse(kind), session: "s1".into(), account: None }
    }

    fn write(e: &mut Engine, now: i64) -> Option<Write> {
        let w = e.next_write(now, HostClock::default())?;
        e.mark_written(now, &w);
        Some(w)
    }

    // ---- The account list (`{"ma":[…]}`) ----

    const FOUR: &str =
        "config_dirs = ~/p, ~/w, ~/d\ncodex_dirs = ~/.codex\naccount_labels = Personal: ~/p, Work: ~/w, Dev: ~/d, Codex: ~/.codex\n";

    fn weekly(w: u32, fable: u32) -> UsageReading {
        UsageReading {
            week: Some(Window { pct: w, resets_at: Some(utc(T0 + 86_400)) }),
            models: vec![("Fable".into(), Window { pct: fable, resets_at: Some(utc(T0 + 86_400)) })],
            session_limit: crate::usage::SessionLimit::Absent,
            ..Default::default()
        }
    }

    /// Personal and Work read, Dev never, Codex at 0 %; the board takes lists.
    fn four(multi: bool) -> Engine {
        let mut e = Engine::new(settings(FOUR));
        e.set_home(PathBuf::from("/h"));
        e.set_device_multi(multi);
        e.on_poll_results(
            T0,
            vec![(PathBuf::from("/h/p"), Ok(weekly(91, 74))), (PathBuf::from("/h/w"), Ok(weekly(89, 82)))],
        );
        e.on_codex_results(T0, vec![(PathBuf::from("/h/.codex"), codex_ok(0))]);
        e
    }

    #[test]
    fn single_account_detail_requires_mini() {
        let mut e = Engine::new(settings("config_dirs = /h/p\n"));
        e.set_device_multi(true);
        assert!(e.next_list_write(T0).is_none());
        e.set_device_mini(true);
        let l = e.next_list_write(T0).unwrap();
        assert_eq!(l.ma.len(), 1);
        assert!(l.ma[0].w.is_none());
    }
    #[test]
    fn full_weather_and_sound_preferences_fit_with_four_maximum_histories() {
        let mut e = four(true);
        let mut s = e.settings().clone();
        s.weather_enabled = true;
        s.weather_location = Some((-9000, -18000));
        s.board_weather = true;
        s.notify_weather = true;
        e.update_settings(s);
        e.set_device_mini(true);
        let Some(Outgoing::Mini(bytes, None)) = e.mini_write(T0) else { panic!() };
        let mut payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload["md"]["wx"], serde_json::json!([-9000, -18000, 0, 1, 1]));
        assert_eq!(payload["md"]["extra"], serde_json::json!([7, 6, 0]));
        let rows = payload["md"]["rows"].as_array_mut().unwrap();
        assert_eq!(rows.len(), 4);
        for row in rows {
            *row = serde_json::json!(["\\".repeat(6), 2147483647, [100, 100, 100, 100, 100, 100, 100]]);
        }
        assert!(serde_json::to_vec(&payload).unwrap().len() <= 500);
    }
    #[test]
    fn mini_requires_capability_and_only_replays_settings() {
        let mut e = four(true);
        assert!(e.mini_write(T0).is_none());
        e.set_device_mini(true);
        list(&mut e, T0).unwrap();
        let w = e.mini_write(T0).unwrap();
        let Outgoing::Mini(ref bytes, None) = w else { panic!() };
        assert!(bytes.len() <= 500);
        let v: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(v["md"]["vol"], 100);
        assert_eq!(v["md"]["sens"], 1);
        assert_eq!(v["md"]["sounds"], serde_json::json!([1, 2, 3]));
        e.mark_outgoing(T0, &w);
        assert!(e.mini_write(T0 + 1).is_none());
        e.mini_events.push_back(crate::warnings::Event {
            folder: "/h/p".into(),
            lane: "week".into(),
            notice: crate::warnings::Notice::Back,
            // Its poll ended during the tick that began at T0 + 1.
            at: T0 + 2,
        });
        // The reset started on a whole minute. Send its updated countdown before the alert.
        let updated = e.mini_write(T0 + 1).unwrap();
        assert!(matches!(updated, Outgoing::List(_)));
        e.mark_outgoing(T0 + 1, &updated);
        let event = e.mini_write(T0 + 2).unwrap();
        assert!(matches!(event, Outgoing::Mini(_, Some(_))));
        e.mark_outgoing(T0 + 2, &event);
        assert!(e.mini_write(T0 + 3).is_none());
        for (version, supported) in
            [(Some("mini-2.9.3"), false), (Some("mini-2.9.4"), true), (None, false), (Some("mini-2.10.0"), true)]
        {
            e.set_board_version(version);
            e.mini_events.push_back(crate::warnings::Event {
                folder: "/h/p".into(),
                lane: "week".into(),
                notice: crate::warnings::Notice::Threshold(100),
                at: T0,
            });
            let write = e.mini_write(T0 + 4);
            assert_eq!(write.is_some(), supported);
            if let Some(w) = write {
                e.mark_outgoing(T0 + 4, &w);
            }
        }
        // The number an older board doesn't know never reaches it.
        let mut with_bell = e.settings().clone();
        (with_bell.sounds[0], with_bell.other_sounds[1]) = (9, 9);
        e.update_settings(with_bell);
        for (version, sound) in [("mini-2.9.8", 5), ("mini-2.9.9", 9), ("mini-3.0.0", 9)] {
            e.set_board_version(Some(version));
            let Some(Outgoing::Mini(frame, None)) = e.mini_write(T0 + 80) else { panic!("{version}") };
            let v: serde_json::Value = serde_json::from_slice(&frame).unwrap();
            assert_eq!((v["md"]["sounds"][0].as_u64(), v["md"]["extra"][1].as_u64()), (Some(sound), Some(sound)));
        }
        e.set_device_mini(false);
        assert!(e.mini_write(T0 + 90).is_none());
    }

    fn list(e: &mut Engine, now: i64) -> Option<crate::account_list::AccountList> {
        let l = e.next_list_write(now)?;
        e.mark_list_written(now, &l);
        Some(l)
    }

    #[test]
    fn list_needs_device_support() {
        assert!(four(false).next_list_write(T0).is_none(), "stock firmware would read it as no data");
        assert!(four(true).next_list_write(T0).is_some());
    }

    #[test]
    fn copilot_does_not_change_board_payload_or_picker() {
        let mut before = four(true);
        let mut after = four(true);
        let mut cfg = after.settings().clone();
        cfg.copilot = true;
        cfg.copilot_menu = true;
        let order = cfg.account_order.clone();
        cfg.move_menu_account(4, 0);
        assert_eq!(cfg.account_order, order);
        assert_eq!(cfg.mac_accounts(false)[0].1, Provider::Copilot);
        after.update_settings(cfg);
        for e in [&mut before, &mut after] {
            e.set_device_mini(true);
            e.set_device_v2(true);
        }
        assert_eq!(before.next_list_write(T0).unwrap().encode(), after.next_list_write(T0).unwrap().encode());
        assert_eq!(before.status(T0).accounts, after.status(T0).accounts);
        assert_eq!(before.next_device_account(T0), after.next_device_account(T0));
        let clock = HostClock { utc_offset_secs: 0, prefers_12h: true };
        for i in 0..10 {
            let left = before.next_outgoing(T0 + i, clock);
            let right = after.next_outgoing(T0 + i, clock);
            let bytes = |o: &Outgoing| match o {
                Outgoing::Mini(data, _) => data.clone(),
                Outgoing::Usage(w) => w.payload.encode(512),
                Outgoing::List(list) => list.encode(),
                Outgoing::V2(w) => w.bytes.clone(),
            };
            assert_eq!(left.as_ref().map(bytes), right.as_ref().map(bytes));
            if let Some(o) = left {
                before.mark_outgoing(T0 + i, &o)
            }
            if let Some(o) = right {
                after.mark_outgoing(T0 + i, &o)
            }
        }
    }
    #[test]
    fn list_orders_and_labels() {
        let mut e = four(true);
        let l = list(&mut e, T0).unwrap();
        let names: Vec<&str> = l.ma.iter().map(|x| x.n.as_str()).collect();
        assert_eq!(names, ["Personal", "Work", "Dev", "Codex"]);
        assert_eq!((l.ma[0].w, l.ma[0].wf, l.ma[0].wr), (Some(91), Some(74), Some(1440)));
        assert_eq!((l.ma[3].w, l.ma[3].cx, l.ma[3].wf), (Some(0), Some(1), None), "Codex: no Fable");
        let active = e.status(T0).active_account.unwrap();
        let in_use: Vec<usize> = l.ma.iter().enumerate().filter(|(_, x)| x.u == Some(1)).map(|(i, _)| i).collect();
        let order = [PathBuf::from("/h/p"), PathBuf::from("/h/w"), PathBuf::from("/h/d"), PathBuf::from("/h/.codex")];
        assert_eq!(in_use, vec![order.iter().position(|d| *d == active).unwrap(), 3], "one dot per kind");
    }

    #[test]
    fn codex_activity_never_displaces_claude() {
        let mut e = four(true);
        let (w, x) = (PathBuf::from("/h/w"), PathBuf::from("/h/.codex"));
        e.on_poll_results(T0 + 1, vec![(w.clone(), Ok(weekly(99, 0)))]);
        e.auto_active = Some(x.clone());
        assert_eq!(e.in_use(false), Some(w.clone()));
        e.orca_active = Some("/h/p".into());
        e.settings.follow_orca = true;
        let flags =
            |e: &Engine| e.account_rows(T0).into_iter().filter(|a| a.in_use).map(|a| a.folder).collect::<Vec<_>>();
        assert_eq!(flags(&e), vec![PathBuf::from("/h/p"), x.clone()]);
        e.settings.follow_orca = false;
        assert_eq!(flags(&e), vec![w, x]);
        assert_eq!(e.account_list(T0).ma.iter().filter(|a| a.u == Some(1)).count(), 2);
    }

    #[test]
    fn unread_account_has_no_w() {
        let l = four(true).next_list_write(T0).unwrap();
        assert_eq!(l.ma[2].n, "Dev");
        assert_eq!((l.ma[2].w, l.ma[2].wr, l.ma[2].st), (None, None, None), "never 0 %");
    }

    #[test]
    fn labels_follow_their_folder() {
        // Work removed, a new account added: every name stays on its own card.
        let mut e = Engine::new(settings(
            "config_dirs = ~/p, ~/d, ~/new\ncodex_dirs = ~/.codex\naccount_labels = Personal: ~/p, Work: ~/w, Dev: ~/d, Codex: ~/.codex\n",
        ));
        e.set_home(PathBuf::from("/h"));
        e.set_device_multi(true);
        let names: Vec<String> = e.next_list_write(T0).unwrap().ma.into_iter().map(|x| x.n).collect();
        assert_eq!(names, ["Personal", "Dev", "~/new", "Codex"]);
    }

    #[test]
    fn labels_fall_back_to_the_folder() {
        let mut e = Engine::new(settings(
            "config_dirs = ~/p, ~/a-very-long-folder\naccount_labels = Mine: ~/p\ncodex_dirs =\n",
        ));
        e.set_home(PathBuf::from("/h"));
        e.set_device_multi(true);
        let l = e.next_list_write(T0).unwrap();
        assert_eq!(l.ma[0].n, "Mine");
        assert_eq!(l.ma[1].n, "~/a-very-lon", "the folder's name, cut to 12");
    }

    #[test]
    fn stale_account_marked() {
        let mut e = four(true);
        for i in 1..=3 {
            e.on_poll_results(T0 + 200 * i, vec![(PathBuf::from("/h/w"), Err(UsageError::Timeout))]);
        }
        let l = e.next_list_write(T0 + 700).unwrap();
        assert_eq!((l.ma[1].w, l.ma[1].st), (Some(89), Some(1)), "last numbers, marked stale");
        assert_eq!(l.ma[0].st, None);
    }

    #[test]
    fn list_resent_after_60s_and_on_change() {
        let mut e = four(true);
        assert_eq!(list(&mut e, T0).unwrap().ma[0].wr, Some(1440));
        assert_eq!(list(&mut e, T0 + 1).unwrap().ma[0].wr, Some(1439));
        assert!(e.next_list_write(T0 + 10).is_none(), "unchanged, too soon");
        assert!(list(&mut e, T0 + 61).is_some(), "keeps the board's 5-min list alive");
        e.on_poll_results(T0 + 70, vec![(PathBuf::from("/h/d"), Ok(weekly(34, 12)))]);
        let l = list(&mut e, T0 + 70).unwrap();
        assert_eq!(l.ma[2].w, Some(34), "a change goes out at once");
    }

    #[test]
    fn one_at_a_time_clears_the_boards_list_once() {
        let mut e = four(true);
        assert!(list(&mut e, T0).is_some());
        let mut one = e.settings().clone();
        one.device_layout = DeviceLayout::One;
        e.update_settings(one);
        let l = list(&mut e, T0 + 5).expect("an empty list, so the board drops its own");
        assert!(l.ma.is_empty());
        assert!(e.next_list_write(T0 + 200).is_none(), "once");
    }

    #[test]
    fn a_v2_board_always_gets_the_time() {
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        e.set_device_v2(true);
        let host = HostClock { utc_offset_secs: 0, prefers_12h: true };
        let w = std::iter::from_fn(|| match e.next_outgoing(T0, host) {
            Some(Outgoing::Usage(w)) => Some(Some(*w)),
            Some(o) => {
                e.mark_outgoing(T0, &o);
                Some(None)
            }
            None => None,
        })
        .flatten()
        .next()
        .expect("a usage write");
        assert!(w.payload.t.is_some(), "clock off in the config: the v2 header still has the time");
    }

    #[test]
    fn presets_8_and_9_only_to_a_v2_board() {
        let mut e = Engine::new(settings("button_primary = desk-status\nbutton_secondary = hide-or-night\n"));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        let w = e.next_write(T0, HostClock::default()).unwrap();
        assert_eq!((w.payload.k1, w.payload.k2), (Some(0), Some(0)), "stock firmware: nothing, not 8/9");
        e.mark_written(T0, &w);
        e.set_device_v2(true);
        let w = e.next_write(T0 + 1, HostClock::default()).unwrap();
        assert_eq!((w.payload.k1, w.payload.k2), (Some(8), Some(9)));
    }

    #[test]
    fn list_overdue_after_two_minutes() {
        let mut e = four(true);
        assert!(e.list_overdue(T0), "the first list on a link goes at once");
        assert!(list(&mut e, T0).is_some());
        assert!(!e.list_overdue(T0 + 61), "due, not overdue");
        assert!(e.list_overdue(T0 + 120), "two minutes: it goes before other writes");
        e.set_device_multi(false);
        assert!(!e.list_overdue(T0 + 300), "never to a board without lists");
    }

    #[test]
    fn reconnect_resends_list() {
        let mut e = four(true);
        assert!(list(&mut e, T0).is_some());
        e.on_connected();
        assert!(e.next_list_write(T0 + 1).is_some());
    }

    #[test]
    fn board_without_lists_after_reconnect_gets_none() {
        let mut e = four(true);
        assert!(list(&mut e, T0).is_some());
        e.set_device_multi(false);
        assert!(e.next_list_write(T0 + 120).is_none());
    }

    #[test]
    fn device_layout_one_sends_no_list() {
        let mut e = Engine::new(settings(&format!("{FOUR}device_layout = one\n")));
        e.set_device_multi(true);
        assert!(e.next_list_write(T0).is_none());
    }

    #[test]
    fn single_account_sends_no_list() {
        let mut e = Engine::new(settings("codex_dirs =\n"));
        e.set_device_multi(true);
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(weekly(10, 1)))]);
        assert!(e.next_list_write(T0).is_none());
    }

    #[test]
    fn nothing_before_first_poll_then_poll_write() {
        let mut e = Engine::new(settings(""));
        assert_eq!(e.poll_due(T0), Some(PollReason::Startup));
        assert!(write(&mut e, T0).is_none());
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        let w = write(&mut e, T0).unwrap();
        assert_eq!(w.kind, WriteKind::Poll);
        assert_eq!(
            w.payload.to_json(),
            r#"{"s":15,"sr":60,"w":10,"wr":1440,"st":"allowed","acct":"pro","ok":true,"lv":3,"aa":120,"pm":0,"rt":0,"ss":10,"pk":1,"ds":0,"k1":1,"k2":2,"k3":6,"th":"0000001f1f1eeeece78f8d88d97757788c5de0a458e070601c1c1bd97757141413","fc":"9775c7"}"#
        );
        assert!(write(&mut e, T0 + 1).is_none());
    }

    // No 5-hour limit: "week" on the wire with the session left "not
    // started" for older firmware, and the weekly reset wakes the account.
    #[test]
    fn no_session_limit_payload_and_weekly_wake() {
        let mut e = Engine::new(settings(""));
        let dir = PathBuf::from("/h/.claude");
        let ultra = UsageReading {
            week: Some(Window { pct: 48, resets_at: Some(utc(T0 + 86_400)) }),
            session_limit: crate::usage::SessionLimit::Absent,
            ..Default::default()
        };
        e.on_poll_results(T0, vec![(dir.clone(), Ok(ultra))]);
        assert_eq!(e.clock(&dir, T0 + 60).wake_at, Some(T0 + 86_400));
        assert_eq!(e.source(&dir, T0 + 60), Source::Usage);
        let w = write(&mut e, T0).unwrap();
        assert_eq!(
            w.payload.to_json(),
            r#"{"s":0,"sr":-1,"w":48,"wr":1440,"st":"allowed","acct":"week","ok":true,"lv":3,"aa":120,"pm":0,"rt":0,"ss":10,"pk":1,"ds":0,"k1":1,"k2":2,"k3":6,"th":"0000001f1f1eeeece78f8d88d97757788c5de0a458e070601c1c1bd97757141413","fc":"9775c7"}"#
        );
        // An account with the limit still wakes at its session reset.
        e.on_poll_results(T0 + 200, vec![(dir.clone(), Ok(reading(5)))]);
        assert_eq!(e.clock(&dir, T0 + 260).wake_at, Some(T0 + 3600));
    }

    // Heartbeat replays (bash parity + rp marker), and none once stale.
    #[test]
    fn heartbeat_replays_with_aged_countdowns() {
        let mut e = Engine::new(settings("reset_chime = on\n"));
        let dir = PathBuf::from("/h/.claude");
        e.on_poll_results(T0, vec![(dir.clone(), Ok(reading(15)))]);
        write(&mut e, T0).unwrap();
        assert!(write(&mut e, T0 + 59).is_none());
        let hb = write(&mut e, T0 + 300).unwrap();
        assert_eq!(hb.kind, WriteKind::Heartbeat);
        assert_eq!(
            hb.payload.to_json(),
            r#"{"s":15,"sr":55,"w":10,"wr":1435,"st":"allowed","acct":"pro","c":1,"ok":true,"rp":1,"lv":3,"aa":120,"pm":0,"rt":0,"ss":10,"pk":1,"ds":0,"k1":1,"k2":2,"k3":6,"th":"0000001f1f1eeeece78f8d88d97757788c5de0a458e070601c1c1bd97757141413","fc":"9775c7"}"#
        );
        // Three misses: stale, heartbeats stop so the device's freshness lapses.
        for i in 1..=3 {
            e.on_poll_results(T0 + 300 + i, vec![(dir.clone(), Err(UsageError::Timeout))]);
        }
        assert!(e.stale(T0 + 304));
        assert!(write(&mut e, T0 + 1000).is_none());
        assert_eq!(e.status(T0 + 1000).reading, Some(reading(15)), "last values kept");
    }

    #[test]
    fn multi_account_selection_and_glitch_keeps_choice() {
        let mut e = Engine::new(settings("config_dirs = ~/.claude, ~/.claude-work\n"));
        let a = PathBuf::from("/h/.claude");
        let b = PathBuf::from("/h/.claude-work");
        assert_eq!(e.begin_poll(T0).unwrap().accounts, vec![a.clone(), b.clone()]);
        e.on_poll_results(T0, vec![(a.clone(), Ok(reading(10))), (b.clone(), Ok(reading(30)))]);
        assert_eq!(e.status(T0).active_account, Some(b.clone()));
        e.on_poll_results(T0 + 60, vec![(a.clone(), Ok(reading(20))), (b.clone(), Ok(reading(30)))]);
        assert_eq!(e.status(T0).active_account, Some(a.clone()));
        // A misses: still shown with its last values.
        e.on_poll_results(T0 + 120, vec![(a.clone(), Err(UsageError::Timeout)), (b.clone(), Ok(reading(30)))]);
        assert_eq!(e.status(T0).active_account, Some(a.clone()));
        assert_eq!(e.status(T0).reading.unwrap().session_pct(), 20);
        // B tokenless/logged out doesn't matter while A works.
        e.on_poll_results(T0 + 180, vec![(a.clone(), Ok(reading(20))), (b, Err(UsageError::NotLoggedIn("x".into())))]);
        assert!(!e.status(T0 + 180).logged_out);
    }

    // An account whose main meter changes kind (verified for no 5-hour
    // limit, or a first reading that couldn't tell): its jump from the
    // session's 0 % to the week's 48 % is not a rise, so the shown account
    // stays, and the rate math starts over rather than read it as heavy use.
    #[test]
    fn a_change_of_meter_kind_is_not_a_rise() {
        use crate::usage::SessionLimit;
        let week = |pct| UsageReading { week: Some(Window { pct, resets_at: None }), ..Default::default() };
        let ultra = |pct| UsageReading { session_limit: SessionLimit::Absent, ..week(pct) };
        let mut e = Engine::new(settings("config_dirs = ~/.claude, ~/.claude-work\n"));
        let a = PathBuf::from("/h/.claude");
        let b = PathBuf::from("/h/.claude-work");
        e.on_poll_results(T0, vec![(a.clone(), Ok(reading(10))), (b.clone(), Ok(week(48)))]);
        e.on_poll_results(T0 + 60, vec![(a.clone(), Ok(reading(12))), (b.clone(), Ok(week(48)))]);
        assert_eq!(e.status(T0 + 60).active_account, Some(a.clone()));
        e.on_poll_results(T0 + 120, vec![(a.clone(), Ok(reading(12))), (b.clone(), Ok(ultra(48)))]);
        assert_eq!(e.status(T0 + 120).active_account, Some(a.clone()), "B's 0 → 48 isn't activity");
        e.on_poll_results(T0 + 180, vec![(a.clone(), Ok(reading(12))), (b.clone(), Ok(ultra(49)))]);
        assert_eq!(e.status(T0 + 180).active_account, Some(b), "B's week moving is");
        // One account: the change doesn't read as 48 points in ten minutes.
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(a.clone(), Ok(week(48)))]);
        e.on_poll_results(T0 + 600, vec![(a, Ok(ultra(48)))]);
        assert_eq!(e.status(T0 + 600).mood, Some(Mood::Idle));
    }

    // A miss on the shown account is never a poll, even when another
    // account answered: its old values must not reach the rate math.
    #[test]
    fn miss_on_shown_account_is_not_a_poll() {
        let mut e = Engine::new(settings("config_dirs = ~/.claude, ~/.claude-work\n"));
        let a = PathBuf::from("/h/.claude");
        let b = PathBuf::from("/h/.claude-work");
        e.on_poll_results(T0, vec![(a.clone(), Ok(reading(20))), (b.clone(), Ok(reading(5)))]);
        assert_eq!(write(&mut e, T0).unwrap().kind, WriteKind::Poll);
        e.on_poll_results(T0 + 30, vec![(a.clone(), Err(UsageError::Timeout)), (b, Ok(reading(5)))]);
        assert_eq!(e.status(T0 + 30).active_account, Some(a));
        assert!(write(&mut e, T0 + 30).is_none(), "no poll write for the shown account's old values");
        // The keep-alive still carries them, marked as a replay.
        assert_eq!(write(&mut e, T0 + 60).unwrap().payload.rp, Some(1));
    }

    // Stale: hook events stop refreshing the device, so its freshness lapses.
    #[test]
    fn stale_suppresses_event_writes() {
        let mut e = Engine::new(settings(""));
        let dir = PathBuf::from("/h/.claude");
        e.on_poll_results(T0, vec![(dir.clone(), Ok(reading(15)))]);
        write(&mut e, T0).unwrap();
        for i in 1..=3 {
            e.on_poll_results(T0 + i, vec![(dir.clone(), Err(UsageError::Timeout))]);
        }
        e.on_hook_event(&ev(T0 + 10, "UserPromptSubmit"), T0 + 10);
        assert!(write(&mut e, T0 + 10).is_none());
    }

    #[test]
    fn all_logged_out_sends_no_data() {
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Err(UsageError::NotLoggedIn("x".into())))]);
        let w = write(&mut e, T0).unwrap();
        assert_eq!((w.kind, w.payload.to_json().as_str()), (WriteKind::NoData, r#"{"ok":false}"#));
        assert!(write(&mut e, T0 + 100).is_none());
    }

    // Ported from test_windows_reconnect.py::test_transient_poll_failure_does_not_set_error
    // and test_freeride.py: only a login problem on every account is "no
    // data"; a glitch (timeout, bad output, CLI missing) stays silent.
    #[test]
    fn transient_failures_are_not_no_data() {
        let mut e = Engine::new(settings("config_dirs = ~/.claude, ~/.claude-work\n"));
        let (a, b) = (PathBuf::from("/h/.claude"), PathBuf::from("/h/.claude-work"));
        e.on_poll_results(
            T0,
            vec![(a.clone(), Err(UsageError::Timeout)), (b.clone(), Err(UsageError::Spawn("x".into())))],
        );
        assert!(!e.status(T0).logged_out);
        assert!(write(&mut e, T0).is_none());
        // One logged out, one glitching: still not "no data".
        e.on_poll_results(
            T0 + 30,
            vec![(a.clone(), Err(UsageError::NotLoggedIn("x".into()))), (b.clone(), Err(UsageError::Timeout))],
        );
        assert!(write(&mut e, T0 + 30).is_none());
        // Both need a login: no data, once.
        e.on_poll_results(
            T0 + 60,
            vec![(a, Err(UsageError::NotSubscription)), (b, Err(UsageError::NotLoggedIn("x".into())))],
        );
        assert_eq!(write(&mut e, T0 + 60).unwrap().kind, WriteKind::NoData);
    }

    // A spend-capped account drives the device's enterprise layout and the
    // multi-account choice by its spend %.
    #[test]
    fn spend_only_account() {
        use crate::usage::Spend;
        let mut e = Engine::new(settings(""));
        let r = UsageReading {
            spend: Some(Spend { pct: 41, resets_at: Some(utc(T0 + 86_400)), period: None }),
            ..Default::default()
        };
        assert_eq!(r.session_pct(), 41);
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(r))]);
        let w = write(&mut e, T0).unwrap();
        let rows = e.account_rows(T0);
        assert_eq!(rows[0].resets_at, Some(T0 + 86400));
        assert_eq!(rows[0].expected, None);
        assert_eq!(e.usage_summary(T0).limits["/h/.claude"].spend_period.as_deref(), Some("month"));
        assert_eq!((w.payload.acct.as_deref(), w.payload.s, w.payload.pd), (Some("ent"), Some(41), Some(30)));
    }

    #[test]
    fn attention_rides_a_replay() {
        let mut e = Engine::new(settings("alert_chime = on\n"));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        write(&mut e, T0).unwrap();
        let alert = Alert {
            message: "Claude needs you".into(),
            session: "abc".into(),
            kind: AlertKind::Permission,
            at: SystemTime::now(),
        };
        e.on_attention(Some(alert.clone()), &HashMap::new());
        let w = write(&mut e, T0 + 2).unwrap();
        assert_eq!(w.kind, WriteKind::Attention);
        assert_eq!((w.payload.b, w.payload.m.as_deref(), w.payload.rp), (Some(1), Some("Permission needed!"), Some(1)));
        assert!(write(&mut e, T0 + 3).is_none());
        let clears: HashMap<_, _> = [("abc".to_owned(), alert.at + Duration::from_secs(1))].into();
        e.on_attention(None, &clears);
        let w = write(&mut e, T0 + 4).unwrap();
        assert_eq!((w.payload.x, w.payload.m.clone()), (Some(1), None));
    }

    #[test]
    fn stuck_alerts_end_by_expiry_or_device_dismissal() {
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        write(&mut e, T0).unwrap();
        let at = SystemTime::now();
        let alert = |s: &str| Alert { message: "m".into(), session: s.into(), kind: AlertKind::Permission, at };

        // A session killed before its clear: expires with an x=1.
        e.on_attention(Some(alert("gone")), &HashMap::new());
        write(&mut e, T0 + 2).unwrap();
        assert!(!e.expire_attention(at + Duration::from_secs(60)));
        assert!(e.expire_attention(at + crate::attention::ALERT_TTL));
        assert!(!e.status(T0).attention);
        assert_eq!(write(&mut e, T0 + 3).unwrap().payload.x, Some(1));

        // Tapped away on the device: gone here too, nothing sent back.
        e.on_attention(Some(alert(crate::attention::TEST_SESSION)), &HashMap::new());
        write(&mut e, T0 + 4).unwrap();
        e.on_device_dismissed();
        assert!(!e.status(T0).attention);
        assert!(write(&mut e, T0 + 5).is_none());
    }

    #[test]
    fn the_desktop_chime_follows_new_alerts() {
        let at = SystemTime::now();
        let alert = |s: &str, kind| Alert { message: "m".into(), session: s.into(), kind, at };
        let mut e = Engine::new(settings(""));
        e.on_attention(Some(alert("a", AlertKind::Permission)), &HashMap::new());
        assert!(!e.take_desktop_chime(), "off by default");
        let mut e = Engine::new(settings("desktop_chime = on\n"));
        e.on_attention(Some(alert("a", AlertKind::Permission)), &HashMap::new());
        assert!(e.take_desktop_chime());
        assert!(!e.take_desktop_chime(), "once per alert");
        // The same session again (AskUserQuestion notifies twice): no repeat.
        e.on_attention(Some(alert("a", AlertKind::Question)), &HashMap::new());
        assert!(!e.take_desktop_chime());
        // A kind that's turned off never chimes.
        e.on_attention(Some(alert("b", AlertKind::Idle)), &HashMap::new());
        assert!(!e.take_desktop_chime());
        // Cleared in the same tick it arrived: nothing to announce.
        let clears: HashMap<_, _> = [("c".to_owned(), at + Duration::from_secs(1))].into();
        e.on_attention(Some(alert("c", AlertKind::Permission)), &clears);
        assert!(!e.take_desktop_chime());
        // The test alert chimes, so the setting can be tried.
        e.on_attention(Some(alert(crate::attention::TEST_SESSION, AlertKind::Permission)), &HashMap::new());
        assert!(e.take_desktop_chime());
    }

    #[test]
    fn disabled_alert_kinds_never_alert() {
        let mut e = Engine::new(settings("alert_chime = on\n"));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        write(&mut e, T0).unwrap();
        let idle =
            Alert { message: "waiting".into(), session: "s".into(), kind: AlertKind::Idle, at: SystemTime::now() };
        e.on_attention(Some(idle.clone()), &HashMap::new());
        assert!(!e.status(T0).attention, "idle is off by default");
        assert!(write(&mut e, T0 + 2).is_none());
        e.update_settings(settings("alert_chime = on\nalert_on = idle\n"));
        e.on_attention(Some(idle), &HashMap::new());
        assert!(e.status(T0).attention);
    }

    #[test]
    fn hook_events_reach_the_device() {
        let mut e = Engine::new(settings(""));
        e.set_hooks_installed(true);
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        let w = write(&mut e, T0).unwrap();
        assert_eq!(w.payload.a, None, "no hooks seen yet");

        e.on_hook_event(&ev(T0 + 10, "UserPromptSubmit"), T0 + 10);
        // The prompt's poll waits out the 2-minute gap since the last one.
        assert_eq!(e.poll_due(T0 + 10), None);
        assert_eq!(e.poll_due(T0 + 120), Some(PollReason::Prompt));
        let w = write(&mut e, T0 + 10).unwrap();
        assert_eq!(w.kind, WriteKind::Event, "the event goes out before the poll lands");
        assert_eq!(
            (w.payload.e.as_deref(), w.payload.es, w.payload.n, w.payload.a),
            (Some("p"), Some(1), Some(1), Some(0))
        );
        assert_eq!(w.payload.rp, Some(1));
        e.on_poll_results(T0 + 11, vec![(PathBuf::from("/h/.claude"), Ok(reading(16)))]);
        let w = write(&mut e, T0 + 11).unwrap();
        assert_eq!((w.kind, w.payload.rp, w.payload.s), (WriteKind::Poll, None, Some(16)));

        // Tool calls raise `a`, sent at most every 5 s.
        for i in 0..5 {
            e.on_hook_event(&ev(T0 + 11 + i, "PostToolUse"), T0 + 11 + i);
        }
        assert!(write(&mut e, T0 + 14).is_none());
        let w = write(&mut e, T0 + 15).unwrap();
        assert_eq!(w.payload.a, Some(2));
        // `e` keeps riding along but doesn't trigger writes by itself.
        assert_eq!(w.payload.es, Some(1));

        e.on_hook_event(&ev(T0 + 30, "Stop"), T0 + 30);
        let w = write(&mut e, T0 + 30).unwrap();
        assert_eq!((w.payload.e.as_deref(), w.payload.es), (Some("s"), Some(2)));
        assert_eq!(e.poll_due(T0 + 40), None, "polled at T0+11: gap until T0+131");
        assert_eq!(e.poll_due(T0 + 131), Some(PollReason::AfterStop));

        // Old events stop riding along after a minute.
        let w = e.next_write(T0 + 200, HostClock::default()).unwrap();
        assert_eq!((w.payload.e, w.payload.es), (None, None));
    }

    #[test]
    fn reconnect_resends() {
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        write(&mut e, T0).unwrap();
        e.on_connected();
        assert_eq!(write(&mut e, T0 + 1).unwrap().kind, WriteKind::Poll);
    }

    #[test]
    fn settings_change_triggers_poll() {
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        assert_eq!(e.poll_due(T0 + 1), None);
        e.update_settings(settings("config_dirs = ~/.claude, ~/.w\n"));
        assert_eq!(e.poll_due(T0 + 1), Some(PollReason::Startup));
        assert_eq!(e.begin_poll(T0 + 1).unwrap().accounts, vec![PathBuf::from("/h/.w")], "only the new account");
    }

    // Keep awake reads what the engine has and asks for nothing: picking
    // or ending a choice makes no poll due and moves none.
    #[test]
    fn a_keep_awake_change_polls_nothing() {
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        let due = e.status(T0 + 1).next_poll_at;
        assert!(due.is_some_and(|at| at > T0 + 1), "{due:?}");
        for text in ["keep_awake = claude\n", "keep_awake = 3h\nkeep_awake_until = 1760010800\n", ""] {
            e.update_settings(settings(text));
            assert_eq!(e.status(T0 + 1).next_poll_at, due, "{text}");
        }
    }

    fn poll(e: &mut Engine, now: i64, answer: impl Fn(&Path) -> Result<UsageReading, UsageError>) -> Vec<PathBuf> {
        let Some(plan) = e.begin_poll(now) else { return Vec::new() };
        let results = plan.accounts.iter().map(|d| (d.clone(), answer(d))).collect();
        e.on_poll_results(now, results);
        plan.accounts
    }

    fn no_lines() -> Result<UsageReading, UsageError> {
        Err(UsageError::NoUsageLines("You are currently using your subscription".into()))
    }

    /// A reading with no known window (a session line without a reset), so
    /// `/usage` stays the source.
    fn usage_reading(s: u32) -> UsageReading {
        UsageReading { session: Some(Window { pct: s, resets_at: None }), ..reading(s) }
    }

    // The owner's case: the shown account's /usage comes back without its
    // lines (429). It keeps being shown with its last values, isn't polled
    // again for 10 minutes whatever asks, and the other account keeps its
    // own rhythm (12 min while no window is known).
    #[test]
    fn rate_limited_shown_account_backs_off_and_stays() {
        let mut e = Engine::new(settings("config_dirs = ~/.claude, ~/.claude-work\n"));
        e.set_hooks_installed(true);
        let (a, b) = (PathBuf::from("/h/.claude"), PathBuf::from("/h/.claude-work"));
        let pct = |d: &Path| if d == a { 40 } else { 10 };
        assert_eq!(poll(&mut e, T0, |d| Ok(usage_reading(pct(d)))), vec![a.clone(), b.clone()]);
        assert_eq!(e.status(T0).active_account, Some(a.clone()));
        e.request_device_refresh(T0 + 200);
        assert_eq!(poll(&mut e, T0 + 200, |d| if d == a { no_lines() } else { Ok(usage_reading(10)) }).len(), 2);
        let st = e.status(T0 + 200);
        assert_eq!(st.active_account, Some(a.clone()), "a rate limit doesn't flip the shown account");
        assert_eq!(st.reading.map(|r| r.session_pct()), Some(40));
        assert_eq!(
            st.errors,
            vec![AccountError {
                dir: a.clone(),
                message: "No usage data was returned. Trying again in about 10 minutes.".into(),
                retrying: true,
            }]
        );
        // A board request polls only the account that isn't backing off.
        e.request_device_refresh(T0 + 400);
        assert_eq!(poll(&mut e, T0 + 400, |_| Ok(usage_reading(10))), vec![b.clone()]);
        assert_eq!(e.status(T0 + 400).active_account, Some(a.clone()));
        e.on_hook_event(&ev(T0 + 450, "UserPromptSubmit"), T0 + 450);
        for t in [T0 + 450, T0 + 599, T0 + 799] {
            assert!(e.begin_poll(t).is_none(), "nothing due at {t}");
        }
        assert_eq!(e.status(T0 + 700).next_poll_at, Some(T0 + 800));
        assert_eq!(e.status(T0 + 700).refresh_at, Some(T0 + 800), "a board request waits for the backoff too");
        // Second miss: 20 minutes.
        assert_eq!(poll(&mut e, T0 + 800, |_| Err(UsageError::RateLimited { retry_after_secs: 400 })), vec![a.clone()]);
        assert!(e.status(T0 + 800).errors[0].message.starts_with("Usage paused by Anthropic until "));
        assert_eq!(poll(&mut e, T0 + 1120, |_| Ok(usage_reading(10))), vec![b.clone()], "B every 12 minutes");
        assert!(e.begin_poll(T0 + 1999).is_none_or(|p| !p.accounts.contains(&a)));
        // Back: errors clear, and the device gets a poll write.
        let polled = poll(&mut e, T0 + 2000, |d| Ok(usage_reading(pct(d) + 5)));
        assert!(polled.contains(&a));
        assert!(e.status(T0 + 2000).errors.is_empty());
        assert_eq!(write(&mut e, T0 + 2000).unwrap().kind, WriteKind::Poll);
    }

    // Without a claude binary, or for a listed folder that doesn't exist
    // (the probe would create it), there's no probe: the usage endpoint
    // answers every 12 minutes, window or not.
    #[test]
    fn without_a_probe_the_endpoint_answers_on_its_cadence() {
        let a = PathBuf::from("/h/.claude");
        for missing_folder in [false, true] {
            let mut e = Engine::new(settings(""));
            e.set_hooks_installed(true);
            if missing_folder {
                e.set_missing_folders(vec![a.clone()]);
            } else {
                e.set_claude_found(false);
            }
            e.on_poll_results(T0, vec![(a.clone(), Ok(reading(15)))]);
            let mine = HookEvent { account: Some(a.clone()), ..ev(T0 + 200, "UserPromptSubmit") };
            e.on_hook_event(&mine, T0 + 200);
            assert!(e.begin_poll(T0 + 200).is_none(), "a prompt doesn't speed it up ({missing_folder})");
            assert_eq!(plans(&mut e, T0 + 720), vec![ProbePlan::Usage], "{missing_folder}");
        }
    }

    // A block survives a restart: nothing calls the endpoint or /usage for
    // that account until it passes, even with a board refresh request.
    #[test]
    fn a_saved_block_holds_after_a_restart() {
        let a = PathBuf::from("/h/.claude");
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(a.clone(), Err(UsageError::Throttled { retry_after_secs: Some(3600) }))]);
        let saved = e.blocks(T0 + 10);
        assert_eq!(saved.get(&a).map(|b| b.until), Some(T0 + 3600));
        let mut fresh = Engine::new(settings(""));
        fresh.restore_blocks(&saved, T0 + 100);
        assert!(fresh.begin_poll(T0 + 100).is_none(), "start-up waits for the block");
        fresh.request_device_refresh(T0 + 200);
        assert!(fresh.begin_poll(T0 + 200).is_none(), "so does a board request");
        assert!(fresh.status(T0 + 200).errors[0].message.starts_with("Usage paused by Anthropic until "));
        assert_eq!(fresh.status(T0 + 200).paused_until, Some(T0 + 3600));
        assert_eq!(fresh.begin_poll(T0 + 3600).map(|p| p.plans), Some(vec![ProbePlan::Usage]));
        // Expired blocks aren't restored.
        let mut later = Engine::new(settings(""));
        later.restore_blocks(&saved, T0 + 4000);
        assert!(later.blocks(T0 + 4000).is_empty());
    }

    fn plans(e: &mut Engine, now: i64) -> Vec<ProbePlan> {
        e.begin_poll(now).map(|p| p.plans).unwrap_or_default()
    }

    // The probe runs only while a window is known to be running, isn't held
    // up by /usage's backoff, and a window that ends quietly needs no call.
    #[test]
    fn the_probe_never_starts_a_window() {
        let mut e = Engine::new(settings(""));
        e.set_hooks_installed(true);
        let a = PathBuf::from("/h/.claude");
        // Unknown at first: /usage.
        assert_eq!(plans(&mut e, T0), vec![ProbePlan::Usage]);
        e.on_poll_results(T0, vec![(a.clone(), Ok(reading(15)))]); // resets at T0 + 3600
                                                                   // Known window: the probe, on the working cadence after a prompt.
        let mine = |ts| HookEvent { account: Some(a.clone()), ..ev(ts, "UserPromptSubmit") };
        e.on_hook_event(&mine(T0 + 200), T0 + 200);
        assert_eq!(plans(&mut e, T0 + 200), vec![ProbePlan::Probe { usage_fallback: true, until: T0 + 3300 }]);
        // A probe miss with /usage backing off: the probe still runs, alone.
        e.on_poll_results(T0 + 200, vec![(a.clone(), no_lines())]);
        e.on_hook_event(&mine(T0 + 400), T0 + 400);
        assert_eq!(plans(&mut e, T0 + 400), vec![ProbePlan::Probe { usage_fallback: false, until: T0 + 3300 }]);
        e.on_poll_results(T0 + 400, vec![(a.clone(), Ok(reading(20)))]);
        // Inside the margin before the reset: /usage, which can't start one.
        assert_eq!(plans(&mut e, T0 + 3400), vec![ProbePlan::Usage]);
        e.on_poll_results(T0 + 3400, vec![(a.clone(), Ok(reading(20)))]);
        // At the reset, with nothing since: over, no call.
        assert_eq!(e.status(T0 + 3500).next_poll_at, Some(T0 + 3600), "the reset wakes it");
        let Some(PollPlan { reason, plans: due, .. }) = e.begin_poll(T0 + 3600) else { panic!() };
        assert_eq!(reason, PollReason::WindowEnd);
        let [ProbePlan::Known(r)] = due.as_slice() else { panic!("{due:?}") };
        assert_eq!(r.session, None);
        assert_eq!(r.week, reading(20).week, "weekly kept until its own reset");
        e.on_poll_results(T0 + 3600, vec![(a.clone(), Ok(r.clone()))]);
        assert_eq!(e.status(T0 + 3600).reading.map(|r| r.session_pct()), Some(0));
        // Now /usage keeps watch every 12 min; another account's (or an
        // unknown) prompt doesn't open the probe.
        e.on_hook_event(&ev(T0 + 3700, "UserPromptSubmit"), T0 + 3700);
        assert!(e.begin_poll(T0 + 3700).is_none());
        assert_eq!(plans(&mut e, T0 + 3600 + 720), vec![ProbePlan::Usage]);
        e.on_poll_results(T0 + 4320, vec![(a.clone(), Ok(usage_reading(0)))]);
        // A reply that ends now may answer a message from before the reset.
        for kind in ["Stop", "PreToolUse"] {
            e.on_hook_event(&HookEvent { account: Some(a.clone()), ..ev(T0 + 4400, kind) }, T0 + 4400);
            assert!(!plans(&mut e, T0 + 4400).iter().any(|p| matches!(p, ProbePlan::Probe { .. })), "{kind}");
        }
        // The user's own prompt starts a window: the probe, at once.
        e.on_hook_event(&mine(T0 + 4500), T0 + 4500);
        assert_eq!(
            plans(&mut e, T0 + 4500),
            vec![ProbePlan::Probe { usage_fallback: true, until: T0 + 4500 + 5 * 3600 - 300 }]
        );
    }

    // A probe answering (or missing) during a 429 block leaves it in place:
    // still saved for a restart and shown as a pause, on the Overview and
    // the Accounts page alike, until it runs out.
    #[test]
    fn a_probe_result_keeps_the_saved_block() {
        let mut e = Engine::new(settings(""));
        let a = PathBuf::from("/h/.claude");
        e.on_poll_results(T0, vec![(a.clone(), Err(UsageError::Throttled { retry_after_secs: Some(3600) }))]);
        let probe = |result: Result<UsageReading, UsageError>| {
            let run = if result.is_ok() { probe::ProbeRun::Answered } else { probe::ProbeRun::Missed };
            probe::Polled { result, idle: false, probe: run, idle_miss: None, at: None }
        };
        let paused = |e: &Engine, now| {
            let errors = e.status(now).errors;
            let [err] = errors.as_slice() else { panic!("{errors:?}") };
            assert!(err.message.starts_with("Usage paused by Anthropic until ") && err.retrying, "{err:?}");
        };
        e.on_poll_results(T0 + 120, vec![(a.clone(), probe(Ok(reading(5))))]);
        assert_eq!(e.blocks(T0 + 130).get(&a).map(|b| b.until), Some(T0 + 3600));
        assert_eq!(e.status(T0 + 130).paused_until, Some(T0 + 3600));
        assert_eq!(e.accounts[&a].last_error, None, "the probe's reading is fresh");
        paused(&e, T0 + 130);
        e.on_poll_results(T0 + 300, vec![(a.clone(), probe(Err(UsageError::Timeout)))]);
        assert_eq!(e.blocks(T0 + 310).get(&a).map(|b| b.until), Some(T0 + 3600));
        paused(&e, T0 + 310);
        assert!(e.blocks(T0 + 3600).is_empty(), "until it runs out");
        assert!(e.status(T0 + 3600).errors[0].message.starts_with("Claude Code took too long"));
    }

    // Only a 429 is saved as a block (and called a pause by Anthropic); a
    // timeout or odd output backs off in memory only.
    #[test]
    fn only_throttles_are_saved_as_blocks() {
        let mut e = Engine::new(settings("config_dirs = ~/.claude, ~/.w\n"));
        let (a, b) = (PathBuf::from("/h/.claude"), PathBuf::from("/h/.w"));
        poll(&mut e, T0, |d| {
            if d == a {
                Err(UsageError::Throttled { retry_after_secs: Some(900) })
            } else {
                Err(UsageError::Timeout)
            }
        });
        let blocks = e.blocks(T0 + 1);
        assert_eq!(blocks.keys().collect::<Vec<_>>(), vec![&a]);
        let errors = e.status(T0 + 1).errors;
        let msg = |d: &PathBuf| errors.iter().find(|x| &x.dir == d).unwrap().message.clone();
        assert!(msg(&a).starts_with("Usage paused by Anthropic until "));
        assert!(!msg(&b).contains("paused"), "{}", msg(&b));
    }

    // An account with no reading at all can't be shown; the other one is.
    #[test]
    fn account_without_data_is_not_shown() {
        let mut e = Engine::new(settings("config_dirs = ~/.claude, ~/.claude-work\n"));
        let (a, b) = (PathBuf::from("/h/.claude"), PathBuf::from("/h/.claude-work"));
        poll(&mut e, T0, |d| if d == a { no_lines() } else { Ok(reading(5)) });
        assert_eq!(e.status(T0).active_account, Some(b));
        assert!(!e.status(T0).logged_out);
        let _ = a;
    }

    // Logged out is about every account's latest answer, not just the ones
    // polled this time.
    #[test]
    fn logged_out_needs_every_account() {
        let mut e = Engine::new(settings("config_dirs = ~/.claude, ~/.claude-work\n"));
        let (a, b) = (PathBuf::from("/h/.claude"), PathBuf::from("/h/.claude-work"));
        e.on_poll_results(T0, vec![(a.clone(), Ok(reading(5))), (b.clone(), Ok(reading(3)))]);
        e.on_poll_results(T0 + 600, vec![(b.clone(), Err(UsageError::NotLoggedIn("x".into())))]);
        assert!(!e.status(T0 + 600).logged_out);
        let errs = e.status(T0 + 600).errors;
        assert_eq!((errs.len(), errs[0].retrying), (1, false));
        e.on_poll_results(T0 + 700, vec![(a, Err(UsageError::NotLoggedIn("x".into())))]);
        assert!(e.status(T0 + 700).logged_out);
    }

    #[test]
    fn liveliness_goes_out_with_the_data_and_when_it_changes() {
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        let w = write(&mut e, T0).unwrap();
        assert_eq!(w.payload.lv, Some(3), "every data payload carries it");
        assert!(write(&mut e, T0 + 1).is_none(), "nothing new");
        e.update_settings(settings("liveliness = 1\n"));
        let w = write(&mut e, T0 + 2).expect("a new liveliness is sent right away");
        assert_eq!((w.kind, w.payload.lv, w.payload.rp), (WriteKind::Event, Some(1), Some(1)));
        assert!(write(&mut e, T0 + 3).is_none());
        e.on_connected();
        assert_eq!(write(&mut e, T0 + 4).unwrap().payload.lv, Some(1), "resent on a reconnect");
    }

    #[test]
    fn attention_animation_goes_out_with_the_data_and_when_it_changes() {
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        assert_eq!(write(&mut e, T0).unwrap().payload.aa, Some(120), "every data payload carries it");
        assert!(write(&mut e, T0 + 1).is_none(), "nothing new");
        e.update_settings(settings("attention_anim = off\n"));
        let w = write(&mut e, T0 + 2).expect("a new setting is sent right away");
        assert_eq!((w.kind, w.payload.aa, w.payload.rp), (WriteKind::Event, Some(0), Some(1)));
        assert!(write(&mut e, T0 + 3).is_none());
        e.on_connected();
        assert_eq!(write(&mut e, T0 + 4).unwrap().payload.aa, Some(0), "resent on a reconnect");
    }

    #[test]
    fn button_actions_go_out_with_the_data_and_when_they_change() {
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        let w = write(&mut e, T0).unwrap();
        assert_eq!((w.payload.k1, w.payload.k2, w.payload.k3), (Some(1), Some(2), Some(6)), "every data payload");
        assert!(write(&mut e, T0 + 1).is_none(), "nothing new");
        e.update_settings(settings("button_secondary = enter\n"));
        let w = write(&mut e, T0 + 2).expect("a new setting is sent right away");
        assert_eq!((w.kind, w.payload.k1, w.payload.k2), (WriteKind::Event, Some(1), Some(4)));
        e.update_settings(settings("button_secondary = enter\nbutton_pwr = ctrl+shift+m\n"));
        let w = write(&mut e, T0 + 3).expect("a PWR change too");
        assert_eq!((w.kind, w.payload.k3), (WriteKind::Event, Some(0x10310)));
        assert!(write(&mut e, T0 + 4).is_none(), "nothing new");
        e.update_settings(settings("button_secondary = enter\nbutton_pwr = ctrl+shift+m hold\n"));
        assert_eq!(write(&mut e, T0 + 5).unwrap().payload.k3, Some(0x11310), "the hold switch alone is a change");
        e.on_connected();
        let w = write(&mut e, T0 + 6).unwrap();
        assert_eq!((w.payload.k2, w.payload.k3), (Some(4), Some(0x11310)), "resent on a reconnect");
    }

    #[test]
    fn pace_marker_goes_out_with_the_data_and_when_it_changes() {
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        assert_eq!(write(&mut e, T0).unwrap().payload.pm, Some(0), "every data payload carries it");
        assert!(write(&mut e, T0 + 1).is_none(), "nothing new");
        e.update_settings(settings("pace_marker = on\n"));
        let w = write(&mut e, T0 + 2).expect("a new setting is sent right away");
        assert_eq!((w.kind, w.payload.pm, w.payload.rp), (WriteKind::Event, Some(1), Some(1)));
        assert!(write(&mut e, T0 + 3).is_none());
        e.on_connected();
        assert_eq!(write(&mut e, T0 + 4).unwrap().payload.pm, Some(1), "resent on a reconnect");
    }

    #[test]
    fn reset_time_goes_out_with_the_data_and_when_it_changes() {
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        assert_eq!(write(&mut e, T0).unwrap().payload.rt, Some(0), "the countdown by default");
        assert!(write(&mut e, T0 + 1).is_none(), "nothing new");
        e.update_settings(settings("reset_time = both\n"));
        let w = write(&mut e, T0 + 2).expect("a new setting is sent right away");
        assert_eq!((w.kind, w.payload.rt, w.payload.rp), (WriteKind::Event, Some(2), Some(1)));
        assert!(write(&mut e, T0 + 3).is_none());
        e.on_connected();
        assert_eq!(write(&mut e, T0 + 4).unwrap().payload.rt, Some(2), "resent on a reconnect");
    }

    #[test]
    fn reset_time_without_the_title_clock_sends_lt() {
        let mut e = Engine::new(settings("reset_time = time\n"));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        let p = write(&mut e, T0).unwrap().payload;
        assert_eq!((p.t, p.lt, p.tf), (None, Some(T0), Some(24)), "the time for the reset lines alone");
        assert!(write(&mut e, T0 + 1).is_none(), "the time moving on is nothing new");
        // The title clock carries the time itself.
        e.update_settings(settings("reset_time = time\nclock = 12\n"));
        let p = write(&mut e, T0 + 2).unwrap().payload;
        assert_eq!((p.t, p.lt, p.tf), (Some(T0 + 2), None, Some(12)));
        // The countdown needs no time.
        e.update_settings(settings("reset_time = countdown\n"));
        let p = write(&mut e, T0 + 3).unwrap().payload;
        assert_eq!((p.t, p.lt, p.tf, p.so, p.wo), (None, None, None, None, None));
        assert!(write(&mut e, T0 + 4).is_none());
    }

    #[test]
    fn the_title_clock_going_on_or_off_goes_out_at_once_in_the_same_format() {
        // `lt` already carries `tf:24`, so only `t` itself tells the two apart.
        let mut e = Engine::new(settings("reset_time = both\n"));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        let p = write(&mut e, T0).unwrap().payload;
        assert_eq!((p.t, p.lt, p.tf), (None, Some(T0), Some(24)));
        e.update_settings(settings("reset_time = both\nclock = 24\n"));
        let p = write(&mut e, T0 + 2).expect("the title clock goes on at once").payload;
        assert_eq!((p.t, p.lt, p.tf), (Some(T0 + 2), None, Some(24)));
        e.update_settings(settings("reset_time = both\n"));
        let p = write(&mut e, T0 + 4).expect("and off at once").payload;
        assert_eq!((p.t, p.lt, p.tf), (None, Some(T0 + 4), Some(24)));
        assert!(write(&mut e, T0 + 5).is_none());
    }
    #[test]
    fn screensaver_and_tap_face_go_out_with_the_data_and_when_they_change() {
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        let p = write(&mut e, T0).unwrap().payload;
        assert_eq!((p.ss, p.pk), (Some(10), Some(1)), "10 minutes and on by default");
        e.update_settings(settings("screensaver = 2m\n"));
        let w = write(&mut e, T0 + 2).expect("a new setting is sent right away");
        assert_eq!((w.kind, w.payload.ss), (WriteKind::Event, Some(2)));
        assert!(write(&mut e, T0 + 3).is_none());
        e.update_settings(settings("screensaver = 2m\ntap_face = off\n"));
        let w = write(&mut e, T0 + 4).expect("a new setting is sent right away");
        assert_eq!((w.kind, w.payload.pk), (WriteKind::Event, Some(0)));
        e.on_connected();
        let p = write(&mut e, T0 + 5).unwrap().payload;
        assert_eq!((p.ss, p.pk), (Some(2), Some(0)), "resent on a reconnect");
    }

    #[test]
    fn display_sleep_goes_out_with_the_data_and_when_it_changes() {
        // T0 is 08:53:20 UTC, and the test host keeps UTC.
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        let p = write(&mut e, T0).unwrap().payload;
        assert_eq!((p.ds, p.qs, p.qe), (Some(0), None, None), "off by default, and no quiet hours with it");
        e.update_settings(settings("display_sleep = computer\n"));
        let w = write(&mut e, T0 + 2).expect("a new setting is sent right away");
        assert_eq!((w.kind, w.payload.ds, w.payload.qs, w.payload.qe), (WriteKind::Event, Some(2), None, None));
        e.update_settings(settings("display_sleep = quiet\n"));
        let p = write(&mut e, T0 + 4).expect("a new setting is sent right away").payload;
        assert_eq!((p.ds, p.qs, p.qe), (Some(1), Some(847), Some(1327)), "23:00 and 07:00 from 08:53");
        assert!(write(&mut e, T0 + 5).is_none(), "the countdown moving on is no news");
        e.update_settings(settings("display_sleep = quiet\nquiet_to = 08:00\n"));
        let w = write(&mut e, T0 + 6).expect("new quiet hours are sent right away");
        assert_eq!((w.kind, w.payload.qs, w.payload.qe), (WriteKind::Event, Some(847), Some(1387)));
        assert!(write(&mut e, T0 + 7).is_none());
        e.on_connected();
        let p = write(&mut e, T0 + 8).unwrap().payload;
        assert_eq!((p.ds, p.qs, p.qe), (Some(1), Some(847), Some(1387)), "resent on a reconnect");
    }

    #[test]
    fn quiet_hours_are_recounted_on_every_heartbeat() {
        let mut e = Engine::new(settings("display_sleep = quiet\n"));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        assert_eq!(write(&mut e, T0).unwrap().payload.qs, Some(847));
        let hb = write(&mut e, T0 + 60).unwrap();
        assert_eq!((hb.kind, hb.payload.qs, hb.payload.qe), (WriteKind::Heartbeat, Some(846), Some(1326)));
    }

    #[test]
    fn colors_go_out_with_the_data_and_when_they_change() {
        use crate::config::ColorToken;
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        let w = write(&mut e, T0).unwrap();
        assert_eq!(w.payload.th, Some(Palette::default()), "every data payload carries it");
        assert!(write(&mut e, T0 + 1).is_none(), "nothing new");
        e.update_settings(settings("theme = custom\ncolor_accent = 647d99\n"));
        let w = write(&mut e, T0 + 2).expect("a new colour is sent right away");
        assert_eq!((w.kind, w.payload.rp), (WriteKind::Event, Some(1)));
        assert_eq!(w.payload.th.unwrap().get(ColorToken::Accent), 0x647d99);
        assert!(write(&mut e, T0 + 3).is_none());
        // Fable's colour rides beside th, and a change to it alone goes out too.
        e.update_settings(settings("theme = custom\ncolor_accent = 647d99\ncolor_fable = 112233\n"));
        let w = write(&mut e, T0 + 3).expect("a new Fable colour is sent right away");
        assert_eq!(w.payload.fc, Some(crate::config::Rgb(0x112233)));
        assert!(w.payload.to_json().contains(r#""fc":"112233""#));
        assert!(write(&mut e, T0 + 3).is_none());
        e.on_connected();
        let resent = write(&mut e, T0 + 4).unwrap().payload.th.unwrap();
        assert_eq!(resent.get(ColorToken::Accent), 0x647d99, "resent on a reconnect");
    }

    #[test]
    fn the_system_theme_follows_the_os_at_once() {
        use crate::themes;
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        assert_eq!(write(&mut e, T0).unwrap().payload.th, Some(themes::default_preset().colors), "dark until told");
        e.set_appearance(Appearance::Dark);
        assert!(write(&mut e, T0 + 1).is_none(), "no change, nothing new");
        e.set_appearance(Appearance::Light);
        let w = write(&mut e, T0 + 2).expect("the OS went light: sent right away");
        assert_eq!((w.kind, w.payload.rp, w.payload.th), (WriteKind::Event, Some(1), Some(themes::light().colors)));
        assert!(write(&mut e, T0 + 3).is_none());
        e.set_appearance(Appearance::Dark);
        assert_eq!(write(&mut e, T0 + 4).expect("and back").payload.th, Some(themes::default_preset().colors));

        // A chosen preset doesn't follow the OS.
        e.update_settings(settings("theme = dracula\n"));
        let dracula = themes::find("dracula").unwrap().colors;
        let w = write(&mut e, T0 + 5).unwrap();
        assert_eq!((w.payload.th, w.payload.fc), (Some(dracula), Some(crate::config::Rgb(0xbd93f9))));
        e.set_appearance(Appearance::Light);
        assert!(write(&mut e, T0 + 6).is_none(), "Dracula stays");

        // Solarized follows it too, between its own Dark and Light.
        e.update_settings(settings("theme = solarized\n"));
        let w = write(&mut e, T0 + 7).expect("the theme changed");
        assert_eq!(w.payload.th, Some(themes::find("solarized_light").unwrap().colors));
        e.set_appearance(Appearance::Dark);
        let w = write(&mut e, T0 + 8).expect("the OS went dark: sent right away");
        assert_eq!((w.kind, w.payload.th), (WriteKind::Event, Some(themes::find("solarized_dark").unwrap().colors)));
        assert!(write(&mut e, T0 + 9).is_none());
    }

    #[test]
    fn clock_fields_included() {
        let mut e = Engine::new(settings("clock = 12\n"));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        let w = e.next_write(T0, HostClock { utc_offset_secs: -3600, prefers_12h: false }).unwrap();
        assert_eq!((w.payload.t, w.payload.tf), (Some(T0 - 3600), Some(12)));
    }

    #[test]
    fn clock_goes_out_when_it_changes() {
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        assert_eq!(write(&mut e, T0).unwrap().payload.tf, None, "off by default");
        assert!(write(&mut e, T0 + 1).is_none(), "nothing new");
        e.update_settings(settings("clock = 24\n"));
        let w = write(&mut e, T0 + 2).expect("a new clock mode is sent right away");
        assert_eq!((w.kind, w.payload.tf, w.payload.rp), (WriteKind::Event, Some(24), Some(1)));
        assert!(w.payload.t.is_some());
        assert!(write(&mut e, T0 + 3).is_none(), "the ticking time alone doesn't resend");
        e.update_settings(settings("clock = 12\n"));
        assert_eq!(write(&mut e, T0 + 4).expect("12h ↔ 24h too").payload.tf, Some(12));
        e.update_settings(settings("clock = off\n"));
        let w = write(&mut e, T0 + 5).expect("turning it off too");
        assert_eq!((w.payload.t, w.payload.tf), (None, None));
        assert!(write(&mut e, T0 + 6).is_none());
        e.update_settings(settings("clock = 12\n"));
        assert!(write(&mut e, T0 + 7).is_some());
        e.on_connected();
        assert_eq!(write(&mut e, T0 + 8).unwrap().payload.tf, Some(12), "resent on a reconnect");
        // Stale: the change waits for the next good poll, like the others.
        let dir = PathBuf::from("/h/.claude");
        for i in 1..=3 {
            e.on_poll_results(T0 + 8 + i, vec![(dir.clone(), Err(UsageError::Timeout))]);
        }
        e.update_settings(settings("clock = 24\n"));
        assert!(write(&mut e, T0 + 20).is_none(), "no event write while stale");
        e.on_poll_results(T0 + 30, vec![(dir.clone(), Ok(reading(15)))]);
        let w = write(&mut e, T0 + 30).unwrap();
        assert_eq!((w.kind, w.payload.tf), (WriteKind::Poll, Some(24)));
        // A no-data write carries no clock and doesn't count as sending one.
        e.on_poll_results(T0 + 40, vec![(dir, Err(UsageError::NotLoggedIn("x".into())))]);
        assert_eq!(write(&mut e, T0 + 40).unwrap().kind, WriteKind::NoData);
        assert_eq!(e.sent_tf, Some(24));
    }

    fn codex(pct: u32) -> UsageReading {
        UsageReading {
            week: Some(Window { pct, resets_at: Some(utc(T0 + 5 * 86_400)) }),
            session_limit: crate::usage::SessionLimit::Absent,
            provider: Provider::Codex,
            resets: Some(crate::usage::ResetCredits { held: 2, expiries: vec![] }),
            ..Default::default()
        }
    }

    fn codex_ok(pct: u32) -> probe::Polled {
        Ok::<_, UsageError>(codex(pct)).into()
    }

    // What `keep_awake = claude` goes by: hook events, a running turn, and
    // a Claude account's usage rising on a real poll. A replay, a failed
    // poll, a reset and Codex usage are no sign of Claude working.
    #[test]
    fn signs_of_claude_working() {
        let mut e = Engine::new(settings("codex_dirs = ~/.codex\n"));
        let (claude, cx) = (PathBuf::from("/h/.claude"), PathBuf::from("/h/.codex"));
        let work = |e: &Engine, now| e.status(now).claude_work_at;
        assert_eq!(work(&e, T0), None, "nothing seen yet");

        // Without hooks: usage is the only sign. A first reading has nothing
        // to compare with.
        e.on_poll_results(T0, vec![(claude.clone(), Ok(reading(10)))]);
        assert_eq!(work(&e, T0), None);
        e.on_poll_results(T0 + 300, vec![(claude.clone(), Ok(reading(10)))]);
        assert_eq!(work(&e, T0 + 300), None, "the same number is no work");
        e.on_poll_results(T0 + 600, vec![(claude.clone(), Ok(reading(12)))]);
        assert_eq!(work(&e, T0 + 600), Some(T0 + 600), "a rise on a real poll");
        // A failed poll, and the heartbeat replays between polls.
        e.on_poll_results(T0 + 900, vec![(claude.clone(), Err(UsageError::Timeout))]);
        assert_eq!(write(&mut e, T0 + 960).unwrap().payload.rp, Some(1));
        assert_eq!(work(&e, T0 + 960), Some(T0 + 600), "neither moves it");
        // A reset is a drop; usage after it is a rise again.
        e.on_poll_results(T0 + 1200, vec![(claude.clone(), Ok(reading(0)))]);
        assert_eq!(work(&e, T0 + 1200), Some(T0 + 600));
        e.on_poll_results(T0 + 1500, vec![(claude.clone(), Ok(reading(1)))]);
        assert_eq!(work(&e, T0 + 1500), Some(T0 + 1500));
        // Codex usage isn't Claude's.
        e.on_codex_results(T0 + 1600, vec![(cx.clone(), codex_ok(30))]);
        e.on_codex_results(T0 + 2200, vec![(cx, codex_ok(40))]);
        assert_eq!(work(&e, T0 + 2200), Some(T0 + 1500));

        // With hooks: a prompt, then tools, then a Stop. A running turn is
        // work as of now, so the value moves for as long as it runs.
        e.on_hook_event(&ev(T0 + 3000, "UserPromptSubmit"), T0 + 3000);
        assert_eq!(work(&e, T0 + 3001), Some(T0 + 3001), "a turn is running");
        e.on_hook_event(&ev(T0 + 3100, "PostToolUse"), T0 + 3100);
        assert_eq!(work(&e, T0 + 3400), Some(T0 + 3400), "a long tool call is still a running turn");
        let quiet = T0 + 3100 + crate::events::BACK_AFTER_SECS;
        assert_eq!(work(&e, quiet), Some(T0 + 3100), "until the engine's own rule says it isn't");
        e.on_hook_event(&ev(T0 + 3500, "Stop"), T0 + 3500);
        assert_eq!(work(&e, T0 + 3600), Some(T0 + 3100), "stopped: the last prompt or tool event stands");
    }

    // The probe's own messages are usage too: a point of a rise for each
    // probe sent since the last reading may be theirs, so an idle account's
    // meter ticking over on probes alone isn't taken for work, however long
    // it goes on. A meter that now measures something else is no rise
    // either.
    #[test]
    fn a_rise_the_probes_explain_is_no_sign_of_work() {
        use crate::usage::SessionLimit;
        let a = PathBuf::from("/h/.claude");
        let probed = |result: Result<UsageReading, UsageError>| {
            let run = if result.is_ok() { probe::ProbeRun::Answered } else { probe::ProbeRun::Missed };
            probe::Polled { result, idle: false, probe: run, idle_miss: None, at: None }
        };
        let work = |e: &Engine, now| e.status(now).claude_work_at;
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(a.clone(), Ok(reading(10)))]);
        // Idle for the whole 5-hour window, probed every 5 minutes, and
        // every probe ticks the meter over: 60 points, and no work.
        for i in 1..=60 {
            let now = T0 + 300 * i64::from(i);
            e.on_poll_results(now, vec![(a.clone(), probed(Ok(reading(10 + i))))]);
            assert_eq!(work(&e, now), None, "after {i} probes");
        }
        // Two points between two probes is more than one probe's.
        e.on_poll_results(T0 + 20_000, vec![(a.clone(), probed(Ok(reading(72))))]);
        assert_eq!(work(&e, T0 + 20_000), Some(T0 + 20_000));
        // A probe that missed sent its message too: with the next one that
        // is two points allowed, and a third is work.
        e.on_poll_results(T0 + 20_300, vec![(a.clone(), probed(Err(UsageError::Timeout)))]);
        e.on_poll_results(T0 + 20_600, vec![(a.clone(), probed(Ok(reading(74))))]);
        assert_eq!(work(&e, T0 + 20_600), Some(T0 + 20_000));
        e.on_poll_results(T0 + 20_900, vec![(a.clone(), probed(Err(UsageError::Timeout)))]);
        e.on_poll_results(T0 + 21_200, vec![(a.clone(), probed(Ok(reading(77))))]);
        assert_eq!(work(&e, T0 + 21_200), Some(T0 + 21_200));
        // With no probe in between (the idle source answered), one point
        // is work.
        e.on_poll_results(T0 + 21_500, vec![(a.clone(), Ok(reading(78)))]);
        assert_eq!(work(&e, T0 + 21_500), Some(T0 + 21_500));

        // A meter that now measures the week (the account turned out to
        // have no 5-hour limit): the session's 0 → the week's 48 is no rise,
        // 48 → 49 is.
        let week = |pct| UsageReading { week: Some(Window { pct, resets_at: None }), ..Default::default() };
        let ultra = |pct| UsageReading { session_limit: SessionLimit::Absent, ..week(pct) };
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(a.clone(), Ok(week(48)))]);
        e.on_poll_results(T0 + 300, vec![(a.clone(), Ok(ultra(48)))]);
        assert_eq!(work(&e, T0 + 300), None);
        e.on_poll_results(T0 + 600, vec![(a.clone(), Ok(ultra(49)))]);
        assert_eq!(work(&e, T0 + 600), Some(T0 + 600));
    }

    // A Codex account polls on its own track (never in the Claude plan),
    // is shown once its own meter rises (Claude comes first before that,
    // whatever the %), and goes out with `pv`.
    #[test]
    fn codex_account_joins_the_selector() {
        let mut e = Engine::new(settings("codex_dirs = ~/.codex\n"));
        let (claude, cx) = (PathBuf::from("/h/.claude"), PathBuf::from("/h/.codex"));
        assert_eq!(e.begin_poll(T0).unwrap().accounts, vec![claude.clone()], "Claude's plan is Claude's");
        assert_eq!(e.begin_codex_poll(T0), Some(vec![cx.clone()]));
        assert!(e.status(T0).polling, "show progress while waiting for the first reading");
        e.on_poll_results(T0, vec![(claude.clone(), Ok(reading(10)))]);
        e.on_codex_results(T0 + 1, vec![(cx.clone(), codex_ok(30))]);
        assert_eq!(e.status(T0 + 1).active_account, Some(claude.clone()), "Claude until Codex rises");
        assert_eq!(write(&mut e, T0 + 1).unwrap().payload.pv, None);
        // Not shown: every 10 minutes.
        assert_eq!(e.begin_codex_poll(T0 + 300), None);
        assert_eq!(e.begin_codex_poll(T0 + 601), Some(vec![cx.clone()]));
        assert!(e.status(T0 + 601).polling, "a background Codex check counts even with Claude shown");
        e.on_codex_results(T0 + 602, vec![(cx.clone(), codex_ok(31))]);
        assert!(!e.status(T0 + 602).polling);
        assert_eq!(e.status(T0 + 602).active_account, Some(cx.clone()), "Codex rose");
        let w = write(&mut e, T0 + 602).unwrap();
        assert_eq!(w.kind, WriteKind::Poll);
        assert_eq!(
            (w.payload.acct.as_deref(), w.payload.pv.as_deref(), w.payload.w),
            (Some("week"), Some("codex"), Some(31))
        );
        assert_eq!((w.payload.wf, w.payload.fc), (None, None), "Fable is Claude's: no strip, no colour");
        assert!(w.payload.th.is_some(), "the palette still goes");
        // Claude's meter moves: back to Claude, and no `pv`; the Fable
        // colour rides with Claude's numbers again.
        e.on_poll_results(T0 + 700, vec![(claude.clone(), Ok(reading(12)))]);
        assert_eq!(e.status(T0 + 700).active_account, Some(claude.clone()));
        let w = write(&mut e, T0 + 700).unwrap();
        assert_eq!(w.payload.pv, None);
        assert!(w.payload.fc.is_some());
        // Codex moves: Codex again; shown, it polls every 5 minutes, and a
        // refresh waits out the 2-minute gap.
        assert_eq!(e.begin_codex_poll(T0 + 1202), Some(vec![cx.clone()]));
        e.on_codex_results(T0 + 1202, vec![(cx.clone(), codex_ok(32))]);
        assert_eq!(e.status(T0 + 1202).active_account, Some(cx.clone()));
        assert_eq!(e.begin_codex_poll(T0 + 1202 + 299), None);
        e.request_device_refresh(T0 + 1250);
        assert_eq!(e.begin_codex_poll(T0 + 1300), None, "the gap");
        assert_eq!(e.begin_codex_poll(T0 + 1322), Some(vec![cx]));
    }

    // Two Claude accounts: `~/.claude` and `~/b`.
    const TWO: &str = "config_dirs = ~/.claude, ~/b\n";

    fn two() -> (PathBuf, PathBuf) {
        (PathBuf::from("/h/.claude"), PathBuf::from("/h/b"))
    }

    // An account picked for the device stays on it whatever
    // the other accounts' meters do. The switch goes out at once as a
    // replay (numbers read earlier aren't a new reading), and going back to
    // automatic picks up from the latest rise.
    #[test]
    fn a_chosen_account_holds_the_device() {
        let auto = "codex_dirs = ~/.codex\n";
        let chosen = "codex_dirs = ~/.codex\ndevice_account = ~/.claude\n";
        let mut e = Engine::new(settings(auto));
        let (claude, cx) = (PathBuf::from("/h/.claude"), PathBuf::from("/h/.codex"));
        e.on_poll_results(T0, vec![(claude.clone(), Ok(reading(10)))]);
        e.on_codex_results(T0, vec![(cx.clone(), codex_ok(30))]);
        e.on_codex_results(T0 + 600, vec![(cx.clone(), codex_ok(31))]);
        assert_eq!(e.status(T0 + 600).active_account, Some(cx.clone()), "Codex rose");
        write(&mut e, T0 + 600).unwrap();

        e.update_settings(settings(chosen));
        assert_eq!(e.status(T0 + 601).active_account, Some(claude.clone()));
        let w = write(&mut e, T0 + 601).unwrap();
        assert_eq!(
            (w.kind, w.payload.rp, w.payload.pv.as_deref(), w.payload.s),
            (WriteKind::Event, Some(1), None, Some(10)),
            "Claude's last numbers, as a replay"
        );
        assert_eq!(
            (w.payload.an.as_deref(), w.payload.al),
            (Some("/h/.claude"), None),
            "named (chosen, so no \"Auto:\"), so the board shows and tells it apart"
        );
        assert!(write(&mut e, T0 + 602).is_none(), "once");

        // Codex keeps rising: Claude stays, and only Claude's own poll is
        // a real one.
        e.on_codex_results(T0 + 1200, vec![(cx.clone(), codex_ok(35))]);
        assert_eq!(e.status(T0 + 1200).active_account, Some(claude.clone()));
        let w = write(&mut e, T0 + 1200).unwrap();
        assert_eq!((w.kind, w.payload.pv), (WriteKind::Heartbeat, None));
        e.on_poll_results(T0 + 1300, vec![(claude.clone(), Ok(reading(10)))]);
        assert_eq!(write(&mut e, T0 + 1300).unwrap().kind, WriteKind::Poll);

        e.update_settings(settings(auto));
        assert_eq!(e.status(T0 + 1301).active_account, Some(cx.clone()), "Codex rose last");
        let w = write(&mut e, T0 + 1301).unwrap();
        assert_eq!((w.kind, w.payload.rp, w.payload.pv.as_deref()), (WriteKind::Event, Some(1), Some("codex")));
        assert_eq!((w.payload.an.as_deref(), w.payload.al), (Some("/h/.codex"), Some(1)), "the most recent one");
    }

    // A chosen account that can't be read (not yet, signed out, failing,
    // not listed) leaves the automatic choice on the device, and takes the
    // device back once it reads. A miss or two isn't enough: every move
    // between accounts is a jump in the device's rate math.
    #[test]
    fn a_chosen_account_that_cant_be_read_falls_back() {
        let (claude, cx) = (PathBuf::from("/h/.claude"), PathBuf::from("/h/.codex"));
        let mut e = Engine::new(settings("codex_dirs = ~/.codex\ndevice_account = ~/.codex\n"));
        e.on_poll_results(T0, vec![(claude.clone(), Ok(reading(10)))]);
        assert_eq!(e.status(T0).active_account, Some(claude.clone()), "Codex not read yet");
        assert_eq!(write(&mut e, T0).unwrap().kind, WriteKind::Poll);
        e.on_codex_results(T0 + 5, vec![(cx.clone(), codex_ok(30))]);
        assert_eq!(e.status(T0 + 5).active_account, Some(cx.clone()), "its first reading takes the device");
        let w = write(&mut e, T0 + 5).unwrap();
        assert_eq!((w.kind, w.payload.pv.as_deref()), (WriteKind::Poll, Some("codex")));
        // A dead Codex sign-in drops its reading: Claude's numbers, right
        // away and as a replay.
        e.on_codex_results(T0 + 300, vec![(cx.clone(), Err::<UsageReading, _>(UsageError::TokenExpired).into())]);
        assert_eq!(e.status(T0 + 300).active_account, Some(claude.clone()));
        let w = write(&mut e, T0 + 300).unwrap();
        assert_eq!((w.kind, w.payload.rp, w.payload.pv), (WriteKind::Event, Some(1), None));

        // A Claude account keeps its last reading when it misses: it holds
        // the device through two misses and hands it over at the third.
        // `~/b/` is the listed `~/b`.
        let (a, b) = two();
        let mut e = Engine::new(settings(&format!("{TWO}device_account = ~/b/\n")));
        e.on_poll_results(T0, vec![(a.clone(), Ok(reading(10))), (b.clone(), Ok(reading(5)))]);
        assert_eq!(e.status(T0).active_account, Some(b.clone()));
        write(&mut e, T0).unwrap();
        for t in [T0 + 200, T0 + 320] {
            e.on_poll_results(t, vec![(b.clone(), Err(UsageError::NotLoggedIn("x".into())))]);
            assert_eq!(e.status(t).active_account, Some(b.clone()));
        }
        e.on_poll_results(T0 + 440, vec![(b.clone(), Err(UsageError::NotLoggedIn("x".into())))]);
        assert_eq!(e.status(T0 + 440).active_account, Some(a.clone()));
        let w = write(&mut e, T0 + 440).unwrap();
        assert_eq!((w.kind, w.payload.rp, w.payload.s), (WriteKind::Event, Some(1), Some(10)));
        e.on_poll_results(T0 + 600, vec![(b.clone(), Ok(reading(6)))]);
        assert_eq!(e.status(T0 + 600).active_account, Some(b));
        assert_eq!(write(&mut e, T0 + 600).unwrap().kind, WriteKind::Poll);

        // A folder that isn't an account is ignored.
        let mut e = Engine::new(settings("device_account = ~/elsewhere\n"));
        e.on_poll_results(T0, vec![(claude.clone(), Ok(reading(10)))]);
        assert_eq!(e.status(T0).active_account, Some(claude));
    }

    // A chosen account that has missed three polls leaves the automatic
    // one on the device (and in the app) until it reads again. Stale by
    // age with a single miss, it stays: the app shows it stale, as the
    // device does.
    #[test]
    fn a_stale_chosen_account_waits_for_its_reading() {
        let (a, b) = two();
        let mut e = Engine::new(settings(TWO));
        e.on_poll_results(T0, vec![(a.clone(), Ok(reading(10))), (b.clone(), Ok(reading(5)))]);
        write(&mut e, T0).unwrap();
        for i in 1..=3 {
            e.on_poll_results(T0 + i, vec![(b.clone(), Err(UsageError::Timeout))]);
        }
        e.update_settings(settings(&format!("{TWO}device_account = ~/b\n")));
        assert_eq!(e.status(T0 + 10).active_account, Some(a.clone()));
        assert!(write(&mut e, T0 + 10).is_none(), "no switch");
        e.on_poll_results(T0 + 200, vec![(b.clone(), Ok(reading(5)))]);
        assert_eq!(e.status(T0 + 200).active_account, Some(b.clone()));
        assert_eq!(write(&mut e, T0 + 200).unwrap().kind, WriteKind::Poll);

        e.on_poll_results(T0 + 500, vec![(b.clone(), Err(UsageError::Timeout))]);
        let late = T0 + 200 + crate::usage::STALE_AFTER_SECS + 1;
        assert!(write(&mut e, late).is_none(), "stale: nothing goes out");
        assert_eq!((e.status(late).active_account, e.stale(late)), (Some(b.clone()), true));
        for i in 1..=2 {
            e.on_poll_results(late + i, vec![(b.clone(), Err(UsageError::Timeout))]);
        }
        assert_eq!(e.status(late + 2).active_account, Some(a));
        let w = write(&mut e, late + 3).unwrap();
        assert_eq!((w.kind, w.payload.rp, w.payload.s), (WriteKind::Event, Some(1), Some(10)));
    }

    // A switch to an account that's stale (here: back to automatic) still
    // goes out, once, so the device shows the account the app does; then
    // nothing, and the device goes stale on its own.
    #[test]
    fn a_switch_to_a_stale_account_goes_out_once() {
        let (a, b) = two();
        let mut e = Engine::new(settings(&format!("{TWO}device_account = ~/b\n")));
        e.on_poll_results(T0, vec![(a.clone(), Ok(reading(10))), (b.clone(), Ok(reading(5)))]);
        assert_eq!(write(&mut e, T0).unwrap().payload.s, Some(5));
        for i in 1..=3 {
            e.on_poll_results(T0 + i, vec![(a.clone(), Err(UsageError::Timeout))]);
        }
        e.update_settings(settings(TWO));
        assert_eq!(e.status(T0 + 10).active_account, Some(a));
        assert!(e.stale(T0 + 10));
        let w = write(&mut e, T0 + 10).unwrap();
        assert_eq!((w.kind, w.payload.rp, w.payload.s), (WriteKind::Event, Some(1), Some(10)));
        assert!(write(&mut e, T0 + 100).is_none());
    }

    // Removing the shown account moves the device to another one at once,
    // not at the next poll; a poll that was running then doesn't bring the
    // removed account back.
    #[test]
    fn removing_the_shown_account_switches_at_once() {
        let (a, b) = two();
        let mut e = Engine::new(settings(TWO));
        e.on_poll_results(T0, vec![(a.clone(), Ok(reading(10))), (b.clone(), Ok(reading(5)))]);
        write(&mut e, T0).unwrap();
        assert_eq!(e.status(T0).active_account, Some(a.clone()));
        e.update_settings(settings("config_dirs = ~/b\n"));
        assert_eq!(e.status(T0 + 1).active_account, Some(b.clone()));
        let w = write(&mut e, T0 + 1).unwrap();
        assert_eq!((w.kind, w.payload.rp, w.payload.s), (WriteKind::Event, Some(1), Some(5)));
        e.on_poll_results(T0 + 5, vec![(a.clone(), Ok(reading(31))), (b.clone(), Ok(reading(5)))]);
        assert_eq!(e.status(T0 + 5).active_account, Some(b.clone()));

        // The selector's pick removed while another account was chosen,
        // then automatic again: the remaining account, not the removed one.
        let mut e = Engine::new(settings(TWO));
        e.on_poll_results(T0, vec![(a.clone(), Ok(reading(10))), (b.clone(), Ok(reading(5)))]);
        e.update_settings(settings(&format!("{TWO}device_account = ~/b\n")));
        e.update_settings(settings("config_dirs = ~/b\ndevice_account = ~/b\n"));
        e.update_settings(settings("config_dirs = ~/b\n"));
        assert_eq!(e.status(T0 + 2).active_account, Some(b));
    }

    // A switch never sends numbers read before it as a poll: not a poll
    // still waiting for its write, nor a reconnect's resend of an account
    // the device hasn't had as a poll.
    #[test]
    fn a_switch_never_goes_out_as_a_poll() {
        let (a, b) = two();
        let chosen = format!("{TWO}device_account = ~/b\n");
        let mut e = Engine::new(settings(TWO));
        e.on_poll_results(T0, vec![(a.clone(), Ok(reading(10))), (b.clone(), Ok(reading(5)))]);
        // `a`'s poll write fails (it isn't marked written), then `b` is chosen.
        assert_eq!(e.next_write(T0, HostClock::default()).unwrap().kind, WriteKind::Poll);
        e.update_settings(settings(&chosen));
        let w = write(&mut e, T0 + 1).unwrap();
        assert_eq!((w.kind, w.payload.rp, w.payload.s), (WriteKind::Event, Some(1), Some(5)));
        // Chosen while the board is away: the reconnect sends a replay.
        e.update_settings(settings(TWO));
        assert_eq!(write(&mut e, T0 + 2).unwrap().payload.s, Some(10));
        e.update_settings(settings(&chosen));
        e.on_connected();
        let w = write(&mut e, T0 + 4).unwrap();
        assert_eq!((w.kind, w.payload.rp, w.payload.s), (WriteKind::Event, Some(1), Some(5)));

        // After the switch's replay, a reconnect before the chosen
        // account's next poll replays again; once it has polled, a
        // reconnect resends it as a poll.
        let mut e = Engine::new(settings(TWO));
        e.on_poll_results(T0, vec![(a.clone(), Ok(reading(10))), (b.clone(), Ok(reading(5)))]);
        assert_eq!(write(&mut e, T0).unwrap().kind, WriteKind::Poll);
        e.update_settings(settings(&chosen));
        assert_eq!(write(&mut e, T0 + 1).unwrap().kind, WriteKind::Event);
        e.on_connected();
        let w = write(&mut e, T0 + 2).unwrap();
        assert_eq!((w.kind, w.payload.rp, w.payload.s), (WriteKind::Event, Some(1), Some(5)));
        e.on_poll_results(T0 + 200, vec![(b.clone(), Ok(reading(6)))]);
        assert_eq!(write(&mut e, T0 + 200).unwrap().kind, WriteKind::Poll);
        e.on_connected();
        assert_eq!(write(&mut e, T0 + 201).unwrap().kind, WriteKind::Poll);
    }

    // With one account nothing is named, so a chosen account going stale
    // sends nothing: the device shows stale as ever.
    #[test]
    fn one_account_going_stale_sends_nothing() {
        let claude = PathBuf::from("/h/.claude");
        let mut e = Engine::new(settings("device_account = ~/.claude\n"));
        e.on_poll_results(T0, vec![(claude.clone(), Ok(reading(10)))]);
        let w = write(&mut e, T0).unwrap();
        assert_eq!((w.payload.an, w.payload.al), (None, None), "one account: no name");
        for i in 1..=3 {
            e.on_poll_results(T0 + i, vec![(claude.clone(), Err(UsageError::Timeout))]);
        }
        assert!(e.stale(T0 + 10));
        assert!(write(&mut e, T0 + 10).is_none());
        assert_eq!(e.next_device_account(T0), None, "the button does nothing");
    }

    // Choosing the account the selector already shows changes only `al`:
    // that goes out at once as a replay, so the device names it, and so
    // does going back. Not while the numbers are stale: any ok write would
    // keep the device from showing them stale.
    #[test]
    fn a_change_of_mode_alone_goes_out_at_once() {
        let (claude, cx) = (PathBuf::from("/h/.claude"), PathBuf::from("/h/.codex"));
        let auto = "codex_dirs = ~/.codex\n";
        let mut e = Engine::new(settings(auto));
        e.on_poll_results(T0, vec![(claude.clone(), Ok(reading(10)))]);
        e.on_codex_results(T0, vec![(cx, codex_ok(30))]);
        let w = write(&mut e, T0).unwrap();
        assert_eq!((w.payload.an.as_deref(), w.payload.al), (Some("/h/.claude"), Some(1)));
        e.update_settings(settings("codex_dirs = ~/.codex\ndevice_account = ~/.claude\n"));
        let w = write(&mut e, T0 + 1).expect("a write at once");
        assert_eq!(
            (w.kind, w.payload.rp, w.payload.an.as_deref(), w.payload.al),
            (WriteKind::Event, Some(1), Some("/h/.claude"), None)
        );
        assert!(write(&mut e, T0 + 2).is_none(), "once");
        e.update_settings(settings(auto));
        let w = write(&mut e, T0 + 3).expect("and back");
        assert_eq!((w.payload.an.as_deref(), w.payload.al), (Some("/h/.claude"), Some(1)));
        // A chosen account that stops reading hands over to the selector's
        // pick: the same account, now "Auto:", and stale by then, so the
        // device is left to show it stale. It reads again as the chosen one.
        e.update_settings(settings("codex_dirs = ~/.codex\ndevice_account = ~/.claude\n"));
        write(&mut e, T0 + 4).unwrap();
        for i in 1..=3 {
            e.on_poll_results(T0 + 4 + i, vec![(claude.clone(), Err(UsageError::Timeout))]);
        }
        assert!(e.stale(T0 + 10));
        assert!(write(&mut e, T0 + 10).is_none(), "nothing while stale");
        e.on_poll_results(T0 + 200, vec![(claude.clone(), Ok(reading(12)))]);
        let w = write(&mut e, T0 + 200).unwrap();
        assert_eq!((w.kind, w.payload.al), (WriteKind::Poll, None));
        assert!(write(&mut e, T0 + 201).is_none(), "and nothing more");
    }

    // The same while the numbers are stale by age (a miss, then 20 minutes
    // with no answer: the account still reads), from a choice in the app:
    // nothing goes out until the next poll, which carries the new `al`.
    #[test]
    fn a_change_of_mode_alone_waits_while_stale() {
        let (claude, cx) = (PathBuf::from("/h/.claude"), PathBuf::from("/h/.codex"));
        let mut e = Engine::new(settings("codex_dirs = ~/.codex\n"));
        e.on_poll_results(T0, vec![(claude.clone(), Ok(reading(10)))]);
        e.on_codex_results(T0, vec![(cx.clone(), codex_ok(30))]);
        assert_eq!(write(&mut e, T0).unwrap().payload.al, Some(1));
        assert_eq!(e.next_device_account(T0), Some(Some(claude.clone())), "live: dropping \"Auto:\" counts");
        e.on_poll_results(T0 + 60, vec![(claude.clone(), Err(UsageError::Timeout))]);
        let late = T0 + crate::usage::STALE_AFTER_SECS + 1;
        assert!(e.stale(late));
        // The board's button, now: `al` alone wouldn't reach the device, so
        // a press goes on to the other account.
        assert_eq!(e.next_device_account(late), Some(Some(cx.clone())), "stale: another account");
        e.update_settings(settings("codex_dirs = ~/.codex\ndevice_account = ~/.claude\n"));
        assert_eq!(e.status(late).active_account, Some(claude.clone()), "still readable, so chosen");
        assert!(write(&mut e, late).is_none(), "nothing while stale");
        e.on_poll_results(late + 10, vec![(claude, Ok(reading(11)))]);
        let w = write(&mut e, late + 10).unwrap();
        assert_eq!((w.kind, w.payload.an.as_deref(), w.payload.al), (WriteKind::Poll, Some("/h/.claude"), None));
    }

    // The board's "Next account" button: the most recent account, then
    // each account, round again. Choosing the account the most recent one
    // shows still counts (the board drops "Auto:"); an account that can't be
    // read is passed over. With nothing else to show it does nothing.
    #[test]
    fn next_account_cycles_through_every_choice() {
        let (claude, cx) = (PathBuf::from("/h/.claude"), PathBuf::from("/h/.codex"));
        let auto = "codex_dirs = ~/.codex\n";
        let mut e = Engine::new(settings(auto));
        e.on_poll_results(T0, vec![(claude.clone(), Ok(reading(10)))]);
        e.on_codex_results(T0, vec![(cx.clone(), codex_ok(30))]);
        assert_eq!(e.status(T0).active_account, Some(claude.clone()), "Claude first, Codex hasn't risen");
        assert_eq!(e.next_device_account(T0), Some(Some(claude.clone())), "Auto: ~/.claude -> ~/.claude");
        e.update_settings(settings("codex_dirs = ~/.codex\ndevice_account = ~/.claude\n"));
        assert_eq!(e.next_device_account(T0), Some(Some(cx.clone())));
        e.update_settings(settings("codex_dirs = ~/.codex\ndevice_account = ~/.codex\n"));
        assert_eq!(e.next_device_account(T0), Some(None), "round to the most recent account");
        // Codex signed out: Auto and ~/.claude alternate.
        e.update_settings(settings("codex_dirs = ~/.codex\ndevice_account = ~/.claude\n"));
        e.on_codex_results(T0 + 300, vec![(cx, Err::<UsageReading, _>(UsageError::TokenExpired).into())]);
        assert_eq!(e.next_device_account(T0), Some(None), "~/.codex passed over");
        // ~/.claude can't be read either: nothing else to show.
        for i in 1..=3 {
            e.on_poll_results(T0 + 300 + i, vec![(claude.clone(), Err(UsageError::Timeout))]);
        }
        e.update_settings(settings(auto));
        assert_eq!(e.next_device_account(T0), None);
        // One account: nothing to choose.
        let mut e = Engine::new(settings(""));
        e.on_poll_results(T0, vec![(claude, Ok(reading(10)))]);
        assert_eq!(e.next_device_account(T0), None);
    }

    // Another Claude account's numbers start the mood over, as on the
    // device a meter that measures something else does: a jump between
    // accounts isn't usage.
    #[test]
    fn another_claude_account_starts_the_mood_over() {
        let (a, b) = two();
        let mut e = Engine::new(settings(TWO));
        e.on_poll_results(T0, vec![(a.clone(), Ok(reading(5))), (b.clone(), Ok(reading(62)))]);
        e.on_poll_results(T0 + 300, vec![(a.clone(), Ok(reading(8)))]);
        assert_eq!(e.status(T0 + 300).active_account, Some(a), "a rose");
        e.update_settings(settings(&format!("{TWO}device_account = ~/b\n")));
        write(&mut e, T0 + 301).unwrap();
        e.on_poll_results(T0 + 600, vec![(b.clone(), Ok(reading(62)))]);
        assert_eq!(e.status(T0 + 600).active_account, Some(b));
        assert_eq!(e.status(T0 + 600).mood, Some(Mood::Idle), "not 8 % to 62 % in five minutes");
    }

    // With no account chosen, fresh numbers still go out as a poll: after
    // a "no data" stretch (the device then shows no account's numbers), and
    // for an automatic switch made while the board was away.
    #[test]
    fn fresh_numbers_after_no_data_or_a_reconnect_are_a_poll() {
        let (claude, cx) = (PathBuf::from("/h/.claude"), PathBuf::from("/h/.codex"));
        let mut e = Engine::new(settings("codex_dirs = ~/.codex\n"));
        e.on_poll_results(T0, vec![(claude.clone(), Ok(reading(40)))]);
        write(&mut e, T0).unwrap();
        e.on_codex_results(T0, vec![(cx.clone(), codex_ok(30))]);
        e.on_codex_results(T0 + 600, vec![(cx.clone(), codex_ok(31))]);
        assert_eq!(e.status(T0 + 600).active_account, Some(cx.clone()));
        write(&mut e, T0 + 600).unwrap();
        e.on_poll_results(T0 + 700, vec![(claude.clone(), Err(UsageError::NotLoggedIn("x".into())))]);
        let _ = write(&mut e, T0 + 700);
        e.on_codex_results(T0 + 900, vec![(cx, Err::<UsageReading, _>(UsageError::TokenExpired).into())]);
        assert_eq!(write(&mut e, T0 + 900).unwrap().kind, WriteKind::NoData);
        e.on_poll_results(T0 + 1000, vec![(claude, Ok(reading(3)))]);
        let w = write(&mut e, T0 + 1000).unwrap();
        assert_eq!((w.kind, w.payload.rp, w.payload.s), (WriteKind::Poll, None, Some(3)));

        let (a, b) = two();
        let mut e = Engine::new(settings(TWO));
        e.on_poll_results(T0, vec![(a.clone(), Ok(reading(10))), (b.clone(), Ok(reading(5)))]);
        assert_eq!(write(&mut e, T0).unwrap().kind, WriteKind::Poll);
        e.on_poll_results(T0 + 300, vec![(a, Ok(reading(10))), (b.clone(), Ok(reading(8)))]);
        assert_eq!(e.status(T0 + 300).active_account, Some(b), "b rose while the board was away");
        e.on_connected();
        assert_eq!(write(&mut e, T0 + 310).unwrap().kind, WriteKind::Poll);
    }

    // With no Codex home, nothing changes: no Codex poll, no `pv`.
    #[test]
    fn no_codex_home_no_codex() {
        let mut e = Engine::new(settings(""));
        assert_eq!(e.begin_codex_poll(T0), None);
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(10)))]);
        assert_eq!(write(&mut e, T0).unwrap().payload.pv, None);
    }

    // Claude signed out but Codex reading: the device shows Codex, not
    // "no data"; both signed out is no data. Codex numbers never reach
    // the mood, which follows Claude like the device's rate math.
    #[test]
    fn codex_and_no_data() {
        let mut e = Engine::new(settings("codex_dirs = ~/.codex\n"));
        let (claude, cx) = (PathBuf::from("/h/.claude"), PathBuf::from("/h/.codex"));
        e.on_poll_results(T0, vec![(claude.clone(), Err(UsageError::NotLoggedIn("x".into())))]);
        e.on_codex_results(T0, vec![(cx.clone(), codex_ok(30))]);
        let w = write(&mut e, T0).unwrap();
        assert_eq!((w.kind, w.payload.pv.as_deref()), (WriteKind::Poll, Some("codex")));
        e.on_codex_results(T0 + 600, vec![(cx.clone(), codex_ok(90))]);
        assert_eq!(e.status(T0 + 600).mood, Some(Mood::Idle), "60 points of Codex isn't Claude activity");
        e.on_codex_results(
            T0 + 1200,
            vec![(cx.clone(), Err::<UsageReading, _>(UsageError::NotLoggedIn("x".into())).into())],
        );
        assert_eq!(write(&mut e, T0 + 1200).unwrap().kind, WriteKind::NoData);
        // An expired or refused Codex token is no data too, never its old
        // numbers kept on the device.
        for dead in [UsageError::TokenExpired, UsageError::TokenRejected] {
            let mut e = Engine::new(settings("codex_dirs = ~/.codex\n"));
            e.on_poll_results(T0, vec![(claude.clone(), Err(UsageError::NotLoggedIn("x".into())))]);
            e.on_codex_results(T0, vec![(cx.clone(), codex_ok(30))]);
            write(&mut e, T0).unwrap();
            e.on_codex_results(T0 + 300, vec![(cx.clone(), Err::<UsageReading, _>(dead).into())]);
            assert_eq!(e.status(T0 + 300).reading, None);
            assert_eq!(write(&mut e, T0 + 300).unwrap().kind, WriteKind::NoData);
        }
        // Nothing else to show (Claude blocked, no reading yet): the dead
        // token still ends in "no data", once, not frozen numbers.
        let mut e = Engine::new(settings("codex_dirs = ~/.codex\n"));
        e.on_poll_results(T0, vec![(claude.clone(), Err(UsageError::Throttled { retry_after_secs: Some(3600) }))]);
        e.on_codex_results(T0, vec![(cx.clone(), codex_ok(30))]);
        assert_eq!(write(&mut e, T0).unwrap().payload.pv.as_deref(), Some("codex"));
        e.on_codex_results(T0 + 300, vec![(cx.clone(), Err::<UsageReading, _>(UsageError::TokenExpired).into())]);
        assert!(!e.status(T0 + 300).logged_out, "Claude isn't signed out");
        assert_eq!(write(&mut e, T0 + 300).unwrap().kind, WriteKind::NoData);
        assert!(write(&mut e, T0 + 400).is_none(), "once");
        e.on_codex_results(T0 + 600, vec![(cx.clone(), codex_ok(31))]);
        assert_eq!(write(&mut e, T0 + 600).unwrap().kind, WriteKind::Poll, "back");
        // With Claude working, a dead Codex token hands the device back.
        let mut e = Engine::new(settings("codex_dirs = ~/.codex\n"));
        e.on_poll_results(T0, vec![(claude.clone(), Ok(reading(10)))]);
        e.on_codex_results(T0, vec![(cx.clone(), codex_ok(30))]);
        e.on_codex_results(T0 + 600, vec![(cx.clone(), codex_ok(31))]);
        assert_eq!(e.status(T0 + 600).active_account, Some(cx.clone()));
        e.on_codex_results(T0 + 900, vec![(cx, Err::<UsageReading, _>(UsageError::TokenRejected).into())]);
        assert_eq!(e.status(T0 + 900).active_account, Some(claude));
    }

    // A Codex 429 parks the account for its retry-after, is kept across a
    // restart, and reads as OpenAI's pause.
    #[test]
    fn codex_block_is_openais() {
        let mut e = Engine::new(settings("codex_dirs = ~/.codex\n"));
        let cx = PathBuf::from("/h/.codex");
        e.begin_codex_poll(T0);
        e.on_codex_results(T0, vec![(cx.clone(), codex_ok(30))]);
        e.begin_codex_poll(T0 + 300);
        let throttled = Err::<UsageReading, _>(UsageError::Throttled { retry_after_secs: Some(1800) });
        e.on_codex_results(T0 + 300, vec![(cx.clone(), throttled.into())]);
        assert_eq!(e.begin_codex_poll(T0 + 2000), None, "parked");
        assert!(e.status(T0 + 400).errors[0].message.starts_with("Usage paused by OpenAI until "));
        let blocks = e.blocks(T0 + 400);
        assert_eq!(blocks.get(&cx).map(|b| b.until), Some(T0 + 2100));
        let mut fresh = Engine::new(settings("codex_dirs = ~/.codex\n"));
        fresh.restore_blocks(&blocks, T0 + 500);
        assert_eq!(fresh.begin_codex_poll(T0 + 500), None, "restored");
        assert_eq!(fresh.begin_codex_poll(T0 + 2100), Some(vec![cx]));
    }

    // ---- Board v2: the one scheduler (`next_outgoing`) ----

    use crate::board_v2::V2Kind;
    use crate::orca::OrcaChat;

    fn out(e: &mut Engine, now: i64) -> Option<Outgoing> {
        let o = e.next_outgoing(now, HostClock::default())?;
        e.mark_outgoing(now, &o);
        Some(o)
    }

    fn kind(o: &Outgoing) -> &'static str {
        match o {
            Outgoing::Mini(..) => "mini",
            Outgoing::Usage(_) => "usage",
            Outgoing::List(_) => "list",
            Outgoing::V2(w) => match w.kind {
                V2Kind::Chats => "wc",
                V2Kind::Desk => "dk",
                V2Kind::Night => "nc",
                V2Kind::Bright => "br",
                V2Kind::Icon => "ic",
            },
        }
    }

    fn q_alert() -> Alert {
        Alert { message: "Q?".into(), session: "s9".into(), kind: AlertKind::Question, at: SystemTime::now() }
    }

    fn orca(session: &str) -> OrcaChat {
        OrcaChat {
            session: session.into(),
            title: "T".into(),
            project: "P".into(),
            workspace: "w".into(),
            agent: "claude".into(),
            activity: "Claude asked a question".into(),
            repo_id: "r".into(),
        }
    }

    /// Drain everything due at `now`, in order.
    fn drain(e: &mut Engine, now: i64) -> Vec<&'static str> {
        let mut seen = Vec::new();
        while let Some(o) = out(e, now) {
            seen.push(kind(&o));
            assert!(seen.len() < 60, "runaway: {seen:?}");
        }
        seen
    }

    #[test]
    fn recovery_handshake_retries_quickly_before_the_stable_ladder() {
        let mut e = Engine::new(settings(""));
        let dir = PathBuf::from("/h/.claude");
        let mut now = T0;
        e.network_changed(now);
        for delay in [15, 30, 60, 60, 600] {
            assert!(e.begin_poll(now).is_some());
            e.on_poll_results(
                now,
                vec![(dir.clone(), Err(UsageError::Offline("received fatal alert: HandshakeFailure".into())))],
            );
            assert_eq!(e.status(now).next_poll_at, Some(now + delay));
            now += delay;
        }
        e.network_changed(now - 550);
        assert!(e.begin_poll(now - 550).is_some());
    }

    #[test]
    fn recovery_keeps_the_short_retry_even_when_a_window_would_allow_a_probe() {
        let mut e = Engine::new(settings(""));
        let dir = PathBuf::from("/h/.claude");
        e.set_claude_found(true);
        e.on_poll_results(T0, vec![(dir.clone(), Ok(reading(20)))]);
        e.network_changed(T0 + 1);
        assert_eq!(e.begin_poll(T0 + 1).unwrap().plans, [ProbePlan::Usage]);
        e.on_poll_results(T0 + 1, vec![(dir, Err(UsageError::Offline("HandshakeFailure".into())))]);
        assert!(e.begin_poll(T0 + 15).is_none());
        assert_eq!(e.begin_poll(T0 + 16).unwrap().plans, [ProbePlan::Usage]);
    }

    #[test]
    fn only_a_deliberate_mac_refresh_can_retry_during_a_provider_pause() {
        let mut e = Engine::new(settings(""));
        let dir = PathBuf::from("/h/.claude");
        e.on_poll_results(T0, vec![(dir.clone(), Err(UsageError::Throttled { retry_after_secs: Some(600) }))]);
        e.network_changed(T0 + 1);
        e.request_device_refresh(T0 + 1);
        assert!(e.begin_poll(T0 + 1).is_none());
        e.request_refresh(T0 + 2);
        assert_eq!(e.begin_poll(T0 + 2).unwrap().accounts.as_slice(), std::slice::from_ref(&dir));
        e.on_poll_results(T0 + 3, vec![(dir, Err(UsageError::Throttled { retry_after_secs: Some(1200) }))]);
        assert!(e.begin_poll(T0 + 600).is_none());
        assert_eq!(e.status(T0 + 600).paused_until, Some(T0 + 1203));
    }

    #[test]
    fn recovery_repolls_all_accounts_and_coalesces_overlapping_events() {
        let mut e = four(true);
        e.network_changed(T0 + 1);
        e.network_changed(T0 + 1);
        assert_eq!(e.begin_poll(T0 + 1).unwrap().accounts.len(), 3);
        assert_eq!(e.begin_codex_poll(T0 + 1).unwrap().len(), 1);
        e.network_changed(T0 + 2);
        e.on_poll_results(T0 + 3, vec![("/h/p".into(), Err(UsageError::Timeout))]);
        e.on_codex_results(T0 + 3, vec![("/h/.codex".into(), codex_ok(28))]);
        assert_eq!(e.begin_poll(T0 + 3).unwrap().accounts.len(), 3);
        assert_eq!(e.begin_codex_poll(T0 + 3).unwrap().len(), 1);
    }

    #[test]
    fn recovery_refresh_ignores_a_local_backoff_and_minimum_gap_once() {
        let mut e = Engine::new(settings(""));
        let dir = PathBuf::from("/h/.claude");
        e.on_poll_results(T0, vec![(dir.clone(), Err(UsageError::Timeout))]);
        e.request_refresh(T0 + 1);
        assert!(e.begin_poll(T0 + 1).is_some());
        e.on_poll_results(T0 + 2, vec![(dir, Ok(reading(20)))]);
        assert!(e.begin_poll(T0 + 3).is_none());
        e.request_refresh(T0 + 3);
        assert!(e.begin_poll(T0 + 3).is_some());
    }

    #[test]
    fn offline_start_then_wake_preserves_429() {
        let mut e = Engine::new(settings(""));
        let d = PathBuf::from("/h/.claude");
        let mut t = T0;
        for gap in [10, 20, 40, 60, 60] {
            assert!(e.begin_poll(t).is_some());
            e.on_poll_results(
                t,
                vec![(d.clone(), Err(UsageError::Offline("failed to lookup address information".into())))],
            );
            assert_eq!(e.status(t).retry_at, Some(t + gap));
            assert!(e.status(t).offline);
            assert_eq!(e.accounts[&d].backoff.strikes(), 0);
            assert!(e.begin_poll(t + gap - 1).is_none());
            t += gap;
        }
        t -= 30;
        e.network_changed(t);
        assert!(e.begin_poll(t).is_some());
        e.on_poll_results(t, vec![(d, Err(UsageError::Throttled { retry_after_secs: None }))]);
        e.network_changed(t + 1);
        assert!(!e.status(t + 1).offline);
        assert!(e.begin_poll(t + 599).is_none());
        assert!(e.begin_poll(t + 600).is_some());
    }
    #[test]
    fn v2_needs_info_flag() {
        let mut e = four(true);
        let seen = drain(&mut e, T0);
        assert!(seen.iter().all(|k| matches!(*k, "usage" | "list")), "{seen:?}");
        e.set_device_v2(true);
        let seen = drain(&mut e, T0 + 1);
        assert!(
            seen.contains(&"nc") && seen.contains(&"dk") && seen.contains(&"wc") && seen.contains(&"br"),
            "{seen:?}"
        );
    }

    #[test]
    fn v2_flag_is_per_connection() {
        let mut e = four(true);
        e.set_device_v2(true);
        drain(&mut e, T0);
        // Reconnect to a stock board: INFO without v2.
        e.on_connected();
        e.set_device_v2(false);
        let seen = drain(&mut e, T0 + 1);
        assert!(seen.iter().all(|k| matches!(*k, "usage" | "list")), "{seen:?}");
    }

    #[test]
    fn night_and_clear_beat_usage() {
        let mut e = four(true);
        e.set_device_v2(true);
        drain(&mut e, T0);
        e.on_attention(Some(q_alert()), &HashMap::new());
        e.set_locked(true);
        assert_eq!(kind(&out(&mut e, T0 + 1).unwrap()), "nc", "the night clock goes before the alert");
        assert_eq!(kind(&out(&mut e, T0 + 1).unwrap()), "usage");
    }

    #[test]
    fn list_refresh_bounded_under_load() {
        let mut e = four(true);
        e.set_device_v2(true);
        let first = drain(&mut e, T0);
        assert!(first.contains(&"list"), "the first list goes at once: {first:?}");
        // Constant usage traffic: an event every tick.
        let mut last_list = T0;
        for t in 1..400 {
            let now = T0 + t;
            e.on_hook_event(&ev(now, "UserPromptSubmit"), now);
            if let Some(o) = out(&mut e, now) {
                if kind(&o) == "list" {
                    assert!(now - last_list <= 2 * LIST_RESEND_SECS + 1, "list waited {} s", now - last_list);
                    last_list = now;
                }
            }
        }
        assert!(last_list > T0, "the list kept going out");
    }

    #[test]
    fn waiting_card_goes_first_even_when_the_hook_arrives_first() {
        for hook_first in [true, false] {
            let mut e = Engine::new(settings("alert_chime = on\n"));
            e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
            e.set_device_v2(true);
            drain(&mut e, T0);
            if hook_first {
                e.on_attention(Some(q_alert()), &HashMap::new());
            }
            e.on_orca(Snapshot::Ok(vec![orca("a")]), T0 + 10, 0);
            if !hook_first {
                e.on_attention(Some(q_alert()), &HashMap::new());
            }
            let writes = drain(&mut e, T0 + 10);
            assert_eq!(&writes[..2], &["wc", "usage"]);
            assert_eq!(writes.iter().filter(|&&kind| kind == "wc").count(), 1);
        }
    }

    #[test]
    fn questions_without_orca_have_a_standalone_message() {
        let mut e = Engine::new(settings("orca_chats = off\n"));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        e.set_device_v2(true);
        drain(&mut e, T0);
        e.on_attention(Some(q_alert()), &HashMap::new());
        let Some(Outgoing::Usage(w)) = out(&mut e, T0 + 1) else { panic!("no standalone question") };
        assert_eq!(w.payload.m.as_deref(), Some("Question for you"));
    }

    #[test]
    fn hook_alert_suppressed_while_orca_waiting() {
        let mut e = Engine::new(settings("alert_chime = on\n"));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        e.set_device_v2(true);
        drain(&mut e, T0);
        e.on_orca(Snapshot::Ok(vec![orca("a")]), T0 + 10, 0);
        let mut seen_d = false;
        for _ in 0..5 {
            if let Some(Outgoing::V2(w)) = out(&mut e, T0 + 10) {
                if w.kind == V2Kind::Chats {
                    seen_d = serde_json::from_slice::<serde_json::Value>(&w.bytes).unwrap()["wc"]["d"] == 1;
                }
            }
        }
        assert!(seen_d, "the chat rang");
        e.on_attention(Some(q_alert()), &HashMap::new());
        let w = e.next_write(T0 + 12, HostClock::default()).unwrap();
        assert_eq!(w.payload.b, None, "the hook's question shares that ding");
        e.mark_written(T0 + 12, &w);
    }

    #[test]
    fn sounds_share_one_gate() {
        let mut e = Engine::new(settings("alert_chime = on\nnight_clock = on\n"));
        e.on_poll_results(T0, vec![(PathBuf::from("/h/.claude"), Ok(reading(15)))]);
        e.set_device_v2(true);
        drain(&mut e, T0);
        e.set_locked(true);
        e.on_attention(Some(q_alert()), &HashMap::new());
        let w = e.next_write(T0 + 1, HostClock::default()).unwrap();
        assert_eq!(w.payload.b, None, "no ding under the night clock");
        e.on_orca(Snapshot::Ok(vec![orca("a")]), T0 + 2, 0);
        drain(&mut e, T0 + 2);
        e.on_orca(Snapshot::Ok(vec![orca("a")]), T0 + 35, 0);
        let Outgoing::V2(w) = e.next_outgoing(T0 + 40, HostClock::default()).unwrap() else { panic!() };
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&w.bytes).unwrap()["wc"]["d"], 0);
        // Quiet hours (23:00–07:00), at 01:00 UTC.
        let mut q = Engine::new(settings("alert_chime = on\nquiet_sound = on\n"));
        q.set_device_v2(true);
        let one_am = 1_765_760_400; // 2025-12-15 01:00 UTC
        q.on_orca(Snapshot::Ok(vec![orca("a")]), one_am, 0);
        let Some(Outgoing::V2(w)) = std::iter::from_fn(|| out(&mut q, one_am)).find(|o| kind(o) == "wc") else {
            panic!()
        };
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&w.bytes).unwrap()["wc"]["d"], 0);
    }

    #[test]
    fn mute_silences_the_mac_and_the_board_until_it_ends() {
        let config = |mute: &str| settings(&format!("alert_chime = on\ndesktop_chime = on\n{mute}"));
        let mut e = Engine::new(config(&format!("mute_until = {}\n", T0 + 3600)));
        e.set_device_v2(true);
        e.set_device_mini(true);
        let mute = |e: &mut Engine, now| {
            let all: Vec<_> = std::iter::from_fn(|| out(e, now)).take(20).collect();
            let frame = all.iter().find_map(|o| match o {
                Outgoing::Mini(f, None) => serde_json::from_slice::<serde_json::Value>(f).ok(),
                _ => None,
            });
            frame.expect("a settings frame")["md"].get("mute").cloned()
        };
        assert_eq!(mute(&mut e, T0), Some(60.into()));
        assert!(!e.sound_allowed(T0, 0));
        assert_eq!(mute(&mut e, T0 + 3599), Some(1.into()));
        assert_eq!(mute(&mut e, T0 + 3600), None, "over: the board hears it");
        assert!(e.sound_allowed(T0 + 3600, 0));
        e.update_settings(config("mute_until = on\n"));
        // Without an end it must also outlast the board's own countdown.
        let Some(Outgoing::Mini(frame, None)) = e.mini_write(T0 + 3601) else { panic!() };
        let frame: serde_json::Value = serde_json::from_slice(&frame).unwrap();
        assert_eq!(frame["md"]["sounds"], serde_json::json!([0, 0, 0]));
        assert_eq!(frame["md"]["extra"], serde_json::json!([0, 0, 0]));
        assert_eq!(mute(&mut e, T0 + 3601), Some(1440.into()));
        e.update_settings(config(""));
        assert_eq!(mute(&mut e, T0 + 3602), None);
        assert!(e.sound_allowed(T0 + 3602, 0));
    }

    #[test]
    fn manual_night_holds_until_transition() {
        let mut e = Engine::new(settings(""));
        e.set_locked(false);
        e.board_night(true);
        assert!(e.status(T0).night);
        e.set_locked(false);
        assert!(e.status(T0).night, "a repeat keeps the board's toggle");
        e.set_locked(true);
        assert!(e.status(T0).night);
        e.board_night(false);
        e.set_locked(false);
        assert!(!e.status(T0).night, "unlock: the lock's rule again");
    }

    #[test]
    fn nc_sent_on_connect_and_wake() {
        let mut e = Engine::new(settings(""));
        e.set_device_v2(true);
        assert_eq!(drain(&mut e, T0).first(), Some(&"nc"), "on connect");
        e.resend_night();
        assert_eq!(drain(&mut e, T0 + 5).first(), Some(&"nc"), "on wake");
        e.on_connected();
        assert_eq!(drain(&mut e, T0 + 9).first(), Some(&"nc"), "on reconnect");
    }

    #[test]
    fn a_board_pin_does_not_change_the_desktop_or_reset_quantity() {
        let mut e = Engine::new(settings(&format!("{FOUR}device_account = ~/p\\n")));
        let p = PathBuf::from("/h/p");
        let w = PathBuf::from("/h/w");
        e.on_poll_results(T0, vec![(p.clone(), Ok(weekly(1, 2))), (w.clone(), Ok(weekly(30, 25)))]);
        e.auto_active = Some(w.clone());
        e.active = Some(p.clone());
        assert_eq!(e.account_rows(T0).iter().find(|a| a.in_use).unwrap().folder, w);
        let event =
            crate::warnings::Event { folder: p, lane: "week".into(), at: T0, notice: crate::warnings::Notice::Back };
        assert_eq!(e.notification(&event).unwrap().2, "Its weekly limit reset. 99% left.");
        e.settings.menu_used = true;
        assert_eq!(e.notification(&event).unwrap().2, "Its weekly limit reset. 1% used.");
    }

    #[test]
    fn account_rows_in_order_with_runs_out() {
        let mut e = Engine::new(settings(&format!("{FOUR}account_order = ~/w, ~/p\n")));
        e.set_home(PathBuf::from("/h"));
        e.on_poll_results(
            T0,
            vec![(PathBuf::from("/h/p"), Ok(weekly(91, 74))), (PathBuf::from("/h/w"), Ok(weekly(89, 82)))],
        );
        let rows = e.status(T0).accounts;
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Work", "Personal", "Dev", "Codex"]);
        assert_eq!(rows[0].pct, Some(89));
        assert!(rows[0].expected.is_some());
        assert!(rows[0].runs_out.is_some());
        assert_eq!(rows[2].pct, None, "Dev unread: no number");
    }

    #[test]
    fn fifth_account_in_use_reaches_board() {
        let mut e = Engine::new(settings(
            "config_dirs = ~/a, ~/b, ~/c, ~/d, ~/e\naccount_order = ~/a, ~/b, ~/c, ~/d\ndevice_account = ~/e\n",
        ));
        e.set_home(PathBuf::from("/h"));
        e.set_device_multi(true);
        e.on_poll_results(T0, vec![(PathBuf::from("/h/e"), Ok(weekly(50, 0)))]);
        let l = e.next_list_write(T0).unwrap();
        assert_eq!(l.ma.len(), 4);
        assert_eq!(l.ma[3].n, "~/e");
        assert_eq!(l.ma[3].u, Some(1));
    }

    /// Everything the board would get over the next ticks, in order.
    fn sent(e: &mut Engine, from: i64) -> Vec<serde_json::Value> {
        let clock = HostClock { utc_offset_secs: 0, prefers_12h: true };
        (from..from + 12)
            .filter_map(|now| {
                let o = e.next_outgoing(now, clock)?;
                e.mark_outgoing(now, &o);
                let bytes = match &o {
                    Outgoing::Mini(data, _) => data.clone(),
                    Outgoing::Usage(w) => w.payload.encode(512),
                    Outgoing::List(l) => l.encode(),
                    Outgoing::V2(w) => w.bytes.clone(),
                };
                Some(serde_json::from_slice(&bytes).unwrap())
            })
            .collect()
    }
    fn mini_four() -> Engine {
        let mut e = four(true);
        e.set_device_mini(true);
        e.set_device_v2(true);
        sent(&mut e, T0);
        e
    }
    fn hide(e: &mut Engine, dirs: &[&str]) {
        let mut s = e.settings().clone();
        s.board_hidden = dirs.iter().map(PathBuf::from).collect();
        e.update_settings(s);
    }
    fn names(v: &serde_json::Value) -> Vec<&str> {
        v["ma"].as_array().unwrap().iter().map(|r| r["n"].as_str().unwrap()).collect()
    }

    #[test]
    fn a_new_choice_goes_first_and_brings_matching_rows() {
        for (hidden, left) in [
            (&["/h/d"][..], &["Personal", "Work", "Codex"][..]),
            (&["/h/d", "/h/p"], &["Work", "Codex"]),
            (&["/h/d", "/h/p", "/h/.codex"], &["Work"]),
        ] {
            let mut e = mini_four();
            hide(&mut e, hidden);
            let out = sent(&mut e, T0 + 20);
            assert_eq!(names(&out[0]), left);
            let rows: Vec<_> = out[1]["md"]["rows"].as_array().unwrap().iter().map(|r| r[0].clone()).collect();
            assert_eq!(rows, left, "the detail rows follow on the next tick");
            for usage in out.iter().filter(|v| v.get("s").is_some()) {
                assert_ne!(usage["an"], "~/p", "{usage}");
                assert_eq!(usage.get("an").is_some(), left.len() > 1, "one account isn't named");
            }
            assert_eq!(e.status(T0).accounts.len(), 4, "the app keeps them all");
            hide(&mut e, &[]);
            assert_eq!(names(&sent(&mut e, T0 + 40)[0]).len(), 4);
        }
    }

    #[test]
    fn a_hidden_account_never_alerts_and_a_shown_one_still_does() {
        for (dir, alerts) in [("/h/p", 0), ("/h/w", 1)] {
            let mut e = mini_four();
            hide(&mut e, &["/h/p"]);
            sent(&mut e, T0 + 20);
            e.mini_events.push_back(crate::warnings::Event {
                folder: dir.into(),
                lane: "week".into(),
                notice: crate::warnings::Notice::Back,
                at: T0 + 40,
            });
            let out = sent(&mut e, T0 + 40);
            let got: Vec<_> = out.iter().filter(|v| v["md"].get("alert").is_some()).collect();
            assert_eq!(got.len(), alerts, "{dir}");
            if let Some(a) = got.first() {
                assert_eq!(a["md"]["alert"], serde_json::json!([0, 1, "Work"]), "its place among the shown");
            }
        }
    }

    #[test]
    fn an_alert_does_not_follow_an_account_off_the_board_and_back() {
        let mut e = mini_four();
        hide(&mut e, &["/h/p"]);
        sent(&mut e, T0 + 20);
        let event = |folder: &str| crate::warnings::Event {
            folder: folder.into(),
            lane: "week".into(),
            notice: crate::warnings::Notice::Back,
            at: T0 + 40,
        };
        let clock = HostClock { utc_offset_secs: 0, prefers_12h: true };
        e.mini_events.push_back(event("/h/w"));
        hide(&mut e, &["/h/w"]);
        e.next_outgoing(T0 + 40, clock);
        hide(&mut e, &[]);
        assert!(sent(&mut e, T0 + 41).iter().all(|v| v["md"].get("alert").is_none()));
        // One that came up while hidden is dropped at the next tick.
        hide(&mut e, &["/h/w"]);
        for (at, pct) in [(T0 + 60, 99), (T0 + 120, 100)] {
            e.on_poll_results(at, vec![(PathBuf::from("/h/w"), Ok(weekly(pct, 0)))]);
        }
        assert!(sent(&mut e, T0 + 121).iter().all(|v| v["md"].get("alert").is_none()));
        assert!(e.mini_events.is_empty());
    }

    #[test]
    fn the_rise_that_puts_an_account_on_the_board_still_alerts() {
        let mut e =
            Engine::new(settings("config_dirs = ~/a, ~/b\nboard_accounts = menu\naccount_labels = A: ~/a, B: ~/b\n"));
        e.set_home(PathBuf::from("/h"));
        e.set_device_multi(true);
        e.set_device_mini(true);
        e.set_board_version(Some("mini-2.9.8"));
        let poll = |e: &mut Engine, at, a, b| {
            let read = [("/h/a", a), ("/h/b", b)].map(|(d, p)| (PathBuf::from(d), Ok(weekly(p, 0))));
            e.on_poll_results(at, read.to_vec());
        };
        poll(&mut e, T0, 10, 98);
        poll(&mut e, T0 + 60, 12, 98);
        assert_eq!(names(&sent(&mut e, T0 + 61)[0]), ["A"]);
        poll(&mut e, T0 + 120, 12, 100);
        let out = sent(&mut e, T0 + 121);
        assert_eq!(names(&out[0]), ["B"]);
        assert!(out.iter().any(|v| v["md"]["alert"] == serde_json::json!([0, 3, "B"])), "{out:?}");
    }

    #[test]
    fn a_reading_worked_out_from_the_last_one_confirms_no_reset() {
        let mut a = AccountState::default();
        let polled =
            |pct, probe| probe::Polled { result: Ok(weekly(pct, 0)), idle: false, probe, idle_miss: None, at: None };
        a.record_polled(T0, polled(100, probe::ProbeRun::Answered));
        a.record_polled(T0 + 600, polled(1, probe::ProbeRun::Answered));
        a.record_polled(T0 + 1200, polled(1, probe::ProbeRun::NotRun));
        assert_eq!((a.week_restart.since(), a.week_restart.confirmed()), (Some(T0 + 600), None));
        a.record_polled(T0 + 1300, polled(1, probe::ProbeRun::Answered));
        assert_eq!(a.week_restart.confirmed(), Some(T0 + 600));
    }

    #[test]
    fn next_and_a_pin_stay_within_the_shown_accounts() {
        let mut e = mini_four();
        hide(&mut e, &["/h/p", "/h/d"]);
        let mut seen = Vec::new();
        for _ in 0..6 {
            let Some(next) = e.next_device_account(T0) else { break };
            seen.extend(next.clone());
            let mut s = e.settings().clone();
            s.device_account = next;
            e.update_settings(s);
        }
        assert!(seen.iter().any(|d| d.ends_with(".codex")), "{seen:?}");
        assert!(seen.iter().all(|d| !d.ends_with("p") && !d.ends_with("d")), "{seen:?}");
        let mut s = e.settings().clone();
        s.device_account = Some("/h/p".into());
        e.update_settings(s);
        assert_ne!(e.active, Some("/h/p".into()), "a pinned account that is hidden");
        hide(&mut e, &["/h/p", "/h/d", "/h/.codex"]);
        assert_eq!(e.next_device_account(T0), None, "one shown: the button does nothing");
    }

    #[test]
    fn only_an_unread_account_shown_clears_the_hidden_numbers() {
        let mut e = mini_four();
        hide(&mut e, &["/h/p", "/h/w", "/h/.codex"]);
        assert_eq!(e.active, None);
        let out = sent(&mut e, T0 + 20);
        assert_eq!(names(&out[0]), ["Dev"]);
        assert!(out.iter().any(|v| v["ok"] == false), "{out:?}");
        assert!(out.iter().all(|v| v.get("s").is_none()), "{out:?}");
        hide(&mut e, &[]);
        assert!(sent(&mut e, T0 + 40).iter().any(|v| v.get("s").is_some()), "and they come back");
    }

    #[test]
    fn menu_mode_swaps_tiles_with_the_account_in_use() {
        let mut e = mini_four();
        e.set_orca_active(Some("/h/p".into()));
        let mut s = e.settings().clone();
        s.board_menu = true;
        e.update_settings(s);
        assert_eq!(names(&sent(&mut e, T0 + 20)[0]), ["Personal", "Codex"]);
        e.set_orca_active(Some("/h/w".into()));
        assert_eq!(names(&sent(&mut e, T0 + 40)[0]), ["Work", "Codex"]);
    }

    #[test]
    fn an_extra_reset_moves_every_forecast_and_rearms_the_warnings() {
        use crate::warnings::Notice;
        const H: i64 = 3600;
        let p = PathBuf::from("/h/p");
        let end = T0 + 48 * H;
        let read = |pct, fable| {
            let mut r = weekly(pct, fable);
            for w in r.week.iter_mut().chain(r.models.iter_mut().map(|(_, w)| w)) {
                w.resets_at = Some(utc(end));
            }
            r
        };
        let run = |seeded: bool| {
            let mut e = Engine::new(settings(FOUR));
            e.set_device_multi(true);
            e.set_device_mini(true);
            e.on_poll_results(T0 - 2 * H, vec![(p.clone(), Ok(read(85, 60)))]);
            e.on_poll_results(T0 - H, vec![(p.clone(), Ok(read(100, 60)))]);
            e.mini_events.clear();
            for (at, pct) in [(T0, 1), (T0 + 720, 2)] {
                e.on_poll_results(at, vec![(p.clone(), Ok(read(pct, 0)))]);
            }
            let back: Vec<_> = e.mini_events.drain(..).map(|v| v.notice).collect();
            assert_eq!(back, [Notice::Back], "once, when a second reading agrees");
            if seeded {
                // A new start knows only the saved series.
                let mut fresh = Engine::new(settings(FOUR));
                fresh.set_device_multi(true);
                fresh.set_device_mini(true);
                let series = [(T0 - 2 * H, 85), (T0 - H, 100), (T0, 1), (T0 + 720, 2)];
                fresh.seed_readings(&p, (&series, Some(end)), (&[], None));
                e = fresh;
            }
            e.on_poll_results(T0 + 8 * H, vec![(p.clone(), Ok(read(50, 30)))]);
            e
        };
        for seeded in [false, true] {
            let mut e = run(seeded);
            let now = T0 + 8 * H;
            let row = &e.next_list_write(now).unwrap().ma[0];
            assert_eq!((row.e, row.o), (Some(17), Some(8 * 60)), "50 % in 8 h: the rest goes in 8 h");
            let status = e.status(now);
            assert_eq!(status.accounts[0].since, Some(T0));
            assert_eq!(status.accounts[0].runs_out.as_deref(), Some("out in 8h"));
            let limits = &e.usage_summary(now).limits["/h/p"];
            assert_eq!(limits.pace.as_deref(), Some("33% over pace · out in 8h"));
            assert_eq!((limits.other[0].since, limits.other[0].expected), (Some(T0), Some(17)), "Fable too");
            if !seeded {
                let got: Vec<_> = e.mini_events.drain(..).map(|v| v.notice).collect();
                assert!(got.contains(&Notice::Forecast), "{got:?}");
                e.on_poll_results(now + H, vec![(p.clone(), Ok(read(100, 30)))]);
                assert!(e.mini_events.iter().any(|v| v.notice == Notice::Threshold(100)), "and the limit again");
            }
        }
    }

    #[test]
    fn icons_only_when_idle() {
        let mut e = four(true);
        e.set_device_v2(true);
        e.set_repos(vec![RepoBadge { id: "r".into(), project: "P".into(), badge_color: None, icon: None }]);
        e.on_orca(Snapshot::Ok(vec![orca("a")]), T0, 0);
        assert_eq!(e.chat_rows()[0].icon_png, None);
        e.set_board_icon("r", vec![1; crate::icon::ICON_BYTES], "png".into());
        assert_eq!(e.chat_rows()[0].icon_png.as_deref(), Some("png"));
        let seen = drain(&mut e, T0);
        let first_icon = seen.iter().position(|k| *k == "ic").expect("icons went");
        assert!(seen[first_icon..].iter().all(|k| *k == "ic"), "icons last: {seen:?}");
    }

    #[test]
    fn notifications_can_follow_waiting_episodes_with_board_chats_off() {
        let mut e = four(true);
        let mut s = e.settings().clone();
        s.notify_chats = true;
        s.orca_chats = false;
        e.update_settings(s);
        e.on_orca(Snapshot::Ok(vec![orca("one")]), T0, 0);
        assert!(e.chat_rows().is_empty());
        assert_eq!(e.waiting_episodes().len(), 1);
    }

    #[test]
    fn a_mac_chat_can_ring_once_without_sending_a_board_chime() {
        let mut e = four(true);
        let mut s = e.settings().clone();
        s.orca_chats = true;
        s.desktop_chime = true;
        s.board_chats = false;
        s.sounds[0] = 1;
        e.update_settings(s);
        e.on_orca(Snapshot::Ok(vec![orca("one")]), T0, 0);
        assert_eq!(e.next_mac_sound(T0, 0), Some(1));
        assert_eq!(e.next_mac_sound(T0 + 1, 0), None);
        e.on_orca(Snapshot::Ok(vec![orca("one")]), T0 + 2, 0);
        assert_eq!(e.next_mac_sound(T0 + 2, 0), None);
    }

    fn pending_ding_never_blocks_the_list(disable: bool) {
        let mut e = four(true);
        let mut s = e.settings().clone();
        s.alert_chime = true;
        s.orca_chats = true;
        e.update_settings(s.clone());
        e.on_orca(Snapshot::Ok(vec![orca("a")]), T0, 0);
        let now = if disable {
            s.orca_chats = false;
            e.update_settings(s);
            T0 + 2
        } else {
            e.orca_tick(T0 + 91);
            T0 + 92
        };
        e.on_connected();
        e.set_device_multi(true);
        e.set_device_v2(true);
        let mut kinds = Vec::new();
        for i in 0..360 {
            e.orca_tick(now + i);
            if let Some(o) = out(&mut e, now + i) {
                kinds.push(kind(&o));
            }
        }
        let wc = kinds.iter().filter(|k| **k == "wc").count();
        assert!(wc <= 1 && kinds.contains(&"list") && kinds.contains(&"br"), "wc {wc}, {kinds:?}");
    }

    #[test]
    fn a_ding_for_chats_turned_off_never_blocks_the_list() {
        pending_ding_never_blocks_the_list(true);
    }

    #[test]
    fn a_ding_for_expired_chats_never_blocks_the_list() {
        pending_ding_never_blocks_the_list(false);
    }

    #[test]
    fn an_alert_write_that_failed_keeps_its_chime() {
        let mut e = four(true);
        e.set_device_v2(true);
        let mut s = e.settings().clone();
        s.alert_chime = true;
        e.update_settings(s);
        drain(&mut e, T0);
        e.on_attention(Some(q_alert()), &HashMap::new());
        assert_eq!(e.next_write(T0 + 1, HostClock::default()).unwrap().payload.b, Some(1));
        assert_eq!(e.next_write(T0 + 2, HostClock::default()).unwrap().payload.b, Some(1), "the retry rings too");
    }

    #[test]
    fn no_ding_for_a_chat_already_answered() {
        let mut e = four(true);
        let mut s = e.settings().clone();
        s.alert_chime = true;
        e.update_settings(s);
        e.on_orca(Snapshot::Ok(vec![orca("a")]), T0, 0);
        e.on_orca(Snapshot::Ok(vec![]), T0 + 15, 0);
        e.set_device_v2(true);
        e.on_connected();
        for _ in 0..8 {
            if let Some(Outgoing::V2(w)) = out(&mut e, T0 + 20) {
                if w.kind == V2Kind::Chats {
                    assert_eq!(serde_json::from_slice::<serde_json::Value>(&w.bytes).unwrap()["wc"]["d"], 0);
                    return;
                }
            }
        }
    }
}
