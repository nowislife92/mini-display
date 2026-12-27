//! The daemon runtime: drives [`mini_display_core::Engine`] with real I/O
//! (the `claude` CLI, events.log, attention files, the BLE link).
//!
//! It runs on its own thread with a current-thread tokio runtime, so the GUI
//! event loop never shares a reactor with it. The UI talks to it through a
//! [`DaemonHandle`]: commands in, a [`Status`] snapshot out.

mod reconnect;
mod recovery;
use reconnect::{Feedback, Trigger};

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use mini_display_ble::{
    should_wake, AddressCache, Bluetooth, DeviceEvent, DeviceEvents, DeviceInfo, DeviceLink, LinkError, LinkOptions,
    Reconnect, Sighting, UpdateError, UpdateProgress, MAX_WRITE,
};
use mini_display_core::attention::AttentionInbox;
use mini_display_core::backoff;
use mini_display_core::board_v2::V2Kind;
use mini_display_core::codex::{self, CodexCache};
use mini_display_core::engine::{Outgoing, PollPlan};
use mini_display_core::events::EventTail;
use mini_display_core::platform::AppearanceWatch;
use mini_display_core::probe;
use mini_display_core::usage;
use mini_display_core::{unix_now, Engine, EngineStatus, HostClock, Paths, Settings, WriteKind};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

/// Loop tick: events reach the device within about this long.
const TICK: Duration = Duration::from_millis(500);
/// Config re-read interval (s).
const SETTINGS_EVERY: i64 = 5;
/// Connection check interval (s).
const LINK_CHECK_EVERY: i64 = 5;
/// How long a board that restarted into new firmware has to come back (s).
const UPDATE_RECONNECT_SECS: i64 = 120;
/// Until this long after DONE, a link to the old version may still be the
/// old firmware in the second before its restart (s).
const UPDATE_SETTLE_SECS: i64 = 20;
/// The new version counts as running once the board acked a payload and the
/// link stayed up this long after. The ack, not the write: the board keeps
/// the image only once a payload parses, and acks it after that, while a
/// write can succeed and still be dropped (sent before the link encrypted)
/// or fail to parse. Longer than the 6 s supervision timeout plus a link
/// check, so a board that crashes right after drops the link first (s).
const UPDATE_ACK_SETTLE_SECS: i64 = 20;
/// How long a finished or failed update stays in the status (s).
const UPDATE_SHOWN_SECS: i64 = 600;
/// Requests from the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Poll `/usage` now.
    RefreshNow,
    /// Drop the link and look for the device again (e.g. after pairing).
    Reconnect {
        /// Only owner-initiated retries show temporary progress.
        manual: bool,
    },
    /// Confirmed USB reset, scoped to the named BLE identity.
    BoardReset(String),
    /// Request a factory reset for a specific board.
    FactoryReset(String),
    /// Restart Wi-Fi discovery without disturbing the working link.
    RetryWifi,
    /// Forget the cached device address, then look again (after swapping boards).
    Forget,
    /// Re-read the config now (the window saved it), not at the next
    /// periodic re-read.
    ReloadSettings,
    /// Send an image on the requested wireless transport.
    UpdateFirmware(FirmwareRequest),
    /// Stop the update in progress.
    CancelFirmwareUpdate,
    /// Switch Desk Status (the app's switcher).
    SetDesk(mini_display_core::desk::Desk),
    /// Hide waiting chats (episode ids), from the app.
    HideChats(Vec<String>),
    /// Stop the daemon thread.
    Shutdown,
}

/// A versioned, explicit installation request. No caller-supplied paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirmwareRequest {
    /// Target the currently authenticated LAN owner session only.
    #[serde(default)]
    pub wifi_board: Option<String>,
    /// Explicit CLI request for a staged application partition.
    #[serde(default)]
    pub developer: bool,
    /// The board it was built for.
    pub env: String,
    /// Its release version.
    pub version: String,
    /// Digest of the embedded app partition, for cross-process version checks.
    pub sha256: String,
    /// Tells this request's progress apart from an earlier one's in the
    /// status (the window picks it; unix milliseconds).
    #[serde(default)]
    pub id: u64,
}

/// A firmware update over Bluetooth or Wi-Fi, as far as it has got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirmwareUpdate {
    /// Asking the board to start.
    Starting {
        /// The version being installed.
        version: String,
    },
    /// The board asks on its screen; waiting for someone to allow it there.
    Confirming {
        /// The version being installed.
        version: String,
    },
    /// Writing: `done` of `total` bytes are in the board's flash.
    Sending {
        /// The version being installed.
        version: String,
        /// Bytes written.
        done: u32,
        /// Image size.
        total: u32,
    },
    /// Every byte is in; the board checks the image.
    Verifying {
        /// The version being installed.
        version: String,
    },
    /// The board accepted it and restarts; waiting for it to reconnect
    /// with the new version.
    Restarting {
        /// The version being installed.
        version: String,
        /// Unix seconds it started restarting.
        since: i64,
        /// The board already ran `version` (see `Done`).
        reinstall: bool,
    },
    /// The board came back running `version`.
    Done {
        /// The version installed.
        version: String,
        /// Unix seconds.
        at: i64,
        /// The board ran `version` before the update too, so the version
        /// can't tell the new copy from a return to the old one: the result
        /// is only that it runs `version`.
        reinstall: bool,
    },
    /// It stopped.
    Failed {
        /// The version that was being installed.
        version: String,
        /// What to tell the user.
        error: String,
        /// Unix seconds.
        at: i64,
    },
}

impl FirmwareUpdate {
    /// Still going (no new update may start).
    pub fn running(&self) -> bool {
        !matches!(self, FirmwareUpdate::Done { .. } | FirmwareUpdate::Failed { .. })
    }
}

/// An account, its provider and when its week resets.
type HistoryKey = (PathBuf, mini_display_core::usage::Provider, Option<i64>);

/// Must the cost history be read again before its next turn? The reported
/// reset time wanders by seconds between polls, which moves no total.
fn histories_moved(old: &[HistoryKey], new: &[HistoryKey]) -> bool {
    old.len() != new.len()
        || old.iter().zip(new).any(|(a, b)| {
            (&a.0, a.1) != (&b.0, b.1)
                || match (a.2, b.2) {
                    (Some(a), Some(b)) => a.abs_diff(b) >= 120,
                    (a, b) => a != b,
                }
        })
}

/// Versions match, with or without a leading `v`.
fn same_version(a: &str, b: &str) -> bool {
    a.trim_start_matches(['v', 'V']) == b.trim_start_matches(['v', 'V'])
}

/// Where an update waiting for the board's restart stands, `now`: still
/// waiting (`None`), done, or failed. `info` is the connected board's INFO
/// (`None` while disconnected or when the read failed), `linked_at` when that
/// link came up, `acked_at` when the board first acked a payload over it.
/// `reinstall`: the board ran `version` before the update.
fn restart_check(
    version: &str,
    reinstall: bool,
    since: i64,
    now: i64,
    info: Option<&DeviceInfo>,
    linked_at: Option<i64>,
    acked_at: Option<i64>,
) -> Option<FirmwareUpdate> {
    let failed = |error: String| Some(FirmwareUpdate::Failed { version: version.to_owned(), error, at: now });
    match info {
        Some(i) if same_version(&i.ver, version) => {
            if now - since > UPDATE_RECONNECT_SECS && acked_at.is_none() {
                return failed("The updated board did not accept usage.".into());
            }
            let settled = acked_at.is_some_and(|a| now - a >= UPDATE_ACK_SETTLE_SECS);
            settled.then(|| FirmwareUpdate::Done { version: version.to_owned(), at: now, reinstall })
        }
        Some(i) if now - since >= UPDATE_SETTLE_SECS => {
            // It went back, or the update never reached its restart: either
            // way the old firmware runs.
            failed(format!("The update didn't take: the board still runs {}.", i.ver))
        }
        Some(_) => None,
        None if now - since > UPDATE_RECONNECT_SECS => failed(if linked_at.is_some() {
            "The board reconnected but didn't say which firmware it runs. Check the Device page.".into()
        } else {
            "The board hasn't reconnected since it restarted. If it stays dark or disconnected, turn it off and \
             on: it goes back to the firmware it had."
                .into()
        }),
        None => None,
    }
}

/// An update task the daemon is running.
struct UpdateRun {
    task: JoinHandle<Result<(), UpdateError>>,
    progress: Arc<Mutex<UpdateProgress>>,
    cancel: Arc<AtomicBool>,
    version: String,
    /// The board already runs `version`.
    reinstall: bool,
}

fn start_wifi(
    paths: &Paths,
    lan: &mini_display_ble::wifi::Lan,
    req: &FirmwareRequest,
) -> Result<(UpdateRun, crate::wifi_update::Trial), String> {
    let image = crate::wifi_update::resolve(paths, req, lan)?;
    let previous = lan.flash().ok_or("This board needs a USB update first.")?.running;
    let guard = crate::wifi_update::Trial::begin(&paths.state_dir, previous)?;
    let progress = Arc::new(Mutex::new(UpdateProgress::Starting));
    let cancel = Arc::new(AtomicBool::new(false));
    let rx = match lan.upload(image, req.env.clone(), progress.clone(), cancel.clone()) {
        Ok(rx) => rx,
        Err(e) => {
            guard.finish();
            return Err(e.to_string());
        }
    };
    let task = tokio::spawn(async move { rx.await.unwrap_or(Err(UpdateError::Wifi)) });
    let run = UpdateRun {
        task,
        progress,
        cancel,
        version: req.version.clone(),
        reinstall: lan.version().as_ref() == Some(&req.version),
    };
    Ok((run, guard))
}

/// Check a request against the link and start sending it.
fn start_update(link: Option<&DeviceLink>, req: &FirmwareRequest) -> Result<UpdateRun, String> {
    let link = link.ok_or("The board isn't connected over Bluetooth.")?;
    let updater = link.updater().ok_or(match link.info() {
        Some(i) if i.ota_slot > 0 => {
            "The board's firmware uses a newer update protocol. Update Mini Display on this \
                                      computer first, or install over USB."
        }
        _ => "This board's firmware can't be updated over Bluetooth.",
    })?;
    let reinstall = same_version(&updater.info().ver, &req.version);
    if updater.info().env != req.env {
        return Err(format!("This firmware is for {}, but the connected board is {}.", req.env, updater.info().env));
    }
    let image = crate::board_software::bundled()
        .and_then(|fw| fw.for_request(&req.env, &req.version, &req.sha256))
        .ok_or("The request does not match this build’s board software.")?;
    let progress = Arc::new(Mutex::new(UpdateProgress::Starting));
    let cancel = Arc::new(AtomicBool::new(false));
    let (p, c, env) = (progress.clone(), cancel.clone(), req.env.clone());
    log::info!("firmware update: sending {} ({} bytes) to the board", req.version, image.len());
    let task = tokio::spawn(async move {
        updater
            .run(
                image,
                &env,
                |u| {
                    if let Ok(mut g) = p.lock() {
                        *g = u;
                    }
                },
                &c,
            )
            .await
    });
    Ok(UpdateRun { task, progress, cancel, version: req.version.clone(), reinstall })
}

/// The BLE side, for the tray's status dot.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum LinkState {
    /// Not tried yet.
    #[default]
    Starting,
    /// No adapter, or Bluetooth is off.
    NoAdapter(String),
    /// No paired device found; retrying.
    Searching,
    /// Connecting to a known device.
    Connecting,
    /// Connected.
    Connected {
        /// Cache key (address).
        key: String,
        /// Device name.
        name: Option<String>,
    },
}

fn needs_bluetooth_permission(access: objc2_core_bluetooth::CBManagerAuthorization) -> bool {
    use objc2_core_bluetooth::CBManagerAuthorization as Auth;
    matches!(access, Auth::NotDetermined | Auth::Denied | Auth::Restricted)
}

#[test]
fn permission_is_independent_of_connection_timeouts() {
    use objc2_core_bluetooth::CBManagerAuthorization as Auth;
    for access in [Auth::NotDetermined, Auth::Denied, Auth::Restricted] {
        assert!(needs_bluetooth_permission(access));
    }
    assert!(!needs_bluetooth_permission(Auth::AllowedAlways));
}

/// Independent receipts for the three transports. Only the winning
/// transport owns the engine's delivery cursor.
#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Connections {
    /// Last live gauge reading. Missing when the battery is absent.
    pub battery: Option<u8>,
    /// Current temperature in tenths of a degree Celsius and WMO sky code.
    pub weather: Option<(i16, u8)>,
    /// Board-reported fetch time, zero while waiting, negative on failure.
    pub weather_at: Option<i64>,
    /// At least one awake monitor reported its brightness.
    pub monitor_brightness: bool,
    /// Presentation only. A brief fallback does not change the status caption.
    pub wifi_handover: bool,
    /// Board reports external power.
    pub vbus: bool,
    /// Cable replied to a board-specific request.
    pub usb: bool,
    /// A serial utility is holding the cable. No extra probe is needed.
    #[serde(default)]
    pub usb_busy: bool,
    /// Encrypted heartbeat acknowledged independently of the active writer.
    pub wifi: bool,
    /// Only a board response or an explicit retry warrants a spinner.
    /// Older daemons' *_pending fields also included background probes.
    pub wifi_connecting: bool,
    /// RSSI in dBm, when supplied by the board.
    pub signal: Option<i32>,
    /// macOS has not granted Bluetooth access to the process holding the adapter.
    pub ble_needs_permission: bool,
    /// Bluetooth answered and discovery is in progress, or a manual retry.
    pub ble_connecting: bool,
    /// USB version without depending on BLE.
    pub usb_ver: Option<String>,
    /// Firmware version from an authenticated Wi-Fi heartbeat.
    pub wifi_ver: Option<String>,
    /// Live encrypted update capabilities.
    pub flash: Option<mini_display_ble::wifi::Flash>,
}
#[derive(Debug, PartialEq, Eq, Copy, Clone)]
enum Route {
    Usb,
    Wifi,
    Bluetooth,
    Offline,
}
fn preferred(usb: bool, wifi: bool, bt: bool) -> Route {
    if wifi {
        Route::Wifi
    } else if usb {
        Route::Usb
    } else if bt {
        Route::Bluetooth
    } else {
        Route::Offline
    }
}

/// Only an authenticated session can carry data. On boot or restart let
/// Wi-Fi rejoin before sending the initial snapshot on a backup transport.
#[derive(Default)]
struct LinkChoice {
    first_backup: Option<Duration>,
    wifi_since: Option<Duration>,
    last_wifi: Option<Duration>,
}
const WIFI_GRACE: Duration = Duration::from_secs(5);

impl LinkChoice {
    fn choose(&mut self, now: Duration, active: Route, configured: bool, usb: bool, wifi: bool, bt: bool) -> Route {
        if !configured {
            *self = Self::default();
            return preferred(usb, wifi, bt);
        }
        if wifi {
            self.last_wifi = Some(now);
            self.first_backup = None;
            let since = *self.wifi_since.get_or_insert(now);
            let stable = now.saturating_sub(since) >= Duration::from_secs(2)
                || matches!(active, Route::Wifi | Route::Offline)
                || !usb && !bt;
            return preferred(usb, stable, bt);
        }
        self.wifi_since = None;
        if !usb && !bt {
            self.first_backup = None;
            return Route::Offline;
        }
        // A confirmed loss with an available backup can switch immediately.
        if active == Route::Offline && now.saturating_sub(*self.first_backup.get_or_insert(now)) < WIFI_GRACE {
            return Route::Offline;
        }
        preferred(usb, false, bt)
    }

    fn handover(&self, now: Duration) -> bool {
        self.first_backup.is_some_and(|at| now.saturating_sub(at) < WIFI_GRACE)
            || self.last_wifi.is_some_and(|at| now.saturating_sub(at) < WIFI_GRACE)
    }
}

#[test]
fn configured_wifi_gets_five_seconds_before_backup_on_each_restart() {
    let ms = Duration::from_millis;
    for (usb, bt, fallback) in [(true, true, Route::Usb), (false, true, Route::Bluetooth)] {
        let mut c = LinkChoice::default();
        assert_eq!(c.choose(ms(0), Route::Offline, false, usb, false, bt), fallback);
        for boot in [0, 10_000] {
            assert_eq!(c.choose(ms(boot), Route::Offline, true, usb, false, bt), Route::Offline);
            assert!(c.handover(ms(boot + 4999)));
            assert_eq!(c.choose(ms(boot + 4999), Route::Offline, true, usb, false, bt), Route::Offline);
            assert_eq!(c.choose(ms(boot + 5000), Route::Offline, true, usb, false, bt), fallback);
            assert!(!c.handover(ms(boot + 5000)));
            assert_eq!(c.choose(ms(boot + 6000), fallback, true, false, false, false), Route::Offline);
        }
    }
}

#[test]
fn wifi_leads_and_flapping_sessions_do_not_displace_the_cable() {
    let mut c = LinkChoice::default();
    let s = Duration::from_secs;
    assert_eq!(c.choose(s(0), Route::Offline, true, true, false, true), Route::Offline);
    assert_eq!(c.choose(s(4), Route::Offline, true, true, true, true), Route::Wifi);
    assert_eq!(c.choose(s(5), Route::Wifi, true, true, false, true), Route::Usb);
    assert!(c.handover(s(6)));
    assert_eq!(c.choose(s(6), Route::Usb, true, true, true, true), Route::Usb);
    assert_eq!(c.choose(s(7), Route::Usb, true, true, false, true), Route::Usb);
    assert_eq!(c.choose(s(8), Route::Usb, true, true, true, true), Route::Usb);
    assert_eq!(c.choose(s(10), Route::Usb, true, true, true, true), Route::Wifi);
    assert_eq!(c.choose(s(11), Route::Wifi, true, false, false, true), Route::Bluetooth);
    assert_eq!(c.choose(s(12), Route::Bluetooth, true, false, true, false), Route::Wifi);
}

/// Everything the tray needs, updated every tick.
#[derive(Debug, Clone, Default)]
pub struct Status {
    /// Mac-only quota. Kept outside the board engine.
    pub(crate) copilot: crate::copilot::Snapshot,
    /// Current data transport, independent of the Bluetooth update link.
    pub using_lan: bool,
    /// Independent liveness of the other links.
    pub connections: Connections,
    /// Current owner identity. On Wi-Fi this comes from the authenticated profile.
    pub board_id: Option<String>,
    /// Live BLE link to this board.
    pub bluetooth: bool,
    /// The same board is ready to accept network settings.
    pub can_provision: bool,
    /// BLE link.
    pub link: LinkState,
    /// Usage / hooks / attention.
    pub engine: EngineStatus,
    /// Unix seconds of the last successful device write.
    pub last_write_at: Option<i64>,
    /// `claude` CLI path in use (None = not found).
    pub claude: Option<PathBuf>,
    /// What the connected board's INFO characteristic says (firmware
    /// before Bluetooth updates has none).
    pub device: Option<DeviceInfo>,
    /// A firmware update over Bluetooth or Wi-Fi, running or just finished.
    pub firmware_update: Option<FirmwareUpdate>,
    /// The [`FirmwareRequest::id`] it belongs to.
    pub firmware_update_id: u64,
}

/// Handle held by the UI.
#[derive(Debug)]
pub struct DaemonHandle {
    /// Send commands.
    pub commands: mpsc::UnboundedSender<Command>,
    /// Watch status.
    pub status: watch::Receiver<Status>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl DaemonHandle {
    /// Ask the daemon to stop and wait for it.
    pub fn shutdown(mut self) {
        let _ = self.commands.send(Command::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Start the daemon on a background thread.
pub fn spawn(paths: Paths) -> DaemonHandle {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (st_tx, st_rx) = watch::channel(Status::default());
    let thread = std::thread::Builder::new()
        .name("mini-display-daemon".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
            rt.block_on(run(paths, cmd_rx, st_tx));
            // A poll or a permission prompt can hold Quit for minutes.
            rt.shutdown_timeout(std::time::Duration::from_secs(2));
        })
        .expect("spawn daemon thread");
    DaemonHandle { commands: cmd_tx, status: st_rx, thread: Some(thread) }
}

/// Re-read the config into the engine, finding `claude` again when its path
/// changed (or it wasn't found). An unreadable file keeps the settings in
/// use.
fn reload_settings(paths: &Paths, engine: &mut Engine, claude: &mut Option<PathBuf>) -> bool {
    let Ok(s) = Settings::load(paths) else { return false };
    if s.claude_path != engine.settings().claude_path || claude.is_none() {
        *claude = usage::find_claude(s.claude_path.as_deref(), &paths.home);
    }
    engine.update_settings(s);
    engine.set_claude_found(claude.is_some());
    note_missing_folders(paths, engine);
    true
}

/// Tell the engine which listed folders don't exist, so it plans the idle
/// source for them (the probe would create them). Checked with the settings,
/// every few seconds.
fn note_missing_folders(paths: &Paths, engine: &mut Engine) {
    let missing =
        engine.settings().config_dirs.iter().filter(|d| probe::cli_may_run(d, &paths.home).is_err()).cloned().collect();
    engine.set_missing_folders(missing);
}

/// The board's "Next account" button: save the next choice
/// ([`Engine::next_device_account`]: the most recent account, then each
/// account, round again, passing over one that wouldn't change what the
/// device shows), then take it at once so its numbers go out now. The file is read first, so a choice made a moment ago
/// in the window or the tray is the one stepped from. This works headless
/// too; with a tray, `write_settings` also tells it, and the Overview reads
/// the file twice a second.
fn next_device_account(paths: &Paths, engine: &mut Engine, claude: &mut Option<PathBuf>, now: i64) {
    reload_settings(paths, engine, claude);
    let Some(next) = engine.next_device_account(now) else {
        log::info!("next account asked for by the device, with no other account to show");
        return;
    };
    let shown = next.as_ref().map_or_else(|| "the most recent account".to_owned(), |d| d.display().to_string());
    match crate::ui::settings::write_settings(paths, move |s, _| s.device_account = next) {
        Ok(()) => {
            log::info!("next account asked for by the device: {shown}");
            reload_settings(paths, engine, claude);
        }
        Err(e) => log::warn!("couldn't save the account the device asked for: {e}"),
    }
}

type PollResults = Vec<(PathBuf, probe::Polled)>;
/// A Codex poll's results, and the reset-credit cache it carried.
type CreditCaches = std::collections::HashMap<PathBuf, CodexCache>;
type CodexResults = (PollResults, CreditCaches);
type ConnectResult = Result<(DeviceLink, DeviceEvents), LinkError>;

/// Start the accounts together without multiplying connection timeouts.
/// Bound the number of simultaneous calls for large profile lists and keep
/// the configured order, including when the last account answers first.
fn read_accounts<T: Send, U: Send>(requests: Vec<T>, read: impl Fn(T) -> U + Sync) -> Vec<U> {
    if requests.len() <= 1 {
        return requests.into_iter().map(read).collect();
    }
    let mut pending = requests.into_iter();
    let mut answers = Vec::with_capacity(pending.len());
    while pending.len() > 0 {
        std::thread::scope(|scope| {
            let read = &read;
            let jobs: Vec<_> = pending.by_ref().take(4).map(|item| scope.spawn(move || read(item))).collect();
            answers.extend(jobs.into_iter().map(|job| job.join().expect("account poll")));
        });
    }
    answers
}

/// Read each account of a poll plan: the probe, `/usage`, or a reading known
/// without a call. The probe runs from `cwd` (the state dir).
fn poll_all(claude: Option<PathBuf>, plan: PollPlan, home: PathBuf, cwd: PathBuf) -> PollResults {
    let now = chrono::Utc::now();
    let read = |(d, p): (PathBuf, probe::Plan)| {
        let mut r = probe::poll(claude.as_deref(), &d, &home, &cwd, &p, now);
        r.at.get_or_insert_with(unix_now);
        (d, r)
    };
    let requests = plan.accounts.into_iter().zip(plan.plans);
    if plan.reason == mini_display_core::cadence::PollReason::Requested {
        read_accounts(requests.collect(), read)
    } else {
        requests.map(read).collect()
    }
}

/// Each Codex account owns its credit and last-endpoint cache across polls.
fn poll_codex(dirs: Vec<PathBuf>, mut caches: CreditCaches) -> CodexResults {
    let now = chrono::Utc::now();
    let requests = dirs
        .into_iter()
        .map(|d| {
            let cache = caches.remove(&d).unwrap_or_default();
            (d, cache)
        })
        .collect();
    let results = read_accounts(requests, |(d, mut cache)| {
        let mut result = codex::poll(&d, now, &mut cache);
        result.at.get_or_insert_with(unix_now);
        (d, result, cache)
    })
    .into_iter()
    .map(|(dir, result, cache)| {
        caches.insert(dir.clone(), cache);
        (dir, result)
    })
    .collect();
    (results, caches)
}

/// A transient read failure must never push default preferences to NVS.
/// A genuinely new install without a config still gets Settings::load's
/// normal defaults. Ignore device actions until preferences are available.
async fn startup_settings(paths: &Paths, commands: &mut mpsc::UnboundedReceiver<Command>) -> Option<Settings> {
    let mut warned = false;
    loop {
        match Settings::load(paths) {
            Ok(settings) => return Some(settings),
            Err(err) if !warned => {
                log::warn!("Waiting for readable settings before connecting to the board ({err})");
                warned = true;
            }
            Err(_) => {}
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(2)) => {},
            command = commands.recv() => if matches!(command, None | Some(Command::Shutdown)) {
                return None;
            },
        }
    }
}

/// The daemon loop. Returns on [`Command::Shutdown`] or when every command
/// sender is dropped.
pub async fn run(paths: Paths, mut commands: mpsc::UnboundedReceiver<Command>, status: watch::Sender<Status>) {
    let Some(settings) = startup_settings(&paths, &mut commands).await else {
        return;
    };
    log::info!(
        "accounts: {}",
        settings.config_dirs.iter().map(|d| d.display().to_string()).collect::<Vec<_>>().join(", ")
    );
    if !settings.codex_dirs.is_empty() {
        log::info!(
            "Codex accounts (trial): {}",
            settings.codex_dirs.iter().map(|d| d.display().to_string()).collect::<Vec<_>>().join(", ")
        );
    }
    let mut engine = Engine::new(settings);
    let mut notifications =
        crate::notifications::Delivery::load(paths.state_dir.join("quota-receipts.json"), &mut engine);
    let mut brightness_at = 0;
    let mut monitor_brightness = false;
    let mut scan_keys = Vec::new();
    let mut next_scan = unix_now() + 5;
    let mut scan_job: Option<JoinHandle<mini_display_core::cost::Histories>> = None;
    engine.set_home(paths.home.clone());
    // Blocks the usage endpoint set survive restarts (a call during one
    // lengthens it).
    engine.restore_blocks(&backoff::load_blocks(&paths.usage_blocks_file()), unix_now());
    let mut saved_blocks = engine.blocks(unix_now());
    let mut host = HostClock { utc_offset_secs: 0, prefers_12h: mini_display_core::platform::prefers_12h() };
    let mut clock_check = std::time::Instant::now();
    // System's Dark or Light (and Solarized's) follows the OS.
    // The engine has Dark until the first answer (no write goes out before a
    // link and a poll anyway).
    let appearance = AppearanceWatch::spawn();
    let mut shown_appearance = None;
    let inbox = AttentionInbox::new(&paths.state_dir);
    let (mut tail, seed) = EventTail::open(paths.events_log());
    engine.seed_events(&seed);
    if let Some(previous) = crate::ipc::previous_readings(&paths) {
        previous.seed(&mut engine);
    }
    engine.set_hooks_installed(tail.exists());
    let cache = AddressCache::new(paths.ble_address_file());
    let mut link_opts = LinkOptions::default();

    let mut claude = usage::find_claude(engine.settings().claude_path.as_deref(), &paths.home);
    match &claude {
        Some(c) => log::info!("claude CLI: {}", c.display()),
        None => log::warn!(
            "claude CLI not found (set claude_path in {}); usage comes from the usage endpoint every 12 min",
            paths.config_file.display()
        ),
    }
    engine.set_claude_found(claude.is_some());
    note_missing_folders(&paths, &mut engine);

    // Board v2: Orca's chats, Desk Status, icons, the lock.
    let mut v2 = crate::board_v2_run::V2Runner::new(&paths.home);

    let mut lan = mini_display_ble::wifi::Lan::new(&paths.state_dir);
    let identity_file = paths.state_dir.join("board-id");
    let pairing_file = paths.state_dir.join("pair-again");
    let mut remembered = std::fs::read_to_string(&identity_file).ok().filter(|id| crate::ipc::valid_board_id(id));
    let mut request_reset = None;
    let mut factory_reply = None;
    let mut cable = crate::cable::Cable::new(&paths.state_dir);
    let mut active = Route::Offline;
    let mut choice = LinkChoice::default();
    let mut ble_answered = 0;
    let mut ping_due = 0;
    let mut first_write = true;
    let mut acknowledged_sounds = None;
    let started = std::time::Instant::now();
    log::info!("0 ms: starting board links, preferring configured Wi-Fi");
    let mut link: Option<DeviceLink> = None;
    let mut device_events: Option<DeviceEvents> = None;
    let mut connecting: Option<JoinHandle<ConnectResult>> = None;
    let mut polling: Option<JoinHandle<PollResults>> = None;
    // Codex accounts poll on their own task, so a slow endpoint never holds
    // up a Claude account. The credits cache travels with it.
    let mut copilot = crate::copilot::Poller::default();
    let mut codex_polling: Option<JoinHandle<CodexResults>> = None;
    let mut credits = Some(CreditCaches::default());
    let mut link_state = LinkState::Starting;
    let mut reconnect = Reconnect::default();
    let mut feedback = Feedback::default();
    let bt = Bluetooth::default();
    let mut wakeups = mini_display_ble::spawn_watcher(bt.clone());
    let mut last_settings = unix_now();
    let mut power_sample = None::<(i64, Option<u8>, bool)>;
    let mut weather_sample = None;
    let mut weather_at = None;
    let mut last_link_check = unix_now();
    let mut last_write_at = None;
    let mut device: Option<DeviceInfo> = None;
    let mut update: Option<UpdateRun> = None;
    let mut firmware_update: Option<FirmwareUpdate> = None;
    let mut firmware_update_id = 0;
    let mut trial = None;
    if let Some((guard, job, id)) = crate::wifi_update::Trial::resume(&paths, lan.saved_id(), unix_now()) {
        trial = Some(guard);
        firmware_update = Some(job);
        firmware_update_id = id;
    }
    // When the current link came up, and the board's first ack over it.
    let mut linked_at: Option<i64> = None;
    let mut acked_at: Option<i64> = None;
    let mut last_tick = unix_now();
    let mut route = network_route();
    let mut recovery = recovery::Recovery::default();
    let previews = crate::preview::listen(&paths.state_dir).map_err(|e| log::warn!("sound preview: {e}")).ok();
    let wifi_transition = lan.transitions();
    let mut ticker = tokio::time::interval(TICK);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            biased;
            req = crate::preview::receive(&previews) => {
                let queued = req.age();
                if req.volume.is_some() {
                    // The window saves before sending. Never let a stale queued
                    // slider event undo a newer value, even for one tick.
                    reload_settings(&paths, &mut engine, &mut claude);
                    if req.volume != Some(engine.settings().board_volume) { continue; }
                }
                let allowed = engine.sound_allowed(unix_now(), mini_display_core::platform::utc_offset_secs());
                let connected = active != Route::Offline && update.is_none() && request_reset.is_none();
                if allowed && (!connected || (req.volume.is_none() && engine.settings().desktop_chime)) {
                    crate::chime::play_style(req.pick);
                }
                let frame = req.frame(allowed, engine.board_sound(req.pick));
                let sent = if connected && (allowed || req.volume.is_some()) {
                    match active {
                        Route::Wifi => lan.write(&frame).await,
                        Route::Usb => cable.write(&frame).await,
                        Route::Bluetooth if device.as_ref().is_some_and(|d| d.mini == 1) => {
                            if let Some(l) = &link {
                                let ok = l.write(&frame).await.is_ok();
                                ticker.reset(); // allow the single BLE receive slot to drain
                                ok
                            } else { false }
                        }
                        _ => false,
                    }
                } else { false };
                log::info!("preview: {active:?}, sound={}, allowed={allowed}, dispatch={queued} ms, receipt={} ms, sent={sent}",req.pick, req.age());
                continue;
            }
            _ = ticker.tick() => {}
            // Advance the existing schedule once per edge. Never bunch
            // writes on an active Bluetooth or cable fallback.
            _ = wifi_transition.notified(), if matches!(active, Route::Wifi | Route::Offline) => {
                ticker.reset();
            }
        }
        let now = unix_now();

        if now != last_tick {
            let next = network_route();
            // A clock set back counts as a wake: every due time is off.
            let wake = now - last_tick > 5 || now < last_tick;
            if next != route || wake {
                engine.network_changed(now);
                feedback.trigger(now, if wake { Trigger::Wake } else { Trigger::Network }, &mut lan, &mut reconnect);
                if wake {
                    last_settings = 0;
                    cable.reset();
                    ble_answered = 0;
                    ping_due = 0;
                    active = Route::Offline;
                    choice = LinkChoice::default();
                    log::debug!("wake, retrying all links");
                }
            }
            route = next;
            last_tick = now;
        }
        // ---- commands ----
        loop {
            match commands.try_recv() {
                Ok(Command::RefreshNow) => {
                    engine.request_refresh(now);
                    copilot.refresh()
                }
                Ok(Command::FactoryReset(_) | Command::Forget | Command::Reconnect { .. } | Command::RetryWifi)
                    if trial.is_some() =>
                {
                    continue
                }
                Ok(Command::FactoryReset(id)) if crate::ipc::valid_board_id(&id) => {
                    request_reset = Some(id);
                }
                Ok(Command::FactoryReset(_)) => {}
                Ok(Command::BoardReset(id)) => {
                    if remembered.as_deref() == Some(&id) {
                        remembered = None;
                        let _ = std::fs::remove_file(&identity_file);
                        cable.reset();
                    }
                    if let Err(err) = lan.forget_board(&id) {
                        log::warn!("Could not remove network profile: {err}");
                    }
                    if device.as_ref().is_none_or(|d| d.id == id) {
                        if let Some(l) = link.take() {
                            l.close().await;
                        }
                        if let Some(key) = cache.load() {
                            cache.invalidate(&key);
                        }
                        device_events = None;
                        device = None;
                        link_state = LinkState::Searching;
                        reconnect.retry_in(now, 0);
                    }
                }
                Ok(Command::RetryWifi) => feedback.trigger(now, Trigger::RetryWifi, &mut lan, &mut reconnect),
                Ok(cmd @ (Command::Reconnect { .. } | Command::Forget)) => {
                    if let Some(l) = link.take() {
                        l.close().await;
                    }
                    if cmd == Command::Forget {
                        if let Some(id) = remembered.take() {
                            let _ = lan.forget_board(&id);
                        }
                        let _ = std::fs::remove_file(&identity_file);
                        cable.reset();
                        if let Some(key) = cache.load() {
                            cache.invalidate(&key);
                        }
                    }
                    device_events = None;
                    device = None;
                    link_state = LinkState::Searching;
                    if let Command::Reconnect { manual } = cmd {
                        let cause = if manual { Trigger::Reconnect } else { Trigger::AfterFlash };
                        feedback.trigger(now, cause, &mut lan, &mut reconnect);
                    } else {
                        reconnect.retry_in(now, 0);
                    }
                }
                Ok(Command::ReloadSettings) => {
                    // This tick's write check sees the new settings.
                    last_settings = now;
                    reload_settings(&paths, &mut engine, &mut claude);
                }
                Ok(Command::UpdateFirmware(req)) => {
                    if firmware_update.as_ref().is_some_and(FirmwareUpdate::running) || update.is_some() {
                        log::warn!("firmware update already in progress");
                        continue;
                    }
                    firmware_update_id = req.id;
                    let started = if req.wifi_board.is_some() {
                        cable.suspend().await;
                        if active != Route::Wifi || request_reset.is_some() || lan.scanning(now) {
                            Err("Wait for the board to reconnect over Wi-Fi, then try again.".to_owned())
                        } else {
                            start_wifi(&paths, &lan, &req).map(|(run, guard)| {
                                trial = Some(guard);
                                run
                            })
                        }
                    } else if req.developer {
                        Err("Local builds need Wi-Fi.".to_owned())
                    } else {
                        start_update(link.as_ref(), &req)
                    };
                    firmware_update = Some(match started {
                        Ok(run) => {
                            let version = run.version.clone();
                            update = Some(run);
                            FirmwareUpdate::Starting { version }
                        }
                        Err(error) => {
                            log::warn!("firmware update: {error}");
                            FirmwareUpdate::Failed { version: req.version, error, at: now }
                        }
                    });
                }
                Ok(Command::SetDesk(d)) => {
                    if v2.desk_set(d) {
                        log::info!("desk status from the app: {}", d.word());
                    } else {
                        log::info!(
                            "desk status from the app: {} ignored (off, unknown, pending or unchanged)",
                            d.word()
                        );
                    }
                }
                Ok(Command::HideChats(ids)) => engine.hide_chats(&ids),
                Ok(Command::CancelFirmwareUpdate) => {
                    if let Some(u) = &update {
                        log::info!("firmware update: cancelling");
                        u.cancel.store(true, Ordering::Relaxed);
                    }
                }
                Ok(Command::Shutdown) | Err(mpsc::error::TryRecvError::Disconnected) => {
                    if let Some(l) = link.take() {
                        l.close().await;
                    }
                    log::info!("daemon stopped");
                    return;
                }
                Err(mpsc::error::TryRecvError::Empty) => break,
            }
        }

        // ---- config (re-read every SETTINGS_EVERY, and on ReloadSettings:
        // this catches hand edits and a `--daemon` with no tray) ----
        if now - last_settings >= SETTINGS_EVERY {
            last_settings = now;
            reload_settings(&paths, &mut engine, &mut claude);
        }

        // ---- fast clock ----
        if clock_check.elapsed().as_secs() >= 5 {
            clock_check = std::time::Instant::now();
            host.prefers_12h = mini_display_core::platform::prefers_12h();
        }
        if let Some(a) = appearance.known().filter(|a| shown_appearance != Some(*a)) {
            log::info!("system appearance: {a:?}");
            shown_appearance = Some(a);
            engine.set_appearance(a);
        }
        for ev in tail.poll() {
            log::debug!("hook {:?} {}", ev.kind, ev.session);
            v2.on_hook(&ev);
            engine.on_hook_event(&ev, now);
        }
        engine.set_hooks_installed(tail.exists());
        let alert = inbox.take_alert(SystemTime::now());
        let clears = inbox.take_clears();
        if alert.is_some() || !clears.is_empty() {
            let question = alert.clone();
            notifications.answered(&clears);
            if engine.on_attention(alert, &clears) && engine.settings().notify_questions {
                if let Some(q) = question {
                    notifications.ask(q.session, q.at, q.kind.device_text(), now);
                }
            }
        }
        if engine.expire_attention(SystemTime::now()) {
            log::info!("attention alert expired");
        }

        // ---- slow clock ----
        let mut waiting_for_pair = pairing_file.exists();
        {
            let paused = update.is_some() || trial.is_some() || waiting_for_pair;
            let mut received = Vec::new();
            let expected = lan
                .saved_id()
                .map(str::to_owned)
                .or_else(|| remembered.clone())
                .or_else(|| device.as_ref().map(|d| d.id.clone()).filter(|s| !s.is_empty()));
            if request_reset.is_some() {
                cable.suspend().await;
            } else {
                let was_attached = cable.attached();
                for ev in cable.tick(expected.clone(), paused).await {
                    if let DeviceEvent::Wifi(reply) = ev {
                        lan.answer_from(&reply, true);
                    } else {
                        received.push(ev);
                    }
                }
                if !was_attached && cable.attached() {
                    feedback.trigger(now, Trigger::Cable, &mut lan, &mut reconnect);
                }
            }
            if cable.take_restart() {
                // The port survived the restart. The board's volatile UI
                // state and prior wireless receipts did not.
                active = Route::Offline;
                choice = LinkChoice::default();
                lan.restart();
                reconnect.retry_in(now, 0);
                ble_answered = 0;
                ping_due = now;
            }
            if active == Route::Wifi
                && !paused
                && request_reset.is_none()
                && lan.version().and_then(|v| mini_display_core::engine::board_version(&v)) >= Some((2, 10, 5))
                && cable.reattach_due(std::time::Instant::now())
            {
                if let Some(_port) = cable.claim(expected.clone()).await {
                    log::info!("USB is plugged in but silent, asking the board to attach again");
                    let acknowledged = lan.write(br#"{"md":{"usb":1}}"#).await;
                    cable.reattach_asked(std::time::Instant::now(), acknowledged);
                }
            }
            if active == Route::Usb && !cable.live() && !paused && request_reset.is_none() {
                lan.retry_unavailable();
            }
            let paired_ble = link.is_some()
                && now - ble_answered < 20
                && device.as_ref().is_some_and(|d| !d.id.is_empty() && expected.as_ref() == Some(&d.id));
            let verify_backup = !paused && active == Route::Wifi && !cable.live() && paired_ble;
            // A probing cable is not a working fallback. Do not put the
            // first failed dial into a minute-long cooldown while booting.
            let standby = matches!(active, Route::Usb | Route::Bluetooth) && (cable.live() || paired_ble);
            received.extend(lan.tick(now, paused && trial.is_none(), standby && trial.is_none()));
            if verify_backup && lan.network().is_none() {
                // A board reboot also invalidates its previous BLE receipt.
                // Require a fresh INFO before the old peripheral can absorb
                // a two-second write timeout during Wi-Fi recovery.
                ble_answered = 0;
                ping_due = now;
            }
            if let Some(result) = factory_reply.take() {
                received.push(result);
            }
            if let Some(rx) = device_events.as_mut() {
                while let Ok(ev) = rx.try_recv() {
                    if let DeviceEvent::Wifi(reply) = &ev {
                        lan.answer_from(reply, false);
                    } else if (paired_ble && (active == Route::Bluetooth || first_write))
                        || lan.network().is_none()
                        || matches!(ev, DeviceEvent::Factory(..))
                    {
                        received.push(ev);
                    }
                }
            }
            for ev in received {
                match ev {
                    DeviceEvent::Factory(id, state) => {
                        if !crate::ipc::valid_board_id(&id)
                            || expected.as_deref().or_else(|| cable.id()) != Some(id.as_str())
                        {
                            continue;
                        }
                        if state == "done" {
                            cable.reset();
                            let _ = lan.forget_board(&id);
                            let _ = std::fs::remove_file(crate::ipc::firmware_record_file(&paths));
                            if let Some(l) = link.take() {
                                l.close().await;
                            }
                            if let Some(k) = cache.load() {
                                cache.invalidate(&k);
                            }
                            device_events = None;
                            device = None;
                            link_state = LinkState::Searching;
                            reconnect.retry_in(now, 5);
                            remembered = None;
                            let _ = std::fs::remove_file(&identity_file);
                            waiting_for_pair = true;
                            let _ = std::fs::write(&pairing_file, b"");
                        }
                        let _ = std::fs::write(paths.state_dir.join("reset-result"), format!("{id} {state}"));
                    }
                    DeviceEvent::Wifi(_) => {}
                    DeviceEvent::Refresh => {
                        log::info!("refresh requested by device");
                        engine.request_device_refresh(now);
                    }
                    DeviceEvent::Dismissed => {
                        log::info!("attention alert dismissed on the device");
                        if let Some(q) = engine.on_device_dismissed() {
                            notifications.dismissed(&q.session, q.at);
                        }
                    }
                    DeviceEvent::NextAccount => next_device_account(&paths, &mut engine, &mut claude, now),
                    // A payload parsed on the board: what a restart into new
                    // firmware waits for (`restart_check`).
                    DeviceEvent::Ack => {
                        acked_at.get_or_insert(now);
                    }
                    // Desk Status from the board: only a v2 board on this
                    // connection, and only a change from a confirmed state
                    // (V2Runner::desk_set).
                    DeviceEvent::DeskCycle if engine.v2().enabled => match v2.desk_cycle() {
                        Some(d) => log::info!("desk status from the board: {}", d.word()),
                        None => log::info!("desk status from the board: ignored (off, unknown or pending)"),
                    },
                    DeviceEvent::DeskPick(word) if engine.v2().enabled => {
                        match mini_display_core::desk::Desk::parse(&word) {
                            Some(d) if v2.desk_set(d) => log::info!("desk status picked on the board: {word}"),
                            _ => log::info!("desk status picked on the board: {word} ignored (no change to make)"),
                        }
                    }
                    DeviceEvent::DeskCycle | DeviceEvent::DeskPick(_) => {
                        log::info!("desk status from a board without v2: ignored");
                    }
                    DeviceEvent::Hide(ids) if engine.v2().enabled => {
                        log::info!("chats hidden on the board: {}", ids.join(", "));
                        engine.hide_chats(&ids);
                    }
                    DeviceEvent::NightToggle(on) if engine.v2().enabled => {
                        log::info!("night clock {} on the board", if on { "on" } else { "off" });
                        engine.board_night(on);
                    }
                    DeviceEvent::Brightness { day, night, revision } if engine.v2().enabled => {
                        if !engine.v2().new_brightness(revision) {
                            engine.brightness_saved(revision);
                            continue;
                        }
                        match crate::ui::settings::save_board_brightness(&paths, day, night) {
                            Ok(()) => {
                                // A newer Mac edit may have landed since the save.
                                if reload_settings(&paths, &mut engine, &mut claude) {
                                    engine.brightness_saved(revision);
                                }
                            }
                            Err(e) => log::warn!("couldn't save the board's brightness: {e}"),
                        }
                    }
                    DeviceEvent::Battery(pct, vbus, weather, at) => {
                        weather_at = at;
                        power_sample = Some((now, pct, vbus));
                        weather_sample = weather;
                    }
                    DeviceEvent::Weather(title) => {
                        let cfg = engine.settings();
                        if cfg.weather_enabled && cfg.notify_weather {
                            notifications.direct("weather", &title, "Weather at your board’s location", now);
                        }
                        if cfg.weather_enabled
                            && cfg.desktop_chime
                            && engine.sound_allowed(now, mini_display_core::platform::utc_offset_secs())
                        {
                            crate::chime::play_style(cfg.other_sounds[2]);
                        }
                    }
                    DeviceEvent::NeedIcon(key) if engine.v2().enabled => engine.icon_needed(&key),
                    DeviceEvent::Hide(_)
                    | DeviceEvent::NightToggle(_)
                    | DeviceEvent::Brightness { .. }
                    | DeviceEvent::NeedIcon(_) => log::debug!("board v2 event from a board without v2: ignored"),
                }
            }
        }
        if polling.as_ref().is_some_and(JoinHandle::is_finished) {
            if let Ok(results) = polling.take().expect("checked").await {
                for (d, r) in &results {
                    if let Err(e) = &r.result {
                        log::warn!("{}: {e}", d.display());
                    }
                }
                engine.on_poll_results(unix_now(), results);
                let blocks = engine.blocks(unix_now());
                if blocks != saved_blocks {
                    if let Err(e) = backoff::save_blocks(&paths.usage_blocks_file(), &blocks) {
                        log::warn!("couldn't save usage blocks: {e}");
                    }
                    saved_blocks = blocks;
                }
            }
        }
        if codex_polling.as_ref().is_some_and(JoinHandle::is_finished) {
            match codex_polling.take().expect("checked").await {
                Ok((results, cache)) => {
                    credits = Some(cache);
                    for (d, r) in &results {
                        if let Err(e) = &r.result {
                            log::warn!("{}: {e}", d.display());
                        } else if let Some(e) = &r.idle_miss {
                            log::warn!("{}: {e}; using the Codex session log", d.display());
                        }
                    }
                    engine.on_codex_results(unix_now(), results);
                    let blocks = engine.blocks(unix_now());
                    if blocks != saved_blocks {
                        if let Err(e) = backoff::save_blocks(&paths.usage_blocks_file(), &blocks) {
                            log::warn!("couldn't save usage blocks: {e}");
                        }
                        saved_blocks = blocks;
                    }
                }
                Err(e) => {
                    log::error!("Codex poll task failed: {e}");
                    credits = Some(CreditCaches::default());
                }
            }
        }
        // Settle both batches first: a successful poll supersedes a late
        // connectivity check and a failed one can start its check at once.
        recovery.tick(&mut engine, now).await;
        if polling.is_none() {
            if let Some(plan) = engine.begin_poll(now) {
                log::debug!(
                    "polling ({:?}): {:?}",
                    plan.reason,
                    plan.accounts.iter().zip(&plan.plans).collect::<Vec<_>>()
                );
                let (c, home, cwd) = (claude.clone(), paths.home.clone(), paths.state_dir.clone());
                polling = Some(tokio::task::spawn_blocking(move || poll_all(c, plan, home, cwd)));
            }
        }
        if codex_polling.is_none() {
            if let Some(dirs) = engine.begin_codex_poll(now) {
                log::debug!("polling Codex: {dirs:?}");
                let cache = credits.take().unwrap_or_default();
                codex_polling = Some(tokio::task::spawn_blocking(move || poll_codex(dirs, cache)));
            }
        }

        // ---- link ----
        if waiting_for_pair {
            if let Some(job) = connecting.take() {
                job.abort();
            }
        }
        if connecting.as_ref().is_some_and(JoinHandle::is_finished) {
            match connecting.take().expect("checked").await {
                Ok(Ok((l, rx))) => {
                    log::debug!("connected to {} ({})", l.name().unwrap_or("device"), l.key());
                    device = l.info().cloned();
                    if let Some(i) = &device {
                        log::debug!(
                            "board: {} {}{}",
                            i.env,
                            i.ver,
                            if i.can_update() { ", updates over Bluetooth" } else { "" }
                        );
                        // What the update nudge compares the release with.
                        let rec = crate::ipc::FirmwareRecord { env: i.env.clone(), ver: i.ver.clone() };
                        if let Err(e) = crate::ipc::save_firmware_record(&paths, &rec) {
                            log::warn!("couldn't save the board's firmware version: {e}");
                        }
                    }
                    linked_at = Some(now);
                    acked_at = None;
                    link_state = LinkState::Connected { key: l.key().to_owned(), name: l.name().map(str::to_owned) };
                    link = Some(l);
                    device_events = Some(rx);
                    reconnect.connected();
                    inbox.reset();
                    if device.is_some() {
                        ble_answered = now;
                        ping_due = now + 6;
                        log::debug!("{} ms: Bluetooth answered INFO", started.elapsed().as_millis());
                    } else {
                        log::warn!("Bluetooth: no INFO response, retrying");
                        ble_answered = 0;
                        ping_due = now;
                    }
                }
                Ok(Err(e)) => {
                    link_state = match &e {
                        LinkError::NoAdapter(s) => LinkState::NoAdapter(s.clone()),
                        _ => LinkState::Searching,
                    };
                    let mut wait = reconnect.failed(now, e.reached_device());
                    // A disappearing BLE peripheral shouldn't keep a scan
                    // competing with a working Wi-Fi link every 15 seconds.
                    if (cable.live() || lan.network().is_some()) && !matches!(e, LinkError::CallbackTimeout(_)) {
                        wait = 60;
                        reconnect.retry_in(now, wait);
                    }
                    log::debug!("{e}; retrying in {wait}s");
                }
                Err(e) => log::error!("connect task failed: {e}"),
            }
        }
        // The OS saw the device come back (BlueZ reconnected the bonded
        // device, or a scan saw it advertise): don't sit out the wait.
        while let Ok(w) = wakeups.try_recv() {
            if link.is_some() || cable.live() || lan.network().is_some() || !should_wake(&w, cache.load().as_deref()) {
                continue;
            }
            if reconnect.wake(now, connecting.is_some(), w.sighting) {
                let how = match w.sighting {
                    Sighting::Connected => "connected at the OS level",
                    Sighting::Advertising => "advertising",
                };
                log::debug!("device {} {how}; reconnecting now", w.key);
            }
        }
        if !waiting_for_pair && link.is_none() && connecting.is_none() && reconnect.due(now) {
            link_opts = LinkOptions::default();
            let (bt, cache, opts) = (bt.clone(), cache.clone(), link_opts.clone());
            reconnect.started(now);
            log::debug!("Bluetooth start");
            connecting = Some(tokio::spawn(async move { DeviceLink::open(&bt, &cache, &opts).await }));
        }
        if let Some(l) = &link {
            if now >= ping_due && update.is_none() {
                if l.ping().await {
                    ble_answered = now;
                }
                ping_due = now + 6;
            }
            if now - last_link_check >= LINK_CHECK_EVERY {
                last_link_check = now;
                if !l.is_connected().await || (now - ble_answered >= 20 && update.is_none()) {
                    log::debug!("device disconnected, reconnecting...");
                    drop_link(&mut link).await;
                    device_events = None;
                    device = None;
                    link_state = LinkState::Searching;
                    reconnect.retry_in(now, 2);
                }
            }
        }

        // ---- firmware update ----
        if let Some(guard) = trial.as_mut() {
            guard.refresh();
        }
        if let Some(u) = &update {
            if u.task.is_finished() {
                let u = update.take().expect("checked");
                let (version, reinstall) = (u.version.clone(), u.reinstall);
                let result = u.task.await.unwrap_or_else(|e| Err(UpdateError::Link(e.to_string())));
                firmware_update = Some(match result {
                    // The board restarts into it (and drops the link): wait
                    // for it to come back and say which version it runs.
                    Ok(()) | Err(UpdateError::LostAfterEnd) => {
                        log::info!("firmware update: {version} sent; the board restarts into it");
                        if let Some(guard) = &trial {
                            guard.restarting(firmware_update_id, now, reinstall);
                            lan.restart();
                            active = Route::Offline;
                        }
                        if let Some(l) = link.take() {
                            l.close().await;
                        }
                        device_events = None;
                        device = None;
                        link_state = LinkState::Searching;
                        reconnect.retry_in(now, 3);
                        FirmwareUpdate::Restarting { version, since: now, reinstall }
                    }
                    Err(e) => {
                        if let Some(guard) = trial.take() {
                            guard.finish();
                            lan.restart();
                        }
                        log::warn!("firmware update: {e}");
                        FirmwareUpdate::Failed { version, error: e.to_string(), at: now }
                    }
                });
            } else {
                let p = u.progress.lock().map(|g| *g).unwrap_or(UpdateProgress::Starting);
                let version = u.version.clone();
                firmware_update = Some(match p {
                    UpdateProgress::Starting => FirmwareUpdate::Starting { version },
                    UpdateProgress::Confirming { .. } => FirmwareUpdate::Confirming { version },
                    UpdateProgress::Sending { done, total } => FirmwareUpdate::Sending { version, done, total },
                    UpdateProgress::Verifying => FirmwareUpdate::Verifying { version },
                });
            }
        }
        if link.is_none() {
            linked_at = None;
            acked_at = None;
        }
        match &firmware_update {
            Some(FirmwareUpdate::Restarting { version, since, reinstall }) => {
                let next = if let Some(guard) = trial.as_mut() {
                    guard.check(lan.flash(), lan.version().as_deref(), firmware_update.as_ref().unwrap(), now)
                } else {
                    restart_check(version, *reinstall, *since, now, device.as_ref(), linked_at, acked_at)
                };
                if let Some(next) = next {
                    if let Some(guard) = trial.take() {
                        guard.finish();
                    }
                    log::info!("firmware update: {next:?}");
                    firmware_update = Some(next);
                }
            }
            Some(FirmwareUpdate::Done { at, .. } | FirmwareUpdate::Failed { at, .. })
                if now - at > UPDATE_SHOWN_SECS =>
            {
                firmware_update = None
            }
            _ => {}
        }

        // ---- board v2: chats, Desk Status, icons, the lock ----
        let utc_offset = mini_display_core::platform::utc_offset_secs();
        if let Some(job) = scan_job.take_if(|j| j.is_finished()) {
            if let Ok((index, reports)) = job.await {
                engine.histories = index;
                engine.reports = reports;
            }
        }
        let accounts = engine.status(now).accounts;
        let keys: Vec<_> = accounts.iter().map(|r| (r.folder.clone(), r.provider, r.resets_at)).collect();
        if (now >= next_scan || histories_moved(&scan_keys, &keys)) && scan_job.is_none() {
            scan_keys = keys;
            next_scan = now + 900;
            let cache = paths.cache_dir.clone();
            let history = paths.state_dir.join("usage-history.json");
            scan_job = Some(tokio::task::spawn_blocking(move || {
                crate::background::run(move || mini_display_core::cost::scan_accounts(accounts, &cache, &history))
            }));
        }
        if now >= brightness_at {
            brightness_at = now + 10;
            let step = crate::display_light::step();
            monitor_brightness = step.is_some();
            engine.set_mac_brightness(step);
        }
        v2.tick(&mut engine, now, utc_offset).await;
        copilot.tick(&mut engine, &mut notifications, now).await;
        notifications.tick(&mut engine, now).await;

        // ---- write ----
        // The account list and board v2's writes go only to a connected board
        // whose INFO (read on this connection) takes them.
        let ble_id = device.as_ref().filter(|d| !d.id.is_empty()).map(|d| d.id.as_str());
        let board_id = cable
            .id()
            .or(lan.active_id())
            .or(ble_id.filter(|id| lan.saved_id().or(remembered.as_deref()).is_none_or(|known| known == *id)))
            .map(str::to_owned);
        if let Some(id) =
            board_id.as_ref().filter(|id| crate::ipc::valid_board_id(id) && remembered.as_ref() != Some(id))
        {
            if std::fs::write(&identity_file, id).is_ok() {
                remembered = Some(id.clone());
            }
        }
        let bluetooth = !waiting_for_pair
            && link.is_some()
            && now - ble_answered < 20
            && ble_id.is_some()
            && board_id.as_deref() == ble_id;
        // SAFETY: the class getter has no arguments, creates no central
        // manager and can be read before a Bluetooth connection exists.
        let ble_needs_permission =
            !bluetooth && needs_bluetooth_permission(unsafe { objc2_core_bluetooth::CBManager::authorization_class() });
        let usb_id = cable.setup_id();
        let setup_usb = usb_id.is_some();
        let can_provision = (setup_usb || bluetooth && device.as_ref().is_some_and(|d| d.wifi == 1))
            && update.is_none()
            && trial.is_none()
            && request_reset.is_none();
        let provision = lan.setup_frame(
            now,
            can_provision,
            usb_id,
            device.as_ref().map(|d| d.id.as_str()).filter(|id| !id.is_empty()),
        );
        let network = lan.network().map(str::to_owned);
        // A saved SSID or a single opening heartbeat must not displace
        // an already working cable or Bluetooth connection.
        let promote = network.is_some()
            && (lan.settled() || matches!(active, Route::Wifi | Route::Offline) || !cable.live() && !bluetooth);
        let next = if trial.is_some() {
            if network.is_some() {
                Route::Wifi
            } else {
                Route::Offline
            }
        } else if matches!(firmware_update, Some(FirmwareUpdate::Restarting { .. })) {
            if bluetooth {
                Route::Bluetooth
            } else {
                Route::Offline
            }
        } else {
            choice.choose(started.elapsed(), active, lan.saved_id().is_some(), cable.live(), promote, bluetooth)
        };
        if active != next {
            log::debug!("{} ms: active link {next:?}", started.elapsed().as_millis());
            if next == Route::Offline && matches!(active, Route::Usb | Route::Wifi) && link.is_none() {
                reconnect.retry_in(now, 0);
            }
            engine.on_connected();
            first_write = true;
            active = next;
        }
        let using_usb = active == Route::Usb;
        let using_lan = active == Route::Wifi;
        let alternative = using_usb || using_lan;
        engine
            .set_device_multi(alternative || bluetooth && device.as_ref().is_some_and(DeviceInfo::takes_account_list));
        engine.set_device_v2(alternative || bluetooth && device.as_ref().is_some_and(DeviceInfo::takes_v2));
        engine.set_device_mini(alternative || bluetooth && device.as_ref().is_some_and(|d| d.mini == 1));
        let version = if using_usb {
            cable.version()
        } else if using_lan {
            lan.version()
        } else {
            device.as_ref().map(|d| d.ver.clone())
        };
        engine.set_board_version(version.as_deref());
        if let Some(pick) = engine.next_mac_sound(now, utc_offset) {
            crate::chime::play_style(pick);
        }
        // Nothing else goes to the board while an update streams. One write a
        // tick: the board holds one at a time.
        if let Some(id) = request_reset.take() {
            let response = if update.is_some() || board_id.as_deref() != Some(id.as_str()) {
                Some("failed".to_owned())
            } else if let Some(port) = cable.port().map(str::to_owned) {
                let root = paths.state_dir.clone();
                let target = id.clone();
                Some(
                    tokio::task::spawn_blocking(move || usb_factory(&root, &port, &target))
                        .await
                        .ok()
                        .flatten()
                        .unwrap_or_else(|| "failed".into()),
                )
            } else {
                let bytes = serde_json::json!({"factory":id}).to_string();
                let accepted = if using_lan {
                    lan.write(bytes.as_bytes()).await
                } else if let Some(l) = link.as_ref() {
                    l.write(bytes.as_bytes()).await.is_ok()
                } else {
                    false
                };
                (!accepted).then(|| "failed".into())
            };
            if let Some(state) = response {
                factory_reply = Some(DeviceEvent::Factory(id, state));
            }
        } else if let Some(frame) = provision {
            let delivered = if setup_usb {
                cable.write(&frame).await
            } else if let Some(l) = &link {
                l.write(&frame).await.is_ok()
            } else {
                false
            };
            if delivered {
                lan.setup_sent();
            } else {
                lan.answer_from(&serde_json::json!({"err":"link"}), setup_usb);
            }
        } else if let Some(guard) = trial
            .as_mut()
            .filter(|g| using_lan && update.is_none() && g.awaits_receipt(lan.flash()) && !engine.can_send_usage())
        {
            // No account has answered yet, and the board keeps new software
            // only after a usage frame: "no data" is one too. Never during the
            // transfer, which has the connection to itself.
            guard.ack = lan.write(br#"{"ok":false}"#).await;
        } else if update.is_none() && active != Route::Offline && !(using_lan && lan.scanning(now)) {
            let host = HostClock { utc_offset_secs: utc_offset, ..host };
            if let Some(o) = engine.next_outgoing(now, host) {
                let (bytes, label) = match &o {
                    Outgoing::Mini(bytes, _) => (bytes.clone(), "Mini"),
                    Outgoing::Usage(w) => (
                        w.payload.encode(MAX_WRITE),
                        match w.kind {
                            WriteKind::Poll => "Sending",
                            WriteKind::Heartbeat => "Heartbeat",
                            WriteKind::Attention => "Attention",
                            WriteKind::Event => "Event",
                            WriteKind::NoData => "No data",
                        },
                    ),
                    Outgoing::List(list) => (list.encode(), "Accounts"),
                    Outgoing::V2(w) => (w.bytes.clone(), v2_label(w.kind)),
                };
                if matches!(label, "Icon" | "Mini") {
                    log::debug!("{label}: {} bytes", bytes.len());
                } else if label == "Chats" {
                    // Titles and workspaces stay out of the log.
                    let n = serde_json::from_slice::<serde_json::Value>(&bytes)
                        .ok()
                        .and_then(|v| v["wc"]["c"].as_array().map(Vec::len))
                        .unwrap_or(0);
                    log::info!("{label}: {n} shown, {} bytes", bytes.len());
                } else {
                    log::info!("{label}: {}", String::from_utf8_lossy(&bytes));
                }
                let mut ble_timed_out = false;
                let result = if using_usb {
                    cable.write(&bytes).await.then_some(()).ok_or_else(|| "USB board did not answer".to_owned())
                } else if using_lan {
                    if lan.write(&bytes).await {
                        if matches!(&o, Outgoing::Usage(_)) {
                            if let Some(guard) = &mut trial {
                                guard.ack = true;
                            }
                        }
                        Ok(())
                    } else {
                        Err("Wi-Fi unavailable".to_string())
                    }
                } else if let Some(l) = link.as_ref().filter(|_| bluetooth) {
                    tokio::time::timeout(std::time::Duration::from_secs(2), l.write(&bytes)).await.map_or_else(
                        |_| {
                            ble_timed_out = true;
                            Err("Bluetooth write timed out".to_string())
                        },
                        |r| r.map_err(|e| e.to_string()),
                    )
                } else {
                    continue;
                };
                match result {
                    Ok(()) => {
                        // A successful Wi-Fi or USB settings write has a board receipt.
                        // Never log the whole frame. It can include the weather location.
                        if alternative && matches!(&o, Outgoing::Mini(_, None)) {
                            let picks = engine.settings().board_sounds();
                            if acknowledged_sounds != Some(picks) {
                                log::info!("{active:?} board acknowledged sounds {:?} and {:?}", picks.0, picks.1);
                                acknowledged_sounds = Some(picks);
                            }
                        }
                        if first_write {
                            log::info!(
                                "{} ms: first {active:?} payload acknowledged ({label})",
                                started.elapsed().as_millis()
                            );
                            first_write = false;
                        }
                        if active == Route::Bluetooth {
                            ble_answered = now;
                        }
                        // USB and Wi-Fi acknowledge in the board main loop. Schedule the
                        // next write sooner for initial sync and thumbnails, still one per tick with
                        // normal usage and alerts first. BLE has no such acknowledgement.
                        if alternative
                            && matches!(&o, Outgoing::V2(w) if matches!(w.kind, V2Kind::Icon | V2Kind::Chats | V2Kind::Night | V2Kind::Desk))
                        {
                            ticker.reset_after(Duration::from_millis(50));
                        }
                        engine.mark_outgoing(now, &o);
                        if matches!(o, Outgoing::Usage(_)) {
                            last_write_at = Some(now);
                        }
                    }
                    Err(e) => {
                        log::warn!("write failed: {e}");
                        if active == Route::Bluetooth
                            && (ble_timed_out || !link.as_ref().expect("connected").is_connected().await)
                        {
                            drop_link(&mut link).await;
                            device_events = None;
                            device = None;
                            link_state = LinkState::Searching;
                            reconnect.retry_in(now, 2);
                        }
                    }
                }
            }
        }

        // A write can have dropped the socket in this tick. Never publish
        // a link that already failed while delivering this frame.
        let network = network.filter(|_| lan.network().is_some());
        let live_lan = network.is_some();
        // A dropped write invalidates the pre-write Bluetooth sample.
        // The Wi-Fi edge wakes the next tick to verify the backup first.
        // Never publish a transient handover to an unverified peripheral.
        if using_lan && !live_lan && !cable.live() && bluetooth {
            ticker.reset_immediately();
            continue;
        }
        let on_wifi = live_lan && (using_lan || (!cable.live() && !bluetooth));
        let reachable = live_lan || bluetooth || cable.live();
        if update.is_none() && trial.is_none() && !waiting_for_pair {
            let failed = lan.search_failed() || matches!(link_state, LinkState::Searching | LinkState::NoAdapter(_));
            if let Some(line) = feedback.report(now, reachable, failed, lan.last_dial(), reconnect.last_start()) {
                log::info!("{line}");
            }
        }
        let wifi_connecting = feedback.connecting(now, Trigger::RetryWifi, live_lan, lan.handshaking());
        let ble_connecting = !ble_needs_permission
            && feedback.connecting(
                now,
                Trigger::Reconnect,
                bluetooth,
                connecting.is_some() && link_opts.handshaking.load(Ordering::Relaxed),
            );
        let _ = status.send(Status {
            using_lan: on_wifi,
            connections: Connections {
                monitor_brightness,
                wifi_handover: !on_wifi && (cable.live() || bluetooth) && choice.handover(started.elapsed()),
                weather_at: power_sample.filter(|s| now.abs_diff(s.0) < 75).and(weather_at),
                weather: power_sample.filter(|s| now.abs_diff(s.0) < 75).and(weather_sample),
                battery: power_sample.filter(|s| now.abs_diff(s.0) < 75).and_then(|s| s.1),
                vbus: power_sample.is_some_and(|s| now.abs_diff(s.0) < 75 && s.2),
                usb: cable.live(),
                usb_busy: cable.busy(),
                wifi: live_lan,
                wifi_connecting,
                signal: lan.signal(),
                ble_needs_permission,
                ble_connecting,
                usb_ver: cable.version(),
                wifi_ver: lan.version(),
                flash: lan.flash().cloned(),
            },
            board_id,
            bluetooth,
            can_provision,
            link: if cable.live() && !on_wifi {
                LinkState::Connected { key: cache.load().unwrap_or_default(), name: Some("USB cable".into()) }
            } else if let Some(ssid) = network.filter(|_| on_wifi) {
                LinkState::Connected { key: cache.load().unwrap_or_default(), name: Some(format!("Wi-Fi · {ssid}")) }
            } else if !bluetooth && (wifi_connecting || ble_connecting) {
                LinkState::Connecting
            } else if !bluetooth && matches!(link_state, LinkState::Connected { .. }) {
                LinkState::Searching
            } else {
                link_state.clone()
            },
            engine: engine.status(now),
            copilot: copilot.snapshot(),
            last_write_at,
            claude: claude.clone(),
            device: device.clone(),
            firmware_update: firmware_update.clone(),
            firmware_update_id,
        });
    }
}

fn usb_factory(root: &std::path::Path, port: &str, id: &str) -> Option<String> {
    use mini_display_flash::device;
    let _guard = crate::usb_install::lease(root).ok()?;
    crate::usb_install::verify_port(port, id).ok()?;
    device::check_free(port).ok()?;
    let info = device::query_json(port, "info", "id", Duration::from_millis(600)).ok()??;
    if info["id"] != id || info["env"] != "waveshare_amoled_216" || !info["ver"].as_str()?.starts_with("mini-") {
        return None;
    }
    crate::usb_install::verify_port(port, id).ok()?;
    let result =
        device::query_json(port, &format!("factory-reset-id {id}"), "factory", Duration::from_secs(4)).ok()??;
    (result["factory"] == "done" && result["id"] == id).then(|| "done".into())
}

/// The log's name for a board v2 write.
fn v2_label(kind: V2Kind) -> &'static str {
    match kind {
        V2Kind::Chats => "Chats",
        V2Kind::Desk => "Desk",
        V2Kind::Night => "Night",
        V2Kind::Bright => "Brightness",
        V2Kind::Icon => "Icon",
    }
}

/// Drop a link that stopped working. BlueZ still reports a zombie
/// connected, so it is disconnected first (bounded at 5 s), or the next
/// attempt would find it connected and reuse it.
async fn drop_link(link: &mut Option<DeviceLink>) {
    if let Some(l) = link.take().filter(DeviceLink::is_zombie) {
        l.close().await;
    }
}

/// One poll of every account, printed as the payload the device would get
/// (`mini-display --once`). No BLE.
pub fn once(paths: &Paths) -> i32 {
    let settings = match Settings::load(paths) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("config: {e}");
            return 1;
        }
    };
    let claude = usage::find_claude(settings.claude_path.as_deref(), &paths.home);
    let now = unix_now();
    let mut engine = Engine::new(settings.clone());
    engine.set_home(paths.home.clone());
    engine.set_appearance(mini_display_core::platform::system_appearance().unwrap_or_default());
    engine.restore_blocks(&backoff::load_blocks(&paths.usage_blocks_file()), now);
    // A blocked account isn't asked: a call during a block lengthens it.
    let blocked = engine.blocks(now);
    for (d, b) in &blocked {
        let provider = if settings.codex_dirs.contains(d) { usage::Provider::Codex } else { usage::Provider::Claude };
        let paused = usage::paused_message_by(provider, b.until, mini_display_core::platform::utc_offset_secs());
        println!("{}: {paused}", d.display());
    }
    // Nothing is known yet, so the idle source for every account (no message).
    let accounts: Vec<PathBuf> = settings.config_dirs.iter().filter(|d| !blocked.contains_key(*d)).cloned().collect();
    let plan = PollPlan {
        reason: mini_display_core::cadence::PollReason::Startup,
        plans: vec![probe::Plan::Usage; accounts.len()],
        accounts,
    };
    let results = poll_all(claude, plan, paths.home.clone(), paths.state_dir.clone());
    let codex_dirs: Vec<PathBuf> = settings.codex_dirs.iter().filter(|d| !blocked.contains_key(*d)).cloned().collect();
    let (codex_results, _) = poll_codex(codex_dirs, CreditCaches::default());
    let mut ok = false;
    for (d, r) in &results {
        match &r.result {
            Ok(r) if r.is_spend_only() => {
                ok = true;
                println!("{}: spend limit {}% used", d.display(), r.session_pct());
            }
            Ok(r) if r.no_session_limit() => {
                ok = true;
                println!("{}: no 5-hour limit, week {}%", d.display(), r.session_pct());
            }
            Ok(r) => {
                ok = true;
                println!(
                    "{}: session {}%{}, week {}%",
                    d.display(),
                    r.session_pct(),
                    if r.window_started() { "" } else { " (window not started)" },
                    r.week.as_ref().map_or(0, |w| w.pct)
                );
            }
            Err(e) => println!("{}: {e}", d.display()),
        }
    }
    for (d, polled) in &codex_results {
        match &polled.result {
            Ok(r) => {
                ok = true;
                let resets = r.resets.as_ref().map_or_else(
                    || "reset credits unknown".to_owned(),
                    |c| {
                        let mut s = format!("{} reset credit(s) held", c.held);
                        if let Some(t) = c.next_expiry() {
                            s += &format!(", next expires {}", t.format("%Y-%m-%d %H:%M UTC"));
                        }
                        s
                    },
                );
                let windows = match &r.session {
                    Some(w) => format!("5-hour {}%, week {}%", w.pct, r.week.as_ref().map_or(0, |w| w.pct)),
                    None => format!("no 5-hour limit, week {}%", r.session_pct()),
                };
                let source = match &polled.idle_miss {
                    Some(e) => format!(" (from the session log: {e})"),
                    None => String::new(),
                };
                println!("{} (Codex): {windows}, {resets}{source}", d.display());
                println!(
                    "  Codex payload: {}",
                    mini_display_core::Payload::from_reading(r, chrono::Utc::now()).to_json()
                );
            }
            Err(e) => println!("{} (Codex): {e}", d.display()),
        }
    }
    engine.on_poll_results(unix_now(), results);
    engine.on_codex_results(unix_now(), codex_results);
    if let Err(e) = backoff::save_blocks(&paths.usage_blocks_file(), &engine.blocks(unix_now())) {
        eprintln!("couldn't save usage blocks: {e}");
    }
    let host = HostClock {
        utc_offset_secs: mini_display_core::platform::utc_offset_secs(),
        prefers_12h: mini_display_core::platform::prefers_12h(),
    };
    if let Some(w) = engine.next_write(now, host) {
        println!("{}", String::from_utf8_lossy(&w.payload.encode(MAX_WRITE)));
    }
    // What a board that takes the account list would also get.
    engine.set_device_multi(true);
    if let Some(list) = engine.next_list_write(now) {
        println!("{}", String::from_utf8_lossy(&list.encode()));
    }
    // What a board v2 would also get (read-only: Orca's lists and a Desk
    // Status GET; icons are left out).
    let offset = mini_display_core::platform::utc_offset_secs();
    if let Some(cli) = mini_display_core::orca::find_orca(&paths.home) {
        engine.on_orca(mini_display_core::orca::poll_agents(&cli), now, offset);
        if let Ok(repos) = mini_display_core::orca::poll_repos(&cli) {
            engine.set_repos(repos);
        }
    }
    if engine.settings().desk_status {
        let url = engine.settings().desk_url.clone();
        engine.set_desk(match mini_display_core::desk::get_state(&url, mini_display_core::desk::DESK_TIMEOUT) {
            Ok(Some(d)) => mini_display_core::desk::DeskView::Known(d),
            _ => mini_display_core::desk::DeskView::Unknown,
        });
    }
    engine.set_locked(crate::board_v2_run::screen_locked());
    engine.set_device_v2(true);
    for _ in 0..20 {
        let Some(o) = engine.next_outgoing(now, host) else { break };
        if let Outgoing::V2(w) = &o {
            if w.kind == V2Kind::Icon {
                break;
            }
            println!("{}", String::from_utf8_lossy(&w.bytes));
        }
        engine.mark_outgoing(now, &o);
    }
    if ok {
        0
    } else {
        1
    }
}

// UDP connect only chooses the outgoing interface, without sending a packet.
fn network_route() -> Option<std::net::IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    Some(socket.local_addr().ok()?.ip())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wandering_reset_time_does_not_reread_the_cost_history() {
        use mini_display_core::usage::Provider;
        let key = |dir: &str, at| (PathBuf::from(dir), Provider::Claude, at);
        let old = [key("/a", Some(1_000_000))];
        assert!(!histories_moved(&old, &[key("/a", Some(1_000_059))]));
        assert!(histories_moved(&old, &[key("/a", Some(1_604_800))]));
        assert!(histories_moved(&old, &[key("/a", None)]));
        assert!(histories_moved(&old, &[key("/b", Some(1_000_000))]));
        assert!(histories_moved(&old, &[]));
    }

    #[test]
    fn recovery_begins_all_four_profiles_together_and_keeps_their_order() {
        let started = std::sync::atomic::AtomicUsize::new(0);
        let order = read_accounts(vec![3, 2, 1, 0], |i| {
            started.fetch_add(1, Ordering::SeqCst);
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            while started.load(Ordering::SeqCst) < 4 {
                assert!(std::time::Instant::now() < deadline, "serialized network calls");
                std::thread::yield_now();
            }
            i
        });
        assert_eq!(order, [3, 2, 1, 0]);
    }

    #[tokio::test]
    async fn unreadable_startup_never_writes_defaults_to_a_connected_board() {
        let root = std::env::temp_dir().join(format!("md-startup-{}", std::process::id()));
        let paths = Paths::under(&root);
        std::fs::create_dir_all(&paths.state_dir).unwrap();
        std::fs::write(&paths.config_file, [0xff]).unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        tx.send(Command::Shutdown).unwrap();
        assert!(startup_settings(&paths, &mut rx).await.is_none());
        std::fs::write(&paths.config_file, "menu_used = on\npercent_used = on\n").unwrap();
        let s = startup_settings(&paths, &mut rx).await.unwrap();
        assert!(s.menu_used && s.percent_used);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn info(ver: &str) -> DeviceInfo {
        DeviceInfo {
            env: "waveshare_amoled_216".into(),
            ver: ver.into(),
            rev: String::new(),
            ota_slot: 1,
            ota_proto: 1,
            multi_accounts: 0,
            wifi: 0,
            id: String::new(),
            mini: 0,
            board_v2: 0,
        }
    }

    #[test]
    fn a_reconnect_after_an_update_checks_the_version() {
        let check = |info: Option<&DeviceInfo>, now: i64, linked: Option<i64>, acked: Option<i64>| {
            restart_check("v1.10.0", false, 100, now, info, linked, acked)
        };
        let new = info("1.10.0");
        let old = info("v1.9.0");
        // The new version, with or without the v: done once the board acked a
        // payload and the link held.
        assert_eq!(check(Some(&new), 105, Some(104), None), None, "just connected");
        assert_eq!(check(Some(&new), 120, Some(104), Some(106)), None, "acked, not settled yet");
        assert_eq!(
            check(Some(&new), 126, Some(110), Some(106)),
            Some(FirmwareUpdate::Done { version: "v1.10.0".into(), at: 126, reinstall: false })
        );
        assert_eq!(check(Some(&new), 179, Some(104), None), None);
        assert!(matches!(check(Some(&new), 221, Some(104), None), Some(FirmwareUpdate::Failed { .. })));
        // The old version right after DONE may be the old firmware before its
        // restart; later, it went back.
        assert_eq!(check(Some(&old), 105, Some(104), Some(104)), None);
        let Some(FirmwareUpdate::Failed { error, .. }) = check(Some(&old), 121, Some(115), None) else {
            panic!("still the old version after the settle time")
        };
        assert!(error.contains("didn't take") && error.contains("v1.9.0"), "{error}");
        // No INFO (disconnected, or the read failed): wait, then say which.
        assert_eq!(check(None, 200, None, None), None);
        let Some(FirmwareUpdate::Failed { error, .. }) = check(None, 221, None, None) else { panic!() };
        assert!(error.contains("hasn't reconnected"), "{error}");
        let Some(FirmwareUpdate::Failed { error, .. }) = check(None, 221, Some(150), None) else { panic!() };
        assert!(error.contains("didn't say"), "{error}");
    }

    #[test]
    fn a_reinstall_reports_only_the_version_it_runs() {
        // The same version before and after: a board that went back to its
        // old copy reads the same, so the result says so rather than
        // claiming the new copy was kept.
        let same = info("v1.10.0");
        assert_eq!(
            restart_check("v1.10.0", true, 100, 126, Some(&same), Some(110), Some(106)),
            Some(FirmwareUpdate::Done { version: "v1.10.0".into(), at: 126, reinstall: true })
        );
    }

    #[test]
    fn only_a_finished_update_lets_another_start() {
        let v = || "v1".to_string();
        assert!(FirmwareUpdate::Starting { version: v() }.running());
        assert!(FirmwareUpdate::Confirming { version: v() }.running());
        assert!(FirmwareUpdate::Restarting { version: v(), since: 0, reinstall: false }.running());
        assert!(!FirmwareUpdate::Done { version: v(), at: 0, reinstall: false }.running());
        assert!(!FirmwareUpdate::Failed { version: v(), error: String::new(), at: 0 }.running());
    }

    #[test]
    fn a_request_needs_a_board_that_takes_updates() {
        let req = FirmwareRequest {
            wifi_board: None,
            developer: false,
            env: "waveshare_amoled_216".into(),
            version: "v1.10.0".into(),
            sha256: String::new(),
            id: 1,
        };
        let err = start_update(None, &req).err().unwrap();
        assert_eq!(err, "The board isn't connected over Bluetooth.");
    }

    // The board's "Next account" button: each press saves the next choice,
    // the most recent account included, and the engine takes it at once;
    // with one account it does nothing.
    #[test]
    fn next_account_button_cycles_and_applies() {
        use mini_display_core::usage::{SessionLimit, Window};
        let root = std::env::temp_dir().join(format!("cm-daemon-next-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::under(&root);
        std::fs::create_dir_all(&paths.state_dir).unwrap();
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::write(&paths.config_file, format!("config_dirs = {}, {}\ncodex_dirs =\n", a.display(), b.display()))
            .unwrap();
        let now = unix_now();
        let reading = |pct| mini_display_core::UsageReading {
            session: Some(Window { pct, resets_at: None }),
            session_limit: SessionLimit::Applies,
            ..Default::default()
        };
        let mut engine = Engine::new(Settings::load(&paths).unwrap());
        engine.on_poll_results(now, vec![(a.clone(), Ok(reading(10))), (b.clone(), Ok(reading(5)))]);
        assert_eq!(engine.status(now).active_account, Some(a.clone()), "the highest, before any rise");
        let mut claude = None;
        let chosen = |e: &Engine| e.settings().device_account.clone();
        next_device_account(&paths, &mut engine, &mut claude, now);
        assert_eq!(chosen(&engine), Some(a.clone()), "a, chosen: the same numbers, shown without \"Auto:\"");
        assert_eq!(Settings::load(&paths).unwrap().device_account, Some(a.clone()), "saved");
        next_device_account(&paths, &mut engine, &mut claude, now);
        assert_eq!(chosen(&engine), Some(b.clone()));
        assert_eq!(engine.status(now).active_account, Some(b.clone()), "taken at once");
        next_device_account(&paths, &mut engine, &mut claude, now);
        assert_eq!(chosen(&engine), None, "round to the most recent account (a)");
        assert!(!std::fs::read_to_string(&paths.config_file).unwrap().contains("device_account"));
        assert_eq!(engine.status(now).active_account, Some(a.clone()));

        std::fs::write(&paths.config_file, format!("config_dirs = {}\ncodex_dirs =\n", a.display())).unwrap();
        let mut engine = Engine::new(Settings::load(&paths).unwrap());
        engine.on_poll_results(now, vec![(a, Ok(reading(10)))]);
        next_device_account(&paths, &mut engine, &mut claude, now);
        assert!(!std::fs::read_to_string(&paths.config_file).unwrap().contains("device_account"), "one account");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn independent_receipts_promote_and_fall_back_without_two_writers() {
    assert_eq!(preferred(false, false, false), Route::Offline);
    assert_eq!(preferred(false, false, true), Route::Bluetooth);
    assert_eq!(preferred(false, true, true), Route::Wifi);
    assert_eq!(preferred(true, true, true), Route::Wifi);
    assert_eq!(preferred(true, false, false), Route::Usb);
}
