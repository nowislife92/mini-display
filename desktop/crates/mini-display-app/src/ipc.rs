//! How the windows see the daemon.
//!
//! The tray process owns the daemon. The app window is its own GPUI process
//! (`mini-display --window [page]`), because GPUI ends its event loop when the
//! last window closes on Linux and Windows, and a tray app has no window most
//! of the time. There is only ever one window process (`window.lock`); the
//! tray switches it between pages rather than opening another. The two sides
//! talk through small files in the state dir, the same way the hook and the
//! daemon already do:
//!
//! - `app-status.json`: the tray process rewrites it whenever the status
//!   changes (and at least every few seconds, so the window can tell a live
//!   daemon from a dead one by `updated_at`).
//! - `app-commands`: the window appends one command per line; the tray
//!   process takes the file (rename, read, delete) every tick.
//! - `window-commands`: `show <page>` lines for the window process, taken the
//!   same way: bring the window to the front on that page.
use mini_display_core::runs_out::Restart;
use mini_display_core::{copilot, usage::Provider};

use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;

use mini_display_core::Paths;
use serde::{Deserialize, Serialize};

use crate::daemon::{FirmwareRequest, FirmwareUpdate, LinkState, Status};
use crate::panel_state::TrayState;

/// `DATA_FRESH_MS` in the firmware: no write for this long reads as stale.
pub const DATA_FRESH_SECS: i64 = 90;
/// A status file older than this means the tray process isn't running.
pub const STATUS_ALIVE_SECS: i64 = 12;

/// `<state>/app-status.json`.
pub fn status_file(paths: &Paths) -> PathBuf {
    paths.state_dir.join("app-status.json")
}

/// `<state>/app-commands`.
pub fn commands_file(paths: &Paths) -> PathBuf {
    paths.state_dir.join("app-commands")
}

/// `<cache>/device-firmware.json`: what the last flash, `info` probe or
/// Bluetooth connection saw.
pub fn firmware_record_file(paths: &Paths) -> PathBuf {
    paths.cache_dir.join("device-firmware.json")
}

/// `<state>/firmware-update.json`: identifiers of the bundled software to send
/// over the selected link (with [`AppCommand::FirmwareUpdate`]).
pub fn firmware_request_file(paths: &Paths) -> PathBuf {
    paths.state_dir.join("firmware-update.json")
}

/// Leave a request for the tray (then send [`AppCommand::FirmwareUpdate`]).
pub fn save_firmware_request(paths: &Paths, req: &FirmwareRequest) -> io::Result<()> {
    fs::create_dir_all(&paths.state_dir)?;
    fs::write(firmware_request_file(paths), serde_json::to_vec(req).map_err(io::Error::other)?)
}

/// The request the window left, if readable.
pub fn load_firmware_request(paths: &Paths) -> Option<FirmwareRequest> {
    serde_json::from_slice(&fs::read(firmware_request_file(paths)).ok()?).ok()
}

/// A firmware update over Bluetooth or Wi-Fi, for the window.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateSnapshot {
    /// The request it belongs to (`FirmwareRequest::id`).
    #[serde(default)]
    pub id: u64,
    /// `starting` | `confirming` | `sending` | `verifying` | `restarting` |
    /// `done` | `failed`.
    pub state: String,
    /// The version being installed.
    pub version: String,
    /// Bytes written to the board (while sending).
    #[serde(default)]
    pub done: u32,
    /// Image size (while sending).
    #[serde(default)]
    pub total: u32,
    /// What went wrong (`failed`).
    #[serde(default)]
    pub error: Option<String>,
    /// The board ran `version` before too (`restarting`, `done`): a `done`
    /// says only that it runs it, not that the new copy was kept.
    #[serde(default)]
    pub reinstall: bool,
}

impl UpdateSnapshot {
    fn from_update(id: u64, u: &FirmwareUpdate) -> Self {
        let s = |state: &str, version: &str| UpdateSnapshot {
            id,
            state: state.into(),
            version: version.into(),
            ..Default::default()
        };
        match u {
            FirmwareUpdate::Starting { version } => s("starting", version),
            FirmwareUpdate::Confirming { version } => s("confirming", version),
            FirmwareUpdate::Sending { version, done, total } => {
                UpdateSnapshot { done: *done, total: *total, ..s("sending", version) }
            }
            FirmwareUpdate::Verifying { version } => s("verifying", version),
            FirmwareUpdate::Restarting { version, reinstall, .. } => {
                UpdateSnapshot { reinstall: *reinstall, ..s("restarting", version) }
            }
            FirmwareUpdate::Done { version, reinstall, .. } => {
                UpdateSnapshot { reinstall: *reinstall, ..s("done", version) }
            }
            FirmwareUpdate::Failed { version, error, .. } => {
                UpdateSnapshot { error: Some(error.clone()), ..s("failed", version) }
            }
        }
    }

    /// Still going.
    pub fn running(&self) -> bool {
        !matches!(self.state.as_str(), "done" | "failed")
    }

    /// Share of the way through, 0 to 1.
    pub fn fraction(&self) -> f32 {
        match self.state.as_str() {
            "sending" if self.total > 0 => self.done as f32 / self.total as f32,
            "verifying" | "restarting" | "done" => 1.,
            _ => 0.,
        }
    }
}

/// One account's last poll error. A status file from an older build (errors
/// as `[dir, message]` pairs) still reads, as not retrying.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountError {
    /// Config dir.
    pub dir: String,
    /// What to tell the user.
    pub message: String,
    /// The app retries on its own (shown as "Retrying"); otherwise the user
    /// has to act.
    #[serde(default)]
    pub retrying: bool,
}

/// One account's row (board v2's rows, the Overview, the dropdown).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRowSnap {
    /// Filtered GitHub quota only. Unlimited has a reading without a meter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copilot: Option<copilot::Reading>,
    /// Its folder (what rename and reorder save under).
    pub folder: String,
    /// Its name.
    pub label: String,
    /// Weekly % (spend %), `None` unread.
    pub pct: Option<u32>,
    /// The pace tick, %.
    pub expected: Option<u32>,
    /// When the week resets (unix seconds).
    pub resets_at: Option<i64>,
    /// When an extra reset started the week over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// "out in 12h", "on pace", "limit reached".
    pub runs_out: Option<String>,
    /// The account the board shows.
    pub in_use: bool,
    /// Usage provider.
    #[serde(default, alias = "codex", deserialize_with = "mini_display_core::usage::deserialize_provider")]
    pub provider: Provider,
    /// Last successful read of this folder, independent of the active account.
    #[serde(default)]
    pub read_at: Option<i64>,
    /// Stale numbers.
    pub stale: bool,
    /// Current window readings (Unix seconds, percent used). Also stored
    /// in app-status.json so that tray restarts keep the actual curve.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub samples: Vec<(i64, u32)>,
    /// The shorter window is independent and can become the panel meter.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub session_samples: Vec<(i64, u32)>,
    /// Extra resets of the week and the session, for the next start. Absent
    /// from a version that didn't look for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restarts: Option<(Restart, Restart)>,
}

impl AccountRowSnap {
    pub(crate) fn unlimited(&self) -> bool {
        self.copilot.as_ref().is_some_and(|r| r.monthly.is_none())
    }
    pub(crate) fn monthly(&self) -> Option<&copilot::Monthly> {
        self.copilot.as_ref()?.monthly.as_ref()
    }
    pub(crate) fn period(&self) -> i64 {
        self.monthly().and_then(copilot::Monthly::duration).unwrap_or(mini_display_core::runs_out::WEEK_SECS)
    }

    /// On a failed poll keep the last percentage and say how old it is.
    pub(crate) fn last_update(&self, now: i64) -> String {
        match self.read_at {
            Some(at) => format!("Updated {}", crate::ago(now.saturating_sub(at))),
            None => "Last reading".into(),
        }
    }
}

/// One waiting Orca chat.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatSnap {
    /// Provider, when known. Older snapshots fall back to the leftmost item.
    #[serde(default)]
    pub agent: String,
    /// Only a 36px thumbnail. Older snapshots fall back to initials.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_png: Option<String>,
    /// The episode id (what Hide sends).
    pub episode: String,
    /// Brief description of the wait, without message contents.
    #[serde(default)]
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

impl ChatSnap {
    pub(crate) fn context(&self) -> String {
        let mut line = mini_display_core::orca::project_label(&self.project, &self.workspace);
        if !self.activity.is_empty() {
            line.push_str(" · ");
            line.push_str(&self.activity);
        }
        line
    }
}

/// The window-facing view of [`Status`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StatusSnapshot {
    /// Unix seconds this snapshot was written.
    pub updated_at: i64,
    /// `connected` | `connecting` | `searching` | `no_adapter` | `starting`.
    pub link: String,
    /// Device address / id when connected.
    pub device_key: Option<String>,
    /// The active data transport is Wi-Fi.
    #[serde(default)]
    pub using_lan: bool,
    /// The board's individual links, including acknowledged backups.
    #[serde(default)]
    pub connections: crate::daemon::Connections,
    /// Identity of the board selected for this connection.
    #[serde(default)]
    pub board_id: Option<String>,
    /// Bluetooth connectivity is independent from LAN.
    #[serde(default)]
    pub bluetooth: bool,
    /// Current BLE peer can accept Wi-Fi setup.
    #[serde(default)]
    pub can_provision: bool,
    /// Mini display settings are accepted on the current transport.
    #[serde(default)]
    pub device_mini: bool,
    /// Device name when connected.
    pub device_name: Option<String>,
    /// Adapter problem text (`no_adapter`).
    pub link_detail: Option<String>,
    /// Account the device shows.
    pub account: Option<String>,
    /// Automatic selection for the menu bar, even with a board pin.
    #[serde(default)]
    pub menu_account: Option<String>,
    /// Session % (`None` with no 5-hour limit).
    pub session_pct: Option<u32>,
    /// Weekly %.
    pub week_pct: Option<u32>,
    /// The session window has started.
    pub window_started: bool,
    /// The account has no 5-hour limit (verified Ultra): no session meter.
    #[serde(default)]
    pub no_session_limit: bool,
    /// Unix seconds the numbers were read (age = now - this).
    pub read_at: Option<i64>,
    /// Shown account missed three polls.
    pub stale: bool,
    /// Every account is logged out.
    pub logged_out: bool,
    /// Per-account errors.
    pub errors: Vec<AccountError>,
    /// Attention alert up.
    pub attention: bool,
    /// Hook activity 0-3.
    pub activity: u8,
    /// Sessions active in the last 5 min.
    pub sessions: u32,
    /// Hook events have been seen.
    pub hooks: bool,
    /// `claude` CLI in use.
    pub claude: Option<String>,
    /// Last successful device write.
    pub last_write_at: Option<i64>,
    /// Version in this app for the connected board, when available.
    pub latest_firmware: Option<String>,
    /// Firmware the device last reported (flash or `info`).
    pub device_firmware: Option<String>,
    /// Tray state name (see [`TrayState`]).
    pub tray: String,
    /// Earliest Mac refresh. New builds always permit an immediate press.
    #[serde(default)]
    pub refresh_at: Option<i64>,
    /// A usage server could not be reached.
    #[serde(default)]
    pub offline: bool,
    /// Unix seconds of the first automatic retry.
    #[serde(default)]
    pub retry_at: Option<i64>,
    /// The usage endpoint blocked the shown account until then (a 429).
    #[serde(default)]
    pub paused_until: Option<i64>,
    /// At least one Claude or Codex usage check is in progress.
    #[serde(default)]
    pub polling: bool,
    /// No tray icon: the window is the app, and closing it quits.
    #[serde(default)]
    pub windowed: bool,
    /// A spend-capped account: `session_pct` is the spend % (it can pass
    /// 100), and there is no session or weekly window to show.
    #[serde(default)]
    pub spend: bool,
    /// Provider of the shown folder account.
    #[serde(default, alias = "codex", deserialize_with = "mini_display_core::usage::deserialize_provider")]
    pub provider: Provider,
    /// The connected board's env, from its INFO characteristic (`None`: not
    /// connected, or firmware from before Bluetooth updates).
    #[serde(default)]
    pub device_env: Option<String>,
    /// The connected board's firmware version, from INFO.
    #[serde(default)]
    pub device_ver: Option<String>,
    /// The connected board takes firmware updates over Bluetooth (`None`:
    /// unknown, as for `device_env`).
    #[serde(default)]
    pub device_ota: Option<bool>,
    /// Its update slot in bytes (0: one app slot, USB only). With a slot
    /// and `device_ota` false, the board speaks a newer update protocol
    /// than this app.
    #[serde(default)]
    pub device_ota_slot: Option<u32>,
    /// A firmware update over Bluetooth or Wi-Fi, running or just finished.
    #[serde(default)]
    pub firmware_update: Option<UpdateSnapshot>,
    /// Every account, in `account_order` (board v2).
    #[serde(default)]
    pub accounts: Vec<AccountRowSnap>,
    /// Independent of the board layout, including when only one account is shown.
    #[serde(default)]
    pub usage: mini_display_core::summary::UsageSummary,
    /// Every waiting Orca chat, oldest first.
    #[serde(default)]
    pub chats: Vec<ChatSnap>,
    /// Desk Status shown: `here`, `phone`, `away`, or `None` (unknown).
    #[serde(default)]
    pub desk: Option<String>,
    /// A change asked for, not confirmed yet.
    #[serde(default)]
    pub desk_pending: bool,
    /// The last change failed.
    #[serde(default)]
    pub desk_failed: bool,
    /// The board's night clock is up.
    #[serde(default)]
    pub night: bool,
}

impl StatusSnapshot {
    /// Preserve display values across an offline tray restart. These rows
    /// never enter the poll engine, its selector, or the alert detector.
    pub(crate) fn retain_readings(&mut self, previous: &Self, settings: &mini_display_core::Settings) {
        if !self.logged_out && self.accounts.is_empty() && self.link == "starting" {
            self.accounts = previous
                .accounts
                .iter()
                .filter(|old| {
                    settings
                        .accounts()
                        .any(|(dir, codex)| codex == old.provider && *dir == std::path::Path::new(&old.folder))
                })
                .cloned()
                .collect();
            for a in &mut self.accounts {
                if let Some(detail) = previous.usage.limits.get(&a.folder) {
                    self.usage.limits.insert(a.folder.clone(), detail.clone());
                }
                a.stale = true;
            }
        }
        for a in &mut self.accounts {
            if (self.logged_out && a.provider != Provider::Copilot)
                || a.read_at.is_some()
                || a.pct.is_some()
                || self.errors.iter().any(|e| e.dir == a.folder && !e.retrying)
            {
                continue;
            }
            let Some(old) = previous.accounts.iter().find(|r| r.folder == a.folder && r.provider == a.provider) else {
                continue;
            };
            if old.pct.is_none() && !old.unlimited() && !previous.usage.limits.contains_key(&a.folder) {
                continue;
            }
            a.copilot = old.copilot.clone();
            a.pct = old.pct;
            a.read_at = old.read_at;
            a.resets_at = old.resets_at;
            a.since = old.since;
            a.expected = old.expected;
            a.stale = true;
            if let Some(detail) = previous.usage.limits.get(&a.folder) {
                self.usage.limits.insert(a.folder.clone(), detail.clone());
            }
        }
    }

    /// The most restrictive exhausted limit wins over a healthy weekly
    /// meter. A weekly reading remains available separately on Usage.
    pub(crate) fn menu_row(&self, a: &AccountRowSnap, now: i64) -> AccountRowSnap {
        self.panel_meter(a, now).0
    }

    pub(crate) fn panel_meter(&self, a: &AccountRowSnap, now: i64) -> (AccountRowSnap, i64) {
        let mut row = a.clone();
        if let Some(limit) = self.session(a).filter(|w| {
            (w.reset.is_none_or(|end| end > now) || (a.stale && a.pct.is_none()))
                && (a.pct.is_none() || w.used >= 100 && (a.pct.is_some_and(|p| p < 100) || w.reset > a.resets_at))
        }) {
            row.pct = Some(limit.used);
            row.expected = limit.expected;
            row.resets_at = limit.reset;
            row.since = limit.since;
            row.runs_out = limit.pace.clone();
            row.samples = std::mem::take(&mut row.session_samples);
            return (row, 18_000);
        }
        (row, a.period())
    }

    /// The account has to be signed in to again. Retrying won't help.
    pub(crate) fn signed_out(&self, a: &AccountRowSnap) -> bool {
        self.errors.iter().any(|e| e.dir == a.folder && !e.retrying && e.message.starts_with("Signed out"))
    }

    fn session(&self, a: &AccountRowSnap) -> Option<&mini_display_core::summary::Limit> {
        self.usage.limits.get(&a.folder)?.other.iter().find(|l| l.name == "5-hour limit")
    }

    /// Give the engine the readings from before this start.
    pub(crate) fn seed(&self, engine: &mut mini_display_core::engine::Engine) {
        for a in &self.accounts {
            let folder = std::path::Path::new(&a.folder);
            if let Some((week, session)) = &a.restarts {
                engine.seed_restarts(folder, week, session);
                continue;
            }
            // The chart's points: enough for the first start after an update.
            let session = self.session(a).and_then(|l| l.reset);
            engine.seed_readings(folder, (&a.samples, a.resets_at), (&a.session_samples, session));
        }
    }

    /// Only successful, timestamped samples may extend a series. A menu
    /// heartbeat, an outage or a different account cannot manufacture a point.
    pub(crate) fn record_samples(&mut self, previous: Option<&Self>) {
        // Provider resets may wobble by a second as timestamps are rounded.
        // Match the tolerance used for the same windows in the spend history.
        let same_window =
            |before: Option<i64>, after: Option<i64>| before.zip(after).is_some_and(|(a, b)| a.abs_diff(b) < 120);
        for row in &mut self.accounts {
            let old =
                previous.and_then(|s| s.accounts.iter().find(|a| a.folder == row.folder && a.provider == row.provider));
            let session =
                self.usage.limits.get(&row.folder).and_then(|d| d.other.iter().find(|l| l.name == "5-hour limit"));
            let previous_session = old.and_then(|o| previous?.session(o));
            let last = row.read_at;
            let collect = |old_series: &[(i64, u32)],
                           old_sample: Option<(i64, u32)>,
                           used: Option<u32>,
                           reset: Option<i64>,
                           period: i64| {
                let Some(end) = reset else { return Vec::new() };
                let mut samples = old_series.to_vec();
                // Seed a pre-history installation with the last saved measurement.
                if samples.is_empty() {
                    samples.extend(old_sample);
                }
                let start = end.saturating_sub(period);
                samples.retain(|&(at, _)| at >= start && at < end);
                if let Some((at, pct)) = last.zip(used).filter(|(at, _)| !row.stale && (start..end).contains(at)) {
                    if samples.last().is_none_or(|&(t, _)| at > t) {
                        // Keep the first and last actual point in each of 168
                        // buckets. A week therefore costs at most 336 points.
                        let bucket = |t: i64| (t - start) * 168 / period;
                        if samples.len() >= 2 && bucket(samples[samples.len() - 2].0) == bucket(at) {
                            samples.pop();
                        }
                        samples.push((at, pct));
                    }
                }
                samples
            };
            let weekly = old.filter(|o| same_window(o.resets_at, row.resets_at));
            row.samples = collect(
                weekly.map_or(&[], |o| &o.samples),
                weekly.and_then(|o| o.read_at.zip(o.pct)),
                row.pct,
                row.resets_at,
                row.period(),
            );
            let short =
                old.filter(|_| same_window(previous_session.and_then(|l| l.reset), session.and_then(|l| l.reset)));
            row.session_samples = collect(
                short.map_or(&[], |o| &o.session_samples),
                short.and_then(|o| o.read_at.zip(previous_session.map(|l| l.used))),
                session.map(|l| l.used),
                session.and_then(|l| l.reset),
                18_000,
            );
        }
    }

    /// Build from the daemon's status.
    pub fn from_status(s: &Status, now: i64) -> Self {
        let (link, device_key, device_name, link_detail) = match &s.link {
            LinkState::Starting => ("starting", None, None, None),
            LinkState::NoAdapter(e) => ("no_adapter", None, None, Some(e.clone())),
            LinkState::Searching => ("searching", None, None, None),
            LinkState::Connecting => ("connecting", None, None, None),
            LinkState::Connected { key, name } => ("connected", Some(key.clone()), name.clone(), None),
        };
        let e = &s.engine;
        let reading = e.reading.as_ref();
        StatusSnapshot {
            updated_at: now,
            board_id: s.board_id.clone(),
            bluetooth: s.bluetooth,
            can_provision: s.can_provision,
            using_lan: s.using_lan,
            connections: s.connections.clone(),
            device_mini: s.connections.usb || s.using_lan || s.device.as_ref().is_some_and(|d| d.mini == 1),
            link: link.into(),
            device_key,
            device_name,
            link_detail,
            account: e.active_account.as_ref().map(|p| p.display().to_string()),
            menu_account: e.menu_account.as_ref().map(|p| p.display().to_string()),
            session_pct: reading.filter(|r| !r.no_session_limit()).map(|r| r.session_pct()),
            week_pct: reading.and_then(|r| r.week.as_ref()).map(|w| w.pct),
            window_started: reading.is_some_and(|r| r.window_started()),
            no_session_limit: reading.is_some_and(|r| r.no_session_limit()),
            read_at: e.age_secs.map(|a| now - a),
            stale: e.stale,
            logged_out: e.logged_out,
            errors: e
                .errors
                .iter()
                .map(|x| AccountError {
                    dir: x.dir.display().to_string(),
                    message: x.message.clone(),
                    retrying: x.retrying,
                })
                .collect(),
            attention: e.attention,
            activity: e.activity,
            sessions: e.sessions,
            hooks: e.hooks,
            claude: s.claude.as_ref().map(|p| p.display().to_string()),
            last_write_at: s.last_write_at,
            latest_firmware: None,
            device_firmware: None,
            tray: format!("{:?}", tray_state(s, now)),
            offline: e.offline,
            retry_at: e.retry_at,
            refresh_at: None,
            paused_until: e.paused_until,
            polling: e.polling,
            windowed: false,
            spend: reading.is_some_and(|r| r.meter_kind() == mini_display_core::usage::MeterKind::Spend),
            provider: reading.map(|r| r.provider).unwrap_or_default(),
            device_env: if s.connections.usb || s.using_lan {
                Some("waveshare_amoled_216".into())
            } else {
                s.device.as_ref().map(|d| d.env.clone())
            },
            device_ver: s
                .connections
                .usb_ver
                .clone()
                .or_else(|| s.connections.wifi_ver.clone())
                .or_else(|| s.device.as_ref().map(|d| d.ver.clone())),
            device_ota: s.device.as_ref().map(mini_display_ble::DeviceInfo::can_update),
            device_ota_slot: s.device.as_ref().map(|d| d.ota_slot),
            firmware_update: s.firmware_update.as_ref().map(|u| UpdateSnapshot::from_update(s.firmware_update_id, u)),
            usage: e.usage.clone(),
            accounts: e
                .accounts
                .iter()
                .map(|a| AccountRowSnap {
                    folder: a.folder.display().to_string(),
                    label: a.label.clone(),
                    pct: a.pct,
                    expected: a.expected,
                    resets_at: a.resets_at,
                    since: a.since,
                    runs_out: a.runs_out.clone(),
                    in_use: a.in_use,
                    provider: a.provider,
                    copilot: None,
                    read_at: a.read_at,
                    stale: a.stale,
                    samples: Vec::new(),
                    session_samples: Vec::new(),
                    restarts: Some(a.restarts.clone()),
                })
                .collect(),
            chats: e
                .chats
                .iter()
                .map(|c| ChatSnap {
                    agent: c.agent.clone(),
                    icon_png: c.icon_png.clone(),
                    episode: c.episode.clone(),
                    activity: c.activity.clone(),
                    project: c.project.clone(),
                    workspace: c.workspace.clone(),
                    title: c.title.clone(),
                    since: c.since,
                    hidden: c.hidden,
                })
                .collect(),
            desk: e.desk.shown().map(|d| d.word().to_owned()),
            desk_pending: matches!(e.desk, mini_display_core::desk::DeskView::Pending(_)),
            desk_failed: matches!(e.desk, mini_display_core::desk::DeskView::Failed(_)),
            night: e.night,
        }
    }

    /// Seconds since the numbers were read.
    pub fn age(&self, now: i64) -> Option<i64> {
        self.read_at.map(|t| (now - t).max(0))
    }

    /// Equal apart from `updated_at`.
    pub fn same_content(&self, other: &StatusSnapshot) -> bool {
        StatusSnapshot { updated_at: 0, ..self.clone() } == StatusSnapshot { updated_at: 0, ..other.clone() }
    }

    /// Use for captions only. Delivery, setup and update checks use actual receipts.
    pub fn displayed_link(&self) -> Option<&'static str> {
        self.connected_over().map(|path| if self.connections.wifi_handover { "Wi-Fi" } else { path })
    }

    /// A background reconnect cannot mask a route that still carries data.
    pub fn connected_over(&self) -> Option<&'static str> {
        if self.using_lan {
            Some("Wi-Fi")
        } else if self.connections.usb {
            Some("USB")
        } else if self.bluetooth {
            Some("Bluetooth")
        } else if self.connections.wifi {
            Some("Wi-Fi")
        } else if self.link == "connected" {
            Some("Bluetooth")
        } else {
            None
        }
    }

    /// The tray process is alive (the file was refreshed recently).
    pub fn alive(&self, now: i64) -> bool {
        now - self.updated_at <= STATUS_ALIVE_SECS
    }

    /// Parsed tray state.
    pub fn tray_state(&self) -> TrayState {
        match self.tray.as_str() {
            "Connected" => TrayState::Connected,
            "Stale" => TrayState::Stale,
            "AuthError" => TrayState::AuthError,
            "Attention" => TrayState::Attention,
            _ => TrayState::Searching,
        }
    }

    /// A matching Mini Display bundle is the only source of an update.
    pub fn update_available(&self) -> Option<&str> {
        let version = crate::board_software::available_version(self.device_env.as_deref())?;
        let have = self.device_ver.as_deref().or(self.device_firmware.as_deref())?;
        board_offer(version, have).then_some(version)
    }
}

pub(crate) fn board_offer(candidate: &str, have: &str) -> bool {
    use crate::board_software::valid_version;
    if !valid_version(candidate) {
        return false;
    }
    let have = have.strip_prefix("mini-").unwrap_or(have).trim_start_matches(['v', 'V']);
    have.starts_with(|c: char| c.is_ascii_digit()) && mini_display_flash::manifest::is_newer(&candidate[5..], have)
}

/// Attention wins, then auth, then the link, then freshness.
pub fn tray_state(s: &Status, now: i64) -> TrayState {
    if s.engine.attention {
        return TrayState::Attention;
    }
    if s.engine.logged_out {
        return TrayState::AuthError;
    }
    if !matches!(s.link, LinkState::Connected { .. }) {
        return TrayState::Searching;
    }
    let fresh = s.last_write_at.is_some_and(|t| now - t <= DATA_FRESH_SECS);
    if s.engine.stale || s.engine.reading.is_none() || !fresh {
        TrayState::Stale
    } else {
        TrayState::Connected
    }
}

/// Write atomically (tmp + rename).
pub fn write_status(paths: &Paths, snap: &StatusSnapshot) -> io::Result<()> {
    fs::create_dir_all(&paths.state_dir)?;
    write_json(status_file(paths), snap)
}

pub(crate) fn write_json(path: PathBuf, data: &impl Serialize) -> io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec(data).map_err(io::Error::other)?)?;
    fs::rename(tmp, path)
}

/// The live IPC file goes away on a clean quit. Preserve just the metering
/// history, without chat text, device state or a live process timestamp.
pub(crate) fn save_readings(paths: &Paths, snap: &StatusSnapshot) -> io::Result<()> {
    fs::create_dir_all(&paths.state_dir)?;
    write_json(paths.state_dir.join("last-readings.json"), &(&snap.accounts, &snap.usage.limits))
}

/// A crash leaves a newer snapshot than the last clean quit.
pub(crate) fn previous_readings(paths: &Paths) -> Option<StatusSnapshot> {
    read_status(paths).or_else(|| {
        let bytes = fs::read(paths.state_dir.join("last-readings.json")).ok()?;
        let (accounts, limits) = serde_json::from_slice(&bytes).ok()?;
        Some(StatusSnapshot {
            accounts,
            usage: mini_display_core::summary::UsageSummary { limits, ..Default::default() },
            ..Default::default()
        })
    })
}

/// Read the latest snapshot (None when missing or unreadable).
pub fn read_status(paths: &Paths) -> Option<StatusSnapshot> {
    let mut snap: StatusSnapshot = serde_json::from_slice(&fs::read(status_file(paths)).ok()?).ok()?;
    // Older tray versions write upstream tags. Never surface one, even
    // while the tray is restarting or the previous status file is fresh.
    snap.latest_firmware = crate::board_software::available_version(snap.device_env.as_deref()).map(str::to_owned);
    Some(snap)
}

/// Requests a window sends to the tray process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppCommand {
    /// Poll `/usage` now.
    Refresh,
    /// Drop the BLE link and look again.
    Reconnect,
    /// Reopen the links after a USB install without showing a manual retry.
    AfterFlash,
    /// Confirmed reset over USB.
    BoardReset(String),
    /// Request a factory reset on this exact board.
    FactoryReset(String),
    /// Retry connecting to the saved Wi-Fi profile.
    RetryWifi,
    /// Forget the cached device address, then look again.
    Forget,
    /// Open the app window on a page (see [`crate::Page::parse`]).
    Open(String),
    /// Re-run the firmware update check now.
    CheckUpdate,
    /// The config file changed: re-read it now, not at the next periodic
    /// re-read, so a device setting reaches the device at once.
    SettingsChanged,
    /// Send the firmware in [`firmware_request_file`] to the board over
    /// Bluetooth.
    FirmwareUpdate,
    /// Stop that update.
    CancelFirmwareUpdate,
    /// Switch Desk Status (`here`, `phone` or `away`).
    SetDesk(String),
    /// Hide a waiting chat (its episode id) on the board and in the app.
    HideChat(String),
    /// Stop the daemon and exit.
    Quit,
}

pub(crate) fn valid_board_id(id: &str) -> bool {
    id.len() == 17 && id.bytes().enumerate().all(|(i, b)| if i % 3 == 2 { b == b':' } else { b.is_ascii_hexdigit() })
}

impl AppCommand {
    /// Wire form, one line.
    pub fn encode(&self) -> String {
        match self {
            AppCommand::Refresh => "refresh".into(),
            AppCommand::RetryWifi => "retry-wifi".into(),
            AppCommand::Reconnect => "reconnect".into(),
            AppCommand::AfterFlash => "after-flash".into(),
            AppCommand::FactoryReset(id) => format!("factory-reset {id}"),
            AppCommand::BoardReset(id) => format!("board-reset {id}"),
            AppCommand::Forget => "forget".into(),
            AppCommand::Open(w) => format!("open {w}"),
            AppCommand::CheckUpdate => "check-update".into(),
            AppCommand::SettingsChanged => "settings-changed".into(),
            AppCommand::FirmwareUpdate => "firmware-update".into(),
            AppCommand::CancelFirmwareUpdate => "cancel-firmware-update".into(),
            AppCommand::SetDesk(d) => format!("desk {d}"),
            AppCommand::HideChat(id) => format!("hide-chat {id}"),
            AppCommand::Quit => "quit".into(),
        }
    }

    /// Parse one line.
    pub fn decode(line: &str) -> Option<Self> {
        let mut it = line.split_whitespace();
        Some(match (it.next()?, it.next()) {
            ("refresh", None) => AppCommand::Refresh,
            ("retry-wifi", None) => AppCommand::RetryWifi,
            ("reconnect", None) => AppCommand::Reconnect,
            ("after-flash", None) => AppCommand::AfterFlash,
            ("factory-reset", Some(id)) if valid_board_id(id) => AppCommand::FactoryReset(id.to_owned()),
            ("board-reset", Some(id)) if valid_board_id(id) => AppCommand::BoardReset(id.to_owned()),
            ("forget", None) => AppCommand::Forget,
            ("open", Some(w)) if crate::Page::parse(w).is_some() => AppCommand::Open(w.to_owned()),
            ("check-update", None) => AppCommand::CheckUpdate,
            ("settings-changed", None) => AppCommand::SettingsChanged,
            ("firmware-update", None) => AppCommand::FirmwareUpdate,
            ("cancel-firmware-update", None) => AppCommand::CancelFirmwareUpdate,
            ("desk", Some(d)) if mini_display_core::desk::Desk::parse(d).is_some() => {
                AppCommand::SetDesk(d.to_ascii_lowercase())
            }
            ("hide-chat", Some(id)) if id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit()) => {
                AppCommand::HideChat(id.to_owned())
            }
            ("quit", None) => AppCommand::Quit,
            _ => return None,
        })
    }
}

/// Append a command for the tray process.
pub fn send_command(paths: &Paths, cmd: &AppCommand) -> io::Result<()> {
    append_line(paths, &commands_file(paths), &cmd.encode())?;
    unsafe extern "C" {
        fn md_command_written();
    }
    // SAFETY: the notification has no payload or lifetime requirements.
    unsafe { md_command_written() };
    Ok(())
}

/// Writers and the reader of the command files take turns. Without it a line
/// written between the reader's read and its removal is lost, and with it a
/// one-time order such as cancelling an update.
fn command_turn(paths: &Paths) -> io::Result<ProcessLock> {
    fs::create_dir_all(&paths.state_dir)?;
    let f =
        fs::OpenOptions::new().create(true).truncate(false).write(true).open(paths.state_dir.join("commands.lock"))?;
    f.lock()?;
    Ok(ProcessLock(f))
}

fn append_line(paths: &Paths, file: &std::path::Path, line: &str) -> io::Result<()> {
    let _turn = command_turn(paths)?;
    let mut f = fs::OpenOptions::new().create(true).append(true).open(file)?;
    writeln!(f, "{line}")
}

fn take_lines(paths: &Paths, file: &std::path::Path) -> String {
    // Checked on every tick, and nearly always empty.
    if !fs::metadata(file).is_ok_and(|m| m.len() > 0) {
        return String::new();
    }
    let take = || -> io::Result<String> {
        let _turn = command_turn(paths)?;
        let mut f = fs::OpenOptions::new().read(true).write(true).open(file)?;
        let mut text = String::new();
        io::Read::read_to_string(&mut f, &mut text)?;
        // Emptied before anything is carried out: never twice.
        f.set_len(0)?;
        Ok(text)
    };
    take().unwrap_or_default()
}

/// Take every pending command.
pub fn take_commands(paths: &Paths) -> Vec<AppCommand> {
    take_lines(paths, &commands_file(paths)).lines().filter_map(AppCommand::decode).collect()
}

/// `<state>/app.lock`: held for the life of the process that runs the daemon.
pub fn lock_file(paths: &Paths) -> PathBuf {
    paths.state_dir.join("app.lock")
}

/// A helper process launched on another thread can briefly inherit this file
/// before exec. Release explicitly so closing a window or tray takes effect
/// immediately even if that helper still has a duplicate descriptor.
pub struct ProcessLock(pub(crate) fs::File);

impl Drop for ProcessLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn acquire_lock(paths: &Paths, name: PathBuf) -> io::Result<Option<ProcessLock>> {
    fs::create_dir_all(&paths.state_dir)?;
    let f = fs::OpenOptions::new().create(true).truncate(false).write(true).open(name)?;
    match f.try_lock() {
        Ok(()) => Ok(Some(ProcessLock(f))),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}

/// Hold for the lifetime of the tray or daemon. None means another owns it.
pub fn acquire_instance_lock(paths: &Paths) -> io::Result<Option<ProcessLock>> {
    acquire_lock(paths, lock_file(paths))
}

/// `<state>/window-commands`.
pub fn window_commands_file(paths: &Paths) -> PathBuf {
    paths.state_dir.join("window-commands")
}

/// `<state>/window.lock`: held by the app window process.
pub fn window_lock_file(paths: &Paths) -> PathBuf {
    paths.state_dir.join("window.lock")
}

/// Ask the running window process to come to the front on `page`.
pub fn send_window_command(paths: &Paths, page: crate::Page) -> io::Result<()> {
    append_line(paths, &window_commands_file(paths), &format!("show {}", page.command()))
}

/// Take every pending `show <page>`.
pub fn take_window_commands(paths: &Paths) -> Vec<crate::Page> {
    let text = take_lines(paths, &window_commands_file(paths));
    text.lines().filter_map(|l| l.strip_prefix("show ")).filter_map(|p| crate::Page::parse(p.trim())).collect()
}

/// Take the window lock. `Ok(None)`: a window process is already running
/// (send it a [`send_window_command`] instead). Keep the file open.
pub fn acquire_window_lock(paths: &Paths) -> io::Result<Option<ProcessLock>> {
    acquire_lock(paths, window_lock_file(paths))
}

/// Whether some process has the app window open (holds the window lock).
pub fn window_open_elsewhere(paths: &Paths) -> bool {
    matches!(acquire_window_lock(paths), Ok(None))
}

/// What the device last told us about its firmware.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirmwareRecord {
    /// PlatformIO env.
    pub env: String,
    /// Version.
    pub ver: String,
}

/// Remember the device's env and version (after a flash or an `info` probe).
pub fn save_firmware_record(paths: &Paths, rec: &FirmwareRecord) -> io::Result<()> {
    fs::create_dir_all(&paths.cache_dir)?;
    fs::write(firmware_record_file(paths), serde_json::to_vec(rec).map_err(io::Error::other)?)
}

/// The remembered firmware, if any.
pub fn load_firmware_record(paths: &Paths) -> Option<FirmwareRecord> {
    serde_json::from_slice(&fs::read(firmware_record_file(paths)).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readings_survive_a_restart_but_never_cross_windows_or_accounts() {
        use mini_display_core::runs_out::WEEK_SECS;
        let snap = |at, used| StatusSnapshot {
            accounts: vec![AccountRowSnap {
                folder: "a".into(),
                pct: Some(used),
                read_at: Some(at),
                resets_at: Some(WEEK_SECS),
                ..Default::default()
            }],
            ..Default::default()
        };
        let old = snap(7, 1);
        let mut next = snap(8, 2);
        next.record_samples(Some(&old));
        assert_eq!(next.accounts[0].samples, [(7, 1), (8, 2)]);
        let saved: StatusSnapshot = serde_json::from_slice(&serde_json::to_vec(&next).unwrap()).unwrap();
        let mut stale = snap(9, 2);
        stale.accounts[0].stale = true;
        stale.record_samples(Some(&saved));
        assert_eq!(stale.accounts[0].samples, saved.accounts[0].samples);
        let mut fresh = snap(3700, 4);
        fresh.record_samples(Some(&stale));
        assert_eq!(fresh.accounts[0].samples, [(7, 1), (8, 2), (3700, 4)]);
        let mut changed = snap(3701, 3);
        changed.accounts[0].resets_at = Some(WEEK_SECS - 1);
        changed.record_samples(Some(&fresh));
        assert_eq!(changed.accounts[0].samples, [(7, 1), (8, 2), (3700, 4), (3701, 3)]);
        changed.accounts[0].resets_at = Some(WEEK_SECS + 300);
        changed.record_samples(Some(&fresh));
        assert_eq!(changed.accounts[0].samples, [(3701, 3)]);
        let mut other = snap(3702, 4);
        other.accounts[0].provider = Provider::Codex;
        other.record_samples(Some(&fresh));
        assert_eq!(other.accounts[0].samples, [(3702, 4)]);
    }

    #[test]
    fn history_keeps_actual_endpoints_and_bounds_every_hour() {
        let mut old = StatusSnapshot::default();
        for i in 0..(168 * 4) {
            let mut next = StatusSnapshot {
                accounts: vec![AccountRowSnap {
                    resets_at: Some(604800),
                    read_at: Some(i * 900),
                    pct: Some((i / 10) as u32),
                    ..Default::default()
                }],
                ..Default::default()
            };
            next.record_samples(Some(&old));
            old = next;
        }
        let series = &old.accounts[0].samples;
        assert_eq!(series.len(), 336);
        assert_eq!(series[..3], [(0, 0), (2700, 0), (3600, 0)]);
        assert_eq!(series[335], (603900, 67));
    }

    #[test]
    fn offline_restart_only_keeps_known_values_for_matching_profiles() {
        let settings = mini_display_core::Settings::from_config(
            &mini_display_core::ConfigFile::parse("config_dirs = /h/p"),
            &Paths::under(std::path::Path::new("/h")),
            None,
        );
        let mut old = StatusSnapshot::default();
        for name in ["/h/p", "/h/removed"] {
            old.accounts.push(AccountRowSnap {
                folder: name.into(),
                read_at: Some(100),
                pct: Some(99),
                ..Default::default()
            });
        }
        let mut startup = StatusSnapshot { link: "starting".into(), ..Default::default() };
        startup.retain_readings(&old, &settings);
        assert_eq!(startup.accounts.len(), 1);
        let mut first = StatusSnapshot {
            accounts: vec![AccountRowSnap { folder: "/h/p".into(), ..Default::default() }],
            ..Default::default()
        };
        let mut missed = first.clone();
        missed.retain_readings(&startup, &settings);
        let row = &missed.accounts[0];
        assert_eq!((row.pct, row.read_at, row.stale), (Some(99), Some(100), true));
        first.accounts[0].provider = Provider::Codex;
        first.retain_readings(&startup, &settings);
        assert_eq!(first.accounts[0].pct, None);
        first.accounts[0].provider = Provider::Claude;
        first.logged_out = true;
        first.retain_readings(&startup, &settings);
        assert_eq!(first.accounts[0].pct, None);
        first.logged_out = false;
        first.accounts[0].pct = Some(0);
        first.retain_readings(&startup, &settings);
        assert_eq!(first.accounts[0].pct, Some(0));
    }

    #[test]
    fn window_open_elsewhere_follows_the_lock() {
        let dir = std::env::temp_dir().join(format!("mini-display-winlock-{}", std::process::id()));
        let paths = Paths::under(&dir);
        assert!(!window_open_elsewhere(&paths));
        let held = acquire_window_lock(&paths).unwrap().expect("free");
        assert!(window_open_elsewhere(&paths));
        // A child started on another thread can briefly share the descriptor.
        let inherited = held.0.try_clone().unwrap();
        drop(held);
        assert!(!window_open_elsewhere(&paths));
        drop(inherited);
        let _ = fs::remove_dir_all(dir);
    }
    use mini_display_core::usage::{SessionLimit, UsageReading, Window};
    use mini_display_core::EngineStatus;

    #[test]
    fn old_daemon_search_flags_are_not_handshake_receipts() {
        let old = serde_json::json!({"wifi_pending":true,"ble_pending":true,"usb_pending":true});
        let s = StatusSnapshot {
            link: "searching".into(),
            connections: serde_json::from_value(old).unwrap(),
            ..Default::default()
        };
        assert!(!s.connections.wifi_connecting && !s.connections.ble_connecting);
        assert_eq!(s.displayed_link(), None);
    }

    #[test]
    fn standby_search_does_not_hide_an_answering_link() {
        let mut s = StatusSnapshot { link: "searching".into(), ..Default::default() };
        s.connections.ble_connecting = true;
        assert_eq!(s.connected_over(), None);
        s.connections.wifi = true;
        assert_eq!(s.connected_over(), Some("Wi-Fi"));
        s.connections.usb = true;
        assert_eq!(s.connected_over(), Some("USB"));
        s.connections.wifi_handover = true;
        assert_eq!(s.displayed_link(), Some("Wi-Fi"));
        assert_eq!(s.connected_over(), Some("USB"));
        s.connections.wifi_handover = false;
        assert_eq!(s.displayed_link(), Some("USB"));
        s.using_lan = true;
        assert_eq!(s.connected_over(), Some("Wi-Fi"));
    }

    fn status(link: LinkState, reading: bool, last_write: Option<i64>) -> Status {
        Status {
            link,
            engine: EngineStatus {
                reading: reading.then(|| UsageReading {
                    session: Some(Window { pct: 3, resets_at: None }),
                    week: Some(Window { pct: 12, resets_at: None }),
                    ..Default::default()
                }),
                ..Default::default()
            },
            last_write_at: last_write,
            ..Default::default()
        }
    }

    #[test]
    fn wifi_without_ble_info_still_has_mini_controls() {
        let mut daemon = status(connected(), false, None);
        daemon.using_lan = true;
        let snap = StatusSnapshot::from_status(&daemon, 123);
        assert!(snap.using_lan && snap.device_mini);
    }

    fn connected() -> LinkState {
        LinkState::Connected { key: "AA:BB".into(), name: Some("Mini Display".into()) }
    }

    #[test]
    fn tray_state_priorities() {
        let now = 1_000;
        assert_eq!(tray_state(&status(connected(), true, Some(now - 10)), now), TrayState::Connected);
        assert_eq!(tray_state(&status(connected(), true, Some(now - 91)), now), TrayState::Stale);
        assert_eq!(tray_state(&status(connected(), false, Some(now)), now), TrayState::Stale);
        assert_eq!(tray_state(&status(LinkState::Searching, true, Some(now)), now), TrayState::Searching);
        let mut s = status(connected(), true, Some(now));
        s.engine.logged_out = true;
        assert_eq!(tray_state(&s, now), TrayState::AuthError);
        s.engine.attention = true;
        assert_eq!(tray_state(&s, now), TrayState::Attention);
    }

    #[test]
    fn account_error_reads_old_pairs() {
        let old: Vec<AccountError> = serde_json::from_str(r#"[["/h/.claude","Not logged in."]]"#).unwrap();
        assert_eq!(
            old[0],
            AccountError { dir: "/h/.claude".into(), message: "Not logged in.".into(), retrying: false }
        );
        let e = AccountError { dir: "/d".into(), message: "m".into(), retrying: true };
        let back: AccountError = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(back, e);
    }

    #[test]
    fn clean_quit_keeps_only_readings_without_reporting_a_live_tray() {
        let dir = std::env::temp_dir().join(format!("mini-display-readings-{}", std::process::id()));
        let paths = Paths::under(&dir);
        let mut saved = StatusSnapshot {
            updated_at: 1_000,
            accounts: vec![AccountRowSnap {
                folder: "a".into(),
                samples: vec![(300, 1), (500, 2)],
                ..Default::default()
            }],
            desk: Some("here".into()),
            ..Default::default()
        };
        saved.usage.limits.entry("a".into()).or_default().plan = Some("Pro".into());
        save_readings(&paths, &saved).unwrap();
        assert!(read_status(&paths).is_none());
        let restored = previous_readings(&paths).unwrap();
        assert_eq!(restored.accounts, saved.accounts);
        assert_eq!(restored.usage.limits, saved.usage.limits);
        assert_eq!(restored.desk, None);
        assert!(!restored.alive(1000));
        saved.accounts[0].samples.push((900, 3));
        write_status(&paths, &saved).unwrap();
        assert_eq!(previous_readings(&paths).unwrap().accounts, saved.accounts);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn snapshot_roundtrip() {
        let dir = std::env::temp_dir().join(format!("mini-display-ipc-{}", std::process::id()));
        let paths = Paths::under(&dir);
        let snap = StatusSnapshot::from_status(&status(connected(), true, Some(990)), 1_000);
        assert_eq!(snap.tray_state(), TrayState::Connected);
        assert_eq!((snap.session_pct, snap.week_pct), (Some(3), Some(12)));
        write_status(&paths, &snap).unwrap();
        let back = read_status(&paths).unwrap();
        assert_eq!(back, snap);
        assert!(back.alive(1_003));
        assert!(!back.alive(1_000 + STATUS_ALIVE_SECS + 1));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn no_session_limit_has_no_session_meter() {
        let mut s = status(connected(), true, Some(990));
        let r = s.engine.reading.as_mut().unwrap();
        (r.session, r.session_limit) = (None, SessionLimit::Absent);
        let snap = StatusSnapshot::from_status(&s, 1_000);
        assert!(snap.no_session_limit);
        assert_eq!((snap.session_pct, snap.week_pct), (None, Some(12)));
        // A snapshot from before the field: an ordinary account.
        let mut old = serde_json::to_value(&snap).unwrap();
        old.as_object_mut().unwrap().remove("no_session_limit");
        assert!(!serde_json::from_value::<StatusSnapshot>(old).unwrap().no_session_limit);
    }

    #[test]
    fn a_bluetooth_update_reaches_the_window() {
        let info = mini_display_ble::DeviceInfo::parse(
            br#"{"env":"waveshare_amoled_216","ver":"v1.9.0","ota":3342336,"otav":1}"#,
        );
        let mut s = status(connected(), true, None);
        s.device = info;
        s.firmware_update = Some(FirmwareUpdate::Sending { version: "v1.10.0".into(), done: 512, total: 2048 });
        s.firmware_update_id = 42;
        let snap = StatusSnapshot::from_status(&s, 1000);
        assert_eq!(snap.device_env.as_deref(), Some("waveshare_amoled_216"));
        assert_eq!(snap.device_ver.as_deref(), Some("v1.9.0"));
        assert_eq!(snap.device_ota, Some(true));
        let u = snap.firmware_update.clone().unwrap();
        assert_eq!((u.id, u.state.as_str(), u.fraction()), (42, "sending", 0.25));
        assert!(u.running());
        let back: StatusSnapshot = serde_json::from_slice(&serde_json::to_vec(&snap).unwrap()).unwrap();
        assert_eq!(back, snap);

        s.firmware_update = Some(FirmwareUpdate::Failed { version: "v1.10.0".into(), error: "nope".into(), at: 1 });
        let u = StatusSnapshot::from_status(&s, 1000).firmware_update.unwrap();
        assert_eq!((u.state.as_str(), u.error.as_deref(), u.running()), ("failed", Some("nope"), false));
        s.device = None;
        assert_eq!(StatusSnapshot::from_status(&s, 1000).device_ota, None, "unknown, not USB-only");

        let dir = std::env::temp_dir().join(format!("mini-display-fwreq-{}", std::process::id()));
        let paths = Paths::under(&dir);
        assert_eq!(load_firmware_request(&paths), None);
        let req = FirmwareRequest {
            wifi_board: None,
            developer: false,
            env: "waveshare_amoled_216".into(),
            version: "v1.10.0".into(),
            sha256: "00".into(),
            id: 7,
        };
        save_firmware_request(&paths, &req).unwrap();
        assert_eq!(load_firmware_request(&paths), Some(req), "the bundle identifiers survive");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn commands_roundtrip_and_take() {
        let dir = std::env::temp_dir().join(format!("mini-display-cmd-{}", std::process::id()));
        let paths = Paths::under(&dir);
        let cmds = [
            AppCommand::Refresh,
            AppCommand::Reconnect,
            AppCommand::AfterFlash,
            AppCommand::RetryWifi,
            AppCommand::Open("hooks".into()),
            AppCommand::FactoryReset("11:22:33:44:55:66".into()),
            AppCommand::BoardReset("11:22:33:44:55:66".into()),
            AppCommand::Forget,
            AppCommand::SettingsChanged,
            AppCommand::FirmwareUpdate,
            AppCommand::CancelFirmwareUpdate,
            AppCommand::SetDesk("phone".into()),
            AppCommand::HideChat("a1b2c3d4".into()),
            AppCommand::Quit,
        ];
        for c in &cmds {
            assert_eq!(AppCommand::decode(&c.encode()).as_ref(), Some(c));
            send_command(&paths, c).unwrap();
        }
        assert_eq!(AppCommand::decode("open nowhere"), None);
        assert_eq!(AppCommand::decode("rm -rf"), None);
        assert_eq!(AppCommand::decode("desk lunch"), None);
        assert_eq!(AppCommand::decode("hide-chat ../../x"), None);
        assert_eq!(take_commands(&paths), cmds.to_vec());
        assert!(take_commands(&paths).is_empty());
        // Nothing is lost while one side writes and the other takes.
        let mut taken = 0;
        std::thread::scope(|s| {
            let writers: Vec<_> = (0..4)
                .map(|_| {
                    s.spawn(|| (0..100).for_each(|_| send_command(&paths, &AppCommand::CancelFirmwareUpdate).unwrap()))
                })
                .collect();
            while !writers.iter().all(|w| w.is_finished()) {
                taken += take_commands(&paths).len();
            }
        });
        assert_eq!(taken + take_commands(&paths).len(), 400);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn window_commands_and_lock() {
        let dir = std::env::temp_dir().join(format!("mini-display-win-{}", std::process::id()));
        let paths = Paths::under(&dir);
        let detail = crate::Page::detail("/h/Orca profile");
        send_window_command(&paths, detail).unwrap();
        assert_eq!(take_window_commands(&paths), [detail]);
        send_window_command(&paths, crate::Page::Accounts).unwrap();
        send_window_command(&paths, crate::Page::Flash).unwrap();
        assert_eq!(take_window_commands(&paths), [crate::Page::Accounts, crate::Page::Flash]);
        assert!(take_window_commands(&paths).is_empty());
        let first = acquire_window_lock(&paths).unwrap();
        assert!(first.is_some());
        assert!(acquire_window_lock(&paths).unwrap().is_none());
        drop(first);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn instance_lock_is_exclusive() {
        let dir = std::env::temp_dir().join(format!("mini-display-lock-{}", std::process::id()));
        let paths = Paths::under(&dir);
        let first = acquire_instance_lock(&paths).unwrap();
        assert!(first.is_some());
        assert!(acquire_instance_lock(&paths).unwrap().is_none());
        let inherited = first.as_ref().unwrap().0.try_clone().unwrap();
        drop(first);
        assert!(acquire_instance_lock(&paths).unwrap().is_some());
        drop(inherited);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn legacy_ota_request_with_a_file_is_rejected() {
        let old = serde_json::json!({"id":1,"image":"/tmp/old.bin","version":"v2.8.0","env":"waveshare_amoled_216","sha256":"00"});
        assert!(serde_json::from_value::<FirmwareRequest>(old).is_err());
    }

    #[test]
    fn stock_tags_never_offer_updates_to_mini_boards() {
        for candidate in ["v2.8.0", "v99.0.0", "99.0.0", "mini-2.8.0", "mini-2.9.0", "dev"] {
            assert!(!board_offer(candidate, "mini-2.9.0"), "{candidate}");
        }
        assert!(board_offer("mini-2.9.1", "mini-2.9.0"));
        assert!(board_offer("mini-2.9.0", "v2.8.0"));
        assert!(!board_offer("mini-2.9.0", "dev"));
    }

    #[test]
    fn stale_official_release_file_and_snapshot_are_ignored() {
        let root = std::env::temp_dir().join(format!("mini-update-cache-{}", std::process::id()));
        let paths = Paths::under(&root);
        fs::create_dir_all(&paths.cache_dir).unwrap();
        fs::create_dir_all(&paths.state_dir).unwrap();
        fs::write(paths.cache_dir.join("latest-release"), "v2.8.0").unwrap();
        write_status(
            &paths,
            &StatusSnapshot {
                device_env: Some("waveshare_amoled_216".into()),
                device_ver: Some("mini-2.9.0".into()),
                latest_firmware: Some("v2.8.0".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let s = read_status(&paths).unwrap();
        assert_eq!(s.latest_firmware.as_deref(), crate::board_software::available_version(s.device_env.as_deref()));
        assert_ne!(s.latest_firmware.as_deref(), Some("v2.8.0"));
        assert_ne!(s.update_available(), Some("v2.8.0"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_extra_reset_survives_a_restart_without_dating_it_again() {
        use mini_display_core::{config::ConfigFile, engine::Engine, Settings};
        let settings = Settings::from_config(
            &ConfigFile::parse("config_dirs = /w\n"),
            &Paths::under(std::path::Path::new("/h")),
            None,
        );
        let (minute, end) = (60, 48 * 3600);
        let series = [(1, 100), (5, 1), (11, 2), (45, 80)].map(|(m, p)| (m * minute, p));
        let mut week = Restart::default();
        series.iter().for_each(|&(at, p)| week.observe(at, p, Some(end)));
        let mut row = AccountRowSnap {
            folder: "/w".into(),
            resets_at: Some(end),
            // All that the chart keeps of that hour.
            samples: vec![series[0], series[3]],
            ..Default::default()
        };
        let since = |row: &AccountRowSnap| {
            let row = serde_json::from_slice(&serde_json::to_vec(row).unwrap()).unwrap();
            let mut e = Engine::new(settings.clone());
            StatusSnapshot { accounts: vec![row], ..Default::default() }.seed(&mut e);
            e.status(3600).accounts[0].restarts.0.since()
        };
        assert_eq!(since(&row), Some(minute), "an older version's file: as near as its points allow");
        row.restarts = Some((week, Restart::default()));
        assert_eq!(since(&row), Some(5 * minute));
    }
}
