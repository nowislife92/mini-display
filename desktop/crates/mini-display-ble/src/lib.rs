//! Mini Display links through CoreBluetooth. Reuse one adapter per runtime.
//! Reconnect using the cached peripheral UUID, even if macOS let go of
//! the keyboard link. A failed attempt may just mean the board is away.
//! Explicit bond removal handles encryption failures. A shared advertised
//! name alone cannot identify the failing peripheral.
//!
//! The optional service scan is for first-time setup. See [`Reconnect`]
//! for backoff and [`spawn_watcher`] for early wakeups.

#![warn(missing_docs)]

mod bluetooth;
pub mod ota;
pub mod reconnect;
mod watch;
pub mod wifi;

pub use bluetooth::Bluetooth;
pub use ota::DeviceInfo;
pub use reconnect::Reconnect;
pub use watch::{should_wake, spawn_watcher, Sighting, Wake, Wakeups};

use std::fs;
use std::io;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use btleplug::api::{Central, Characteristic, Peripheral as _, RetrievePeripheralsOptions, ScanFilter, WriteType};
use btleplug::platform::{Adapter, Peripheral};
use futures::{Stream, StreamExt};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

pub use mini_display_core::DEVICE_NAME;

/// Custom data service.
pub const SERVICE_UUID: Uuid = Uuid::from_u128(0x4c41555a_4465_7669_6365_000000000001);
/// Host writes JSON here.
pub const RX_UUID: Uuid = Uuid::from_u128(0x4c41555a_4465_7669_6365_000000000002);
/// Device notifications: write acks (`{"ack":true}`, a [`DeviceEvent`];
/// `{"err":true}`, unused), the [`DeviceEvent`]s an alert's end or a button
/// sends, and firmware-update replies.
pub const TX_UUID: Uuid = Uuid::from_u128(0x4c41555a_4465_7669_6365_000000000003);
/// Device-initiated refresh request (notify `0x01`).
pub const REQ_UUID: Uuid = Uuid::from_u128(0x4c41555a_4465_7669_6365_000000000004);
/// Read: the board's env, firmware version and update slot ([`DeviceInfo`]).
pub const INFO_UUID: Uuid = Uuid::from_u128(0x4c41555a_4465_7669_6365_000000000005);
/// Firmware update frames ([`ota`]); replies come back on TX.
pub const OTA_UUID: Uuid = Uuid::from_u128(0x4c41555a_4465_7669_6365_000000000006);
/// Standard HID service, which the device also exposes.
pub const HID_SERVICE_UUID: Uuid = Uuid::from_u128(0x00001812_0000_1000_8000_00805f9b34fb);

/// Largest payload written in one go. The firmware's RX buffer is 512 bytes;
/// writes use write-with-response, which the stacks split into a long write
/// when it exceeds the MTU.
pub const MAX_WRITE: usize = 500;

/// Link failures.
#[derive(Debug)]
pub enum LinkError {
    /// No Bluetooth adapter, or it is off.
    NoAdapter(String),
    /// No paired / OS-connected Clawdmeter.
    NotFound,
    /// The connect, discovery or a write failed.
    Ble(btleplug::Error),
    /// A local CoreBluetooth callback did not arrive.
    CallbackTimeout(&'static str),
    /// The connect or discovery took too long.
    Timeout(&'static str),
    /// The device lacks the data service's RX characteristic.
    MissingCharacteristic,
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LinkError::NoAdapter(s) => write!(f, "no Bluetooth adapter: {s}"),
            LinkError::NotFound => write!(f, "no paired {DEVICE_NAME} found"),
            LinkError::Ble(e) => write!(f, "BLE error: {e}"),
            LinkError::CallbackTimeout(what) => write!(f, "CoreBluetooth did not reply during {what}"),
            LinkError::Timeout(what) => write!(f, "timed out during {what}"),
            LinkError::MissingCharacteristic => write!(f, "device has no Mini Display data channel"),
        }
    }
}

impl std::error::Error for LinkError {}

impl LinkError {
    /// The [`DeviceLink::open`] that failed with this got as far as
    /// connecting to a device (or found one connected).
    pub fn reached_device(&self) -> bool {
        !matches!(self, LinkError::NoAdapter(_) | LinkError::NotFound | LinkError::CallbackTimeout(_))
    }
}

impl From<btleplug::Error> for LinkError {
    fn from(e: btleplug::Error) -> Self {
        LinkError::Ble(e)
    }
}

/// The one-line address cache.
#[derive(Debug, Clone)]
pub struct AddressCache {
    path: PathBuf,
}

impl AddressCache {
    /// Cache at `path` (normally `Paths::ble_address_file()`).
    pub fn new(path: impl Into<PathBuf>) -> Self {
        AddressCache { path: path.into() }
    }

    /// The cached CoreBluetooth peripheral UUID.
    pub fn load(&self) -> Option<String> {
        let raw = fs::read_to_string(&self.path).ok()?;
        let key = raw.lines().next()?.trim().to_owned();
        if Uuid::parse_str(&key).is_err() {
            let _ = fs::remove_file(&self.path);
            return None;
        }
        Some(key)
    }

    /// Remember a device key.
    pub fn save(&self, key: &str) -> io::Result<()> {
        if let Some(d) = self.path.parent() {
            fs::create_dir_all(d)?;
        }
        fs::write(&self.path, format!("{key}\n"))
    }

    /// Drop the cache, but only if it still holds `key` (another process may
    /// have re-cached a different device meanwhile).
    pub fn invalidate(&self, key: &str) {
        if self.load().is_some_and(|k| k.eq_ignore_ascii_case(key)) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Stable CoreBluetooth identifier used to retrieve the same peripheral.
pub fn peripheral_key(p: &Peripheral) -> String {
    p.id().to_string()
}

/// Connect / discovery knobs.
#[derive(Debug, Clone)]
pub struct LinkOptions {
    /// Bound on `connect()`; CoreBluetooth can otherwise wedge forever on a
    /// half-open HID link.
    pub connect_timeout: Duration,
    /// Bound on GATT discovery.
    pub discover_timeout: Duration,
    /// Bound on the REQ subscription (optional; polling works without it).
    pub subscribe_timeout: Duration,
    /// Fall back to a service-filtered scan when no known device is found
    /// (first-time setup only).
    pub allow_scan: bool,
    /// How long that scan runs.
    pub scan_time: Duration,
    /// A peripheral answered; discovery and subscription are in progress.
    pub handshaking: Arc<AtomicBool>,
}

impl Default for LinkOptions {
    fn default() -> Self {
        LinkOptions {
            connect_timeout: Duration::from_secs(20),
            discover_timeout: Duration::from_secs(15),
            subscribe_timeout: Duration::from_secs(10),
            allow_scan: false,
            scan_time: Duration::from_secs(8),
            handshaking: Arc::default(),
        }
    }
}

/// A candidate device the OS knows about.
#[derive(Debug, Clone)]
pub struct Candidate {
    /// The btleplug handle.
    pub peripheral: Peripheral,
    /// Cache key.
    pub key: String,
    /// Advertised / cached name.
    pub name: Option<String>,
    /// Exposes the custom data service (unambiguous).
    pub has_service: bool,
}

pub(crate) async fn describe(p: Peripheral) -> Candidate {
    let props = p.properties().await.ok().flatten();
    let name = props.as_ref().and_then(|pr| pr.local_name.clone());
    let has_service = props.as_ref().is_some_and(|pr| pr.services.contains(&SERVICE_UUID))
        || p.services().iter().any(|s| s.uuid == SERVICE_UUID);
    Candidate { key: peripheral_key(&p), peripheral: p, name, has_service }
}

/// True when a candidate is ours: the custom service alone is enough; the
/// HID service (shared with every keyboard) needs the exact name.
pub fn accept(name: Option<&str>, has_service: bool) -> bool {
    has_service || name == Some(DEVICE_NAME) || name == Some("Clawdmeter")
}

/// Pick among accepted candidates: the cached key first, else the first.
pub fn choose<'a>(cands: &'a [Candidate], cached: Option<&str>) -> Option<&'a Candidate> {
    connect_order(cands, cached).into_iter().next()
}

/// The order to try candidates in: the cached key first, then the rest as
/// listed. Trying them all means a second paired unit that is switched off
/// (e.g. the board that was swapped out) can't block the one that's on.
pub fn connect_order<'a>(cands: &'a [Candidate], cached: Option<&str>) -> Vec<&'a Candidate> {
    let is_cached = |c: &Candidate| cached.is_some_and(|k| c.key.eq_ignore_ascii_case(k));
    cands.iter().filter(|c| is_cached(c)).chain(cands.iter().filter(|c| !is_cached(c))).collect()
}

/// List Clawdmeters the OS already knows, without scanning.
pub async fn known_devices(adapter: &Adapter) -> Vec<Candidate> {
    let list: Vec<Peripheral> = adapter
        .retrieve_peripherals(RetrievePeripheralsOptions {
            identifiers: None,
            services: Some(vec![SERVICE_UUID, HID_SERVICE_UUID]),
        })
        .await
        .unwrap_or_default();

    let mut out = Vec::new();
    for p in list {
        let c = describe(p).await;
        if !accept(c.name.as_deref(), c.has_service) {
            continue;
        }

        out.push(c);
    }
    out
}

/// Scan for advertisements of the data service (first-time setup). Lists
/// Includes accepted peripherals the adapter has seen since launch.
pub async fn scan(adapter: &Adapter, time: Duration) -> Vec<Candidate> {
    if adapter.start_scan(ScanFilter { services: vec![SERVICE_UUID] }).await.is_err() {
        return Vec::new();
    }
    tokio::time::sleep(time).await;
    let _ = adapter.stop_scan().await;
    let mut out = Vec::new();
    for p in adapter.peripherals().await.unwrap_or_default() {
        let c = describe(p).await;
        if accept(c.name.as_deref(), c.has_service) {
            out.push(c);
        }
    }
    out
}

/// Consecutive failed writes after which a link that still claims to be
/// connected is treated as dead. Tolerate a single transient write failure.
pub const ZOMBIE_WRITE_FAILURES: u32 = 2;

/// Counts consecutive write failures (the zombie-link breaker).
#[derive(Debug, Default)]
pub struct WriteHealth {
    failures: AtomicU32,
}

impl WriteHealth {
    /// Record one write outcome.
    pub fn record(&self, ok: bool) {
        if ok {
            self.failures.store(0, Ordering::Relaxed);
        } else {
            self.failures.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Too many failures in a row: abandon the link.
    pub fn is_zombie(&self) -> bool {
        self.failures.load(Ordering::Relaxed) >= ZOMBIE_WRITE_FAILURES
    }
}

/// True when a connect error is macOS's stale-bond failure (CBErrorDomain
/// code 15, "Failed to encrypt the connection").
pub fn is_encryption_error(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    m.contains("code=15") || m.contains("encrypt")
}

/// `CLAWDMETER_BLE_ADDRESS` pins the CoreBluetooth UUID to try first.
pub fn pinned_address() -> Option<String> {
    std::env::var("CLAWDMETER_BLE_ADDRESS").ok().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

/// What the device asks or tells the app through its notifications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceEvent {
    /// Fuel gauge reading and external power.
    Battery(Option<u8>, bool, Option<(i16, u8)>, Option<i64>),
    /// A locally triggered forecast notice.
    Weather(String),
    /// Outcome sent by the board after a physical factory reset decision.
    Factory(String, String),
    /// Result of the owner-only Wi-Fi setup write.
    Wifi(serde_json::Value),
    /// REQ: it has no data yet and wants a payload.
    Refresh,
    /// TX `{"dismiss":true}`: the alert ended on the device (a tap, or its
    /// own timeout).
    Dismissed,
    /// TX `{"next":true}`: a button set to "Next account" was pressed.
    NextAccount,
    /// TX `{"ack":true}`: a payload parsed on the board (sent after the
    /// board has taken it, so a freshly updated image is kept).
    Ack,
    /// Board v2, TX `{"desk":"cycle"}`: switch Desk Status to the next state.
    DeskCycle,
    /// Board v2, TX `{"desk":"here"|"phone"|"away"}`: the board's picker (or
    /// button) chose this state.
    DeskPick(String),
    /// Board v2, TX `{"hide":[ids]}`: the owner hid these chats on the board.
    Hide(Vec<String>),
    /// Board v2, TX `{"night":1|0}`: the owner turned the night clock on or off.
    NightToggle(bool),
    /// Board-local edits. Only the changed levels are authoritative.
    Brightness {
        /// Day step (0–9). A day press also chooses Manual.
        day: Option<u8>,
        /// Night step (0–9), independent of the day source.
        night: Option<u8>,
        /// Nonzero for durable edits. Older firmware reports a single level.
        revision: u32,
    },
    /// Board v2, TX `{"need":key}`: the board lacks this icon.
    NeedIcon(String),
}

/// The device's events, in order.
pub type DeviceEvents = mpsc::UnboundedReceiver<DeviceEvent>;

/// Read one notification. TX also carries the nack (`{"err":true}`, a
/// payload that didn't parse), which means nothing here.
pub fn device_event(uuid: Uuid, value: &[u8]) -> Option<DeviceEvent> {
    if uuid == REQ_UUID {
        return Some(DeviceEvent::Refresh);
    }
    if uuid != TX_UUID {
        return None;
    }
    if let Some(ev) = v2_event(value) {
        return Some(ev);
    }
    let text: String = std::str::from_utf8(value).ok()?.chars().filter(|c| !c.is_whitespace()).collect();
    if text.contains("\"dismiss\":true") {
        Some(DeviceEvent::Dismissed)
    } else if text.contains("\"next\":true") {
        Some(DeviceEvent::NextAccount)
    } else {
        text.contains("\"ack\":true").then_some(DeviceEvent::Ack)
    }
}

/// Board v2's TX messages, parsed as JSON (anything malformed is nothing).
fn v2_event(value: &[u8]) -> Option<DeviceEvent> {
    let v: serde_json::Value = serde_json::from_slice(value).ok()?;
    let o = v.as_object()?;
    if let (Some(state), Some(id)) = (o.get("factory").and_then(|s| s.as_str()), o.get("id").and_then(|s| s.as_str())) {
        return matches!(state, "done" | "failed" | "cancelled").then(|| DeviceEvent::Factory(id.into(), state.into()));
    }
    if let Some(w) = o.get("wifi").filter(|w| w.is_object()) {
        return Some(DeviceEvent::Wifi(w.clone()));
    }
    match o.get("desk").and_then(|d| d.as_str()) {
        Some("cycle") => return Some(DeviceEvent::DeskCycle),
        Some(w @ ("here" | "phone" | "away")) => return Some(DeviceEvent::DeskPick(w.to_owned())),
        Some(_) => return None,
        None => {}
    }
    if let Some(ids) = o.get("hide").and_then(|h| h.as_array()) {
        let ids: Vec<String> = ids
            .iter()
            .filter_map(|i| i.as_str())
            .filter(|i| i.len() == 8 && i.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_owned)
            .collect();
        return (!ids.is_empty()).then_some(DeviceEvent::Hide(ids));
    }
    if let Some(n) = o.get("night").and_then(serde_json::Value::as_u64) {
        return (n <= 1).then_some(DeviceEvent::NightToggle(n == 1));
    }
    if let Some(br) = o.get("br").and_then(|b| b.as_object()) {
        if let Some(r) = br.get("r") {
            let revision = u32::try_from(r.as_u64()?).ok()?;
            let step = |key: &str| match br.get(key)?.as_i64()? {
                -1 => Some(None),
                n @ 0..=9 => Some(Some(n as u8)),
                _ => None,
            };
            let (day, night) = (step("d")?, step("n")?);
            return (revision != 0 && (day.is_some() || night.is_some())).then_some(DeviceEvent::Brightness {
                day,
                night,
                revision,
            });
        }
        let night = match br.get("m").and_then(|m| m.as_str())? {
            "n" => true,
            "d" => false,
            _ => return None,
        };
        let level = br.get("l").and_then(serde_json::Value::as_u64).filter(|l| *l <= 9)? as u8;
        return Some(DeviceEvent::Brightness {
            day: (!night).then_some(level),
            night: night.then_some(level),
            revision: 0,
        });
    }
    if let Some(pct) = o.get("battery").and_then(|v| v.as_i64()) {
        return (-1..=100).contains(&pct).then(|| {
            let wx = o
                .get("wx")
                .and_then(|x| Some((i16::try_from(x[0].as_i64()?).ok()?, u8::try_from(x[1].as_u64()?).ok()?)));
            DeviceEvent::Battery(
                u8::try_from(pct).ok(),
                o.get("vbus").and_then(|v| v.as_bool()).unwrap_or_default(),
                wx,
                o.get("wx_at").and_then(|v| v.as_i64()),
            )
        });
    }
    if let Some(title) = o.get("weather").and_then(|v| v.as_str()) {
        return (title.len() <= 64 && (title.starts_with("Rain in ") || title == "Freezing tonight"))
            .then(|| DeviceEvent::Weather(title.to_owned()));
    }
    if let Some(k) = o.get("need").and_then(|k| k.as_str()) {
        return (k.len() == 6 && k.bytes().all(|b| b.is_ascii_hexdigit())).then(|| DeviceEvent::NeedIcon(k.to_owned()));
    }
    None
}

/// An open GATT link.
pub struct DeviceLink {
    peripheral: Peripheral,
    rx: Characteristic,
    key: String,
    name: Option<String>,
    health: WriteHealth,
    /// What INFO said (firmware older than INFO has none).
    info: Option<DeviceInfo>,
    /// The update characteristic, when the firmware has one.
    ota: Option<Characteristic>,
    /// Where the forwarder sends update replies while an update runs.
    replies: ReplyTap,
    /// Dropping it stops the notification forwarder.
    _forwarder: Option<oneshot::Sender<()>>,
}

/// The running update's reply channel, if any.
type ReplyTap = Arc<Mutex<Option<mpsc::UnboundedSender<ota::Reply>>>>;

impl std::fmt::Debug for DeviceLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceLink").field("key", &self.key).field("name", &self.name).finish()
    }
}

// A missing CoreBluetooth callback must not keep an attempt in Connecting
// forever or hold up a healthy cable / Wi-Fi route during a link check.
async fn callback<T>(
    stage: &'static str,
    budget: Duration,
    future: impl std::future::Future<Output = T>,
) -> Result<T, LinkError> {
    tokio::time::timeout(budget, future).await.map_err(|_| LinkError::CallbackTimeout(stage))
}

async fn connected(p: &Peripheral) -> bool {
    matches!(callback("connection state", Duration::from_millis(750), p.is_connected()).await, Ok(Ok(true)))
}

impl DeviceLink {
    /// Find, connect, discover and subscribe on `bluetooth`'s adapter. On a
    /// failed connect the address cache is dropped (if it pointed at that
    /// device); on macOS only when the bond is stale.
    pub async fn open(
        bluetooth: &Bluetooth,
        cache: &AddressCache,
        opts: &LinkOptions,
    ) -> Result<(DeviceLink, DeviceEvents), LinkError> {
        let (adapter, at) = bluetooth.adapter_at().await?;
        let adapter = &adapter;
        // Keep the adapter. Clearing it disconnects every peripheral it tracks.
        let cached = pinned_address().or_else(|| cache.load());
        let mut cands = callback("connected board lookup", Duration::from_secs(3), known_devices(adapter)).await?;
        // Bonded but not connected to the OS: a connect that times out means
        // the device is away, not that the cache is wrong.
        let mut reaching = false;
        if cands.is_empty() {
            cands =
                callback("paired board lookup", Duration::from_secs(3), bonded_by_address(adapter, cached.as_deref()))
                    .await?;
            reaching = !cands.is_empty();
        }
        if cands.is_empty() && opts.allow_scan {
            cands = callback("scan", opts.scan_time + Duration::from_secs(3), scan(adapter, opts.scan_time)).await?;
        }
        let mut last_err = LinkError::NotFound;
        for cand in connect_order(&cands, cached.as_deref()) {
            let result = Self::connect(cand.clone(), opts, bluetooth, at.lost_connections).await;
            opts.handshaking.store(false, Ordering::Relaxed);
            match result {
                Ok(ok) => {
                    if cached.as_deref() != Some(cand.key.as_str()) {
                        let _ = cache.save(&cand.key);
                    }
                    return Ok(ok);
                }
                Err(LinkError::Timeout("connect")) if reaching => {
                    // Off or out of range: keep the cache, and stay NotFound
                    // so the daemon doesn't log every attempt.
                    log::debug!("{} didn't answer a connect", cand.key);
                }
                Err(e) => {
                    log::debug!("connect to {} failed: {e}", cand.key);
                    let stale_bond = is_encryption_error(&e.to_string());
                    if stale_bond {
                        log::warn!(
                            "Encryption failed for {}. Forget that board in Bluetooth settings, then pair it again.",
                            cand.key
                        );
                    }
                    // On macOS the identifier names the bonded board, so a
                    // transient failure (edge of range, a reboot, a service
                    // discovery that times out while the system still holds
                    // the link) doesn't make it wrong. Dropping it would leave
                    // the by-identifier retry nothing to try once the system
                    // lets the link go, and the board was never found again.
                    // Only a stale bond makes it wrong there.
                    if stale_bond {
                        cache.invalidate(&cand.key);
                    }
                    last_err = e;
                }
            }
        }
        Err(last_err)
    }

    /// Connect to a specific candidate, found on `bluetooth`'s adapter when
    /// `lost_at` connections had been lost.
    async fn connect(
        cand: Candidate,
        opts: &LinkOptions,
        bluetooth: &Bluetooth,
        lost_at: u64,
    ) -> Result<(DeviceLink, DeviceEvents), LinkError> {
        let p = cand.peripheral;
        if !callback("connection state", Duration::from_secs(2), p.is_connected()).await?.unwrap_or(false) {
            let r = match tokio::time::timeout(opts.connect_timeout, p.connect()).await {
                Ok(r) => r.map_err(LinkError::Ble),
                Err(_) => Err(LinkError::Timeout("connect")),
            };
            if let Err(e) = r {
                {
                    let _ = tokio::time::timeout(Duration::from_secs(5), p.disconnect()).await;
                    return Err(e);
                }
            }
        }
        opts.handshaking.store(true, Ordering::Relaxed);
        tokio::time::timeout(opts.discover_timeout, p.discover_services())
            .await
            .map_err(|_| LinkError::Timeout("service discovery"))??;
        let chars = p.characteristics();
        let rx = chars
            .iter()
            .find(|c| c.uuid == RX_UUID && c.service_uuid == SERVICE_UUID)
            .cloned()
            .ok_or(LinkError::MissingCharacteristic)?;
        let (tx, events) = mpsc::unbounded_channel();
        let notifying: Vec<_> = chars
            .iter()
            .filter(|c| (c.uuid == REQ_UUID || c.uuid == TX_UUID) && c.service_uuid == SERVICE_UUID)
            .cloned()
            .collect();
        let mut forwarder = None;
        let replies = ReplyTap::default();
        if !notifying.is_empty() {
            // Listen before subscribing: the device fires its REQ notify
            // inside the subscribe (it asks only when it has no data yet).
            match callback("notification stream", Duration::from_secs(2), p.notifications()).await? {
                Ok(stream) => {
                    forwarder = Some(spawn_event_forwarder(stream, tx, replies.clone(), bluetooth.clone(), lost_at))
                }
                Err(e) => log::warn!("no notification stream: {e}"),
            }
        }
        for c in &notifying {
            let what = if c.uuid == REQ_UUID { "refresh" } else { "device event" };
            match tokio::time::timeout(opts.subscribe_timeout, p.subscribe(c)).await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => log::warn!("{what} subscription unavailable: {e}"),
                Err(_) => log::warn!("{what} subscription timed out; carrying on without it"),
            }
        }

        let ours = |u: Uuid| chars.iter().find(|c| c.uuid == u && c.service_uuid == SERVICE_UUID).cloned();
        let ota = ours(OTA_UUID);
        let info = match ours(INFO_UUID) {
            Some(c) => match tokio::time::timeout(opts.subscribe_timeout, p.read(&c)).await {
                Ok(Ok(v)) => DeviceInfo::parse(&v),
                Ok(Err(e)) => {
                    log::warn!("couldn't read the board's info: {e}");
                    None
                }
                Err(_) => {
                    log::warn!("reading the board's info timed out");
                    None
                }
            },
            None => None,
        };
        let link = DeviceLink {
            key: cand.key,
            name: cand.name,
            peripheral: p,
            rx,
            health: WriteHealth::default(),
            info,
            ota,
            replies,
            _forwarder: forwarder,
        };
        Ok((link, events))
    }

    /// Write one payload (already encoded to at most [`MAX_WRITE`] bytes).
    pub async fn write(&self, data: &[u8]) -> Result<(), LinkError> {
        let r = match tokio::time::timeout(
            Duration::from_secs(10),
            self.peripheral.write(&self.rx, data, WriteType::WithResponse),
        )
        .await
        {
            Ok(r) => r.map_err(LinkError::Ble),
            Err(_) => Err(LinkError::Timeout("write")),
        };
        self.health.record(r.is_ok());
        if self.health.is_zombie() {
            log::warn!("{ZOMBIE_WRITE_FAILURES} writes in a row failed on a live-looking link; dropping it");
        }
        r
    }

    /// A backup transport is live only if this board actually answered.
    /// Reading INFO does not consume the firmware's usage slot.
    pub async fn ping(&self) -> bool {
        let Some(c) = self
            .peripheral
            .characteristics()
            .into_iter()
            .find(|c| c.uuid == INFO_UUID && c.service_uuid == SERVICE_UUID)
        else {
            return false;
        };
        matches!(tokio::time::timeout(Duration::from_millis(650),self.peripheral.read(&c)).await,
            Ok(Ok(data)) if DeviceInfo::parse(&data).is_some_and(|d|self.info.as_ref().is_some_and(|i|i.id==d.id)))
    }
    /// Still connected? False once writes keep failing (a zombie link), so
    /// the caller drops it and reconnects.
    pub async fn is_connected(&self) -> bool {
        !self.is_zombie() && connected(&self.peripheral).await
    }

    /// Writes keep failing on a link the stack still reports connected.
    pub fn is_zombie(&self) -> bool {
        self.health.is_zombie()
    }

    /// Drop this app’s GATT connection. The system can keep the HID link.
    pub async fn close(&self) {
        let _ = tokio::time::timeout(Duration::from_secs(5), self.peripheral.disconnect()).await;
    }

    /// Cache key (address).
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Device name, if known.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// CoreBluetooth peripheral identifier.
    pub fn id(&self) -> String {
        self.peripheral.id().to_string()
    }

    /// What the board's INFO characteristic said on connect (`None`:
    /// firmware from before INFO, or the read failed).
    pub fn info(&self) -> Option<&DeviceInfo> {
        self.info.as_ref()
    }

    /// A handle that sends a firmware update over this link, when the board
    /// takes one ([`DeviceInfo::can_update`]). It shares the connection, so
    /// it works only while this link is up.
    pub fn updater(&self) -> Option<Updater> {
        let ota = self.ota.clone()?;
        let info = self.info.clone().filter(DeviceInfo::can_update)?;
        Some(Updater {
            peripheral: self.peripheral.clone(),
            ota,
            info,
            replies: self.replies.clone(),
            with_response: false,
        })
    }
}

/// How far a firmware update has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateProgress {
    /// Waiting for the board to accept BEGIN.
    Starting,
    /// The board asks on its screen; someone has `secs` seconds to tap it or
    /// press a button.
    Confirming {
        /// How long the board waits.
        secs: u8,
    },
    /// `done` of `total` bytes written to the board's flash.
    Sending {
        /// Bytes acknowledged.
        done: u32,
        /// Image size.
        total: u32,
    },
    /// Every byte is in; the board is checking the image.
    Verifying,
}

/// Why an update stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    /// The board refused or stopped it (an `OtaErr` code).
    Board(u8),
    /// A write failed or the link dropped.
    Link(String),
    /// The encrypted transfer lost its peer.
    Wifi,
    /// The board went quiet.
    Timeout(&'static str),
    /// The link dropped after END, before DONE: the board may well be
    /// restarting into the new firmware. Check its version once it's back.
    LostAfterEnd,
    /// The image doesn't fit the protocol (empty, too large, or an env
    /// BEGIN can't carry).
    BadImage(&'static str),
    /// [`Updater::run`]'s cancel flag was set.
    Cancelled,
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UpdateError::Wifi => f.write_str("Wi-Fi disconnected. Reconnect and try the update again."),
            UpdateError::Board(c) => f.write_str(ota::error_message(*c)),
            UpdateError::Link(e) => write!(f, "The Bluetooth link failed: {e}"),
            UpdateError::Timeout(what) => write!(f, "The board stopped answering while {what}."),
            UpdateError::LostAfterEnd => f.write_str("The board disconnected before confirming the update."),
            UpdateError::BadImage(why) => f.write_str(why),
            UpdateError::Cancelled => f.write_str("The update was cancelled."),
        }
    }
}

impl std::error::Error for UpdateError {}

/// How long BEGIN may take to be accepted.
const READY_TIMEOUT: Duration = Duration::from_secs(20);
/// No reply this long with frames unacknowledged: send them again.
const QUIET_REWIND: Duration = Duration::from_millis(1500);
/// No new byte acknowledged this long: give up.
const NO_PROGRESS: Duration = Duration::from_secs(30);
/// How long the board may take to check the image after END.
const DONE_TIMEOUT: Duration = Duration::from_secs(30);

/// Sends a firmware image over a [`DeviceLink`] (from [`DeviceLink::updater`]).
#[derive(Clone)]
pub struct Updater {
    peripheral: Peripheral,
    ota: Characteristic,
    info: DeviceInfo,
    replies: ReplyTap,
    with_response: bool,
}

impl std::fmt::Debug for Updater {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Updater").field("info", &self.info).finish()
    }
}

/// Clears the reply tap when an update ends, however it ends.
struct TapGuard(ReplyTap);

impl Drop for TapGuard {
    fn drop(&mut self) {
        if let Ok(mut t) = self.0.lock() {
            *t = None;
        }
    }
}

impl Updater {
    /// What the board said about itself when the link opened.
    pub fn info(&self) -> &DeviceInfo {
        &self.info
    }

    /// Send every data frame with response from the start (slower; what a
    /// stalled transfer falls back to anyway). For testing that path.
    pub fn with_response(mut self) -> Self {
        self.with_response = true;
        self
    }

    /// Send `image` (an application image, not a merged one: see
    /// `mini_display_flash::device::app_image`) built for `env`. Returns once
    /// the board has checked it and is restarting into it. `cancel` stops it
    /// before the board starts checking the image, and tells the board to
    /// drop it. Any other failure with the link still up drops it too, so the
    /// board doesn't sit on its update screen.
    pub async fn run(
        &self,
        image: &[u8],
        env: &str,
        progress: impl FnMut(UpdateProgress),
        cancel: &AtomicBool,
    ) -> Result<(), UpdateError> {
        let r = self.send(image, env, progress, cancel).await;
        if matches!(r, Err(UpdateError::Timeout(_) | UpdateError::Link(_) | UpdateError::Cancelled))
            && connected(&self.peripheral).await
        {
            let abort = self.write(&ota::ABORT_FRAME, WriteType::WithResponse);
            let _ = tokio::time::timeout(Duration::from_secs(3), abort).await;
        }
        r
    }

    async fn send(
        &self,
        image: &[u8],
        env: &str,
        mut progress: impl FnMut(UpdateProgress),
        cancel: &AtomicBool,
    ) -> Result<(), UpdateError> {
        use sha2::{Digest, Sha256};
        if image.is_empty() {
            return Err(UpdateError::BadImage("The firmware image is empty."));
        }
        let size = u32::try_from(image.len()).map_err(|_| UpdateError::BadImage("The firmware image is too large."))?;
        if env.is_empty() || env.len() > ota::ENV_MAX {
            return Err(UpdateError::BadImage("The firmware names no board."));
        }
        let (tx, mut rx) = mpsc::unbounded_channel();
        *self.replies.lock().map_err(|_| UpdateError::Link("reply channel poisoned".into()))? = Some(tx);
        let _guard = TapGuard(self.replies.clone());
        progress(UpdateProgress::Starting);
        if cancel.load(Ordering::Relaxed) {
            return Err(UpdateError::Cancelled);
        }
        let sha: [u8; 32] = Sha256::digest(image).into();
        self.write(&ota::begin_frame(size, &sha, env), WriteType::WithResponse).await?;
        let mut wait = READY_TIMEOUT;
        let (mtu, window) = loop {
            match self.reply(&mut rx, wait, "starting the update", Some(cancel)).await? {
                ota::Reply::Ready { mtu, window } => break (mtu, window),
                ota::Reply::Error(c) => return Err(UpdateError::Board(c)),
                // Someone has to allow it on the board; it says how long it
                // waits (and refuses with an ERROR after that).
                ota::Reply::Confirm { secs } => {
                    progress(UpdateProgress::Confirming { secs });
                    wait = Duration::from_secs(u64::from(secs) + 10);
                }
                _ => {}
            }
        };
        let chunk = ota::chunk_size(mtu);
        log::info!("update: board ready (mtu {mtu}, window {window}); sending {size} bytes in {chunk}-byte frames");
        let mut sender = ota::Sender::new(size, chunk, window);
        let mut data_write = if self.with_response { WriteType::WithResponse } else { WriteType::WithoutResponse };
        let mut best = 0;
        let mut moved_at = Instant::now();
        let mut rewinds = 0u32;
        progress(UpdateProgress::Sending { done: 0, total: size });
        while !sender.complete() {
            while let Ok(r) = rx.try_recv() {
                Self::take(&mut sender, r)?;
            }
            if cancel.load(Ordering::Relaxed) {
                return Err(UpdateError::Cancelled);
            }
            if sender.acked() > best {
                best = sender.acked();
                moved_at = Instant::now();
                progress(UpdateProgress::Sending { done: best, total: size });
            } else if moved_at.elapsed() > NO_PROGRESS {
                return Err(UpdateError::Timeout("receiving the firmware"));
            }
            if sender.complete() {
                break;
            }
            if let Some(r) = sender.next_chunk() {
                match self.write(&ota::data_frame(r.start as u32, &image[r]), data_write).await {
                    Ok(()) => {}
                    // The host's write-without-response queue stalled (seen
                    // on macOS: CoreBluetooth stops saying it may send again,
                    // and every later frame waits too) but the link is up. Go
                    // back to the last AT and send the rest with response,
                    // which doesn't wait on that queue. NO_PROGRESS above ends
                    // it if even that doesn't move.
                    Err(UpdateError::Link(e)) if connected(&self.peripheral).await => {
                        if data_write == WriteType::WithoutResponse {
                            log::warn!(
                                "update: a write stalled ({e}); sending the rest with response from {}",
                                sender.acked()
                            );
                            data_write = WriteType::WithResponse;
                        } else {
                            log::warn!("update: a write stalled ({e}); sending again from {}", sender.acked());
                        }
                        rewinds += 1;
                        sender.rewind();
                    }
                    Err(e) => return Err(e),
                }
                continue;
            }
            // The window is full (or everything is out): wait for the board.
            match tokio::time::timeout(QUIET_REWIND, rx.recv()).await {
                Ok(Some(r)) => Self::take(&mut sender, r)?,
                Ok(None) => return Err(UpdateError::Link("the reply channel closed".into())),
                Err(_) => {
                    if !connected(&self.peripheral).await {
                        return Err(UpdateError::Link("disconnected".into()));
                    }
                    rewinds += 1;
                    log::debug!("update: no reply at {} of {size}; sending again from there", sender.acked());
                    sender.rewind();
                }
            }
        }
        log::info!("update: all {size} bytes written ({rewinds} quiet rewinds); checking");
        progress(UpdateProgress::Verifying);
        if let Err(e) = self.write(&ota::END_FRAME, WriteType::WithResponse).await {
            return Err(if connected(&self.peripheral).await { e } else { UpdateError::LostAfterEnd });
        }
        loop {
            // No cancelling now: the board is checking an image it has whole.
            match self.reply(&mut rx, DONE_TIMEOUT, "checking the firmware", None).await {
                Ok(ota::Reply::Done) => return Ok(()),
                Ok(ota::Reply::Error(c)) => return Err(UpdateError::Board(c)),
                Ok(_) => {}
                Err(UpdateError::Link(_)) => return Err(UpdateError::LostAfterEnd),
                Err(e) => return Err(e),
            }
        }
    }

    fn take(sender: &mut ota::Sender, r: ota::Reply) -> Result<(), UpdateError> {
        match r {
            ota::Reply::Error(c) => Err(UpdateError::Board(c)),
            r => {
                sender.on_reply(r);
                Ok(())
            }
        }
    }

    /// The next reply, within `timeout`; a dropped link (or `cancel`) ends
    /// the wait early.
    async fn reply(
        &self,
        rx: &mut mpsc::UnboundedReceiver<ota::Reply>,
        timeout: Duration,
        what: &'static str,
        cancel: Option<&AtomicBool>,
    ) -> Result<ota::Reply, UpdateError> {
        let deadline = Instant::now() + timeout;
        loop {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err(UpdateError::Cancelled);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(UpdateError::Timeout(what));
            }
            match tokio::time::timeout(left.min(Duration::from_millis(500)), rx.recv()).await {
                Ok(Some(r)) => return Ok(r),
                Ok(None) => return Err(UpdateError::Link("the reply channel closed".into())),
                Err(_) if !connected(&self.peripheral).await => return Err(UpdateError::Link("disconnected".into())),
                Err(_) => {}
            }
        }
    }

    async fn write(&self, frame: &[u8], kind: WriteType) -> Result<(), UpdateError> {
        // A frame without response only waits for the host's queue: when that
        // takes seconds, it has stalled.
        let limit = Duration::from_secs(if kind == WriteType::WithoutResponse { 5 } else { 10 });
        match tokio::time::timeout(limit, self.peripheral.write(&self.ota, frame, kind)).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(e)) => Err(UpdateError::Link(e.to_string())),
            Err(_) => Err(UpdateError::Link("a write timed out".into())),
        }
    }
}

/// macOS: the bonded device by its CoreBluetooth identifier (`CLAWDMETER_BLE_ADDRESS`
/// or the cache). `known_devices` lists only peripherals the system holds
/// connected, and macOS doesn't always take the keyboard link back after a
/// drop; without this a board left advertising was never found again.
/// Connecting to the retrieved peripheral waits until it advertises (bounded
/// by `connect_timeout`), and macOS keeps the bond, so there is no prompt.
async fn bonded_by_address(adapter: &Adapter, cached: Option<&str>) -> Vec<Candidate> {
    use btleplug::platform::PeripheralId;
    let Some(id) = cached.and_then(|k| Uuid::parse_str(k).ok()) else {
        return Vec::new();
    };
    let options = RetrievePeripheralsOptions { identifiers: Some(vec![PeripheralId::from(id)]), services: None };
    let found = adapter.retrieve_peripherals(options).await.unwrap_or_default();
    found
        .into_iter()
        .map(|p| {
            log::debug!("trying the cached device {id}");
            Candidate { key: peripheral_key(&p), peripheral: p, name: Some(DEVICE_NAME.into()), has_service: false }
        })
        .collect()
}

/// Forward a link's notifications as [`DeviceEvent`]s until the link is
/// dropped along with its sender.
fn spawn_event_forwarder(
    mut stream: Pin<Box<dyn Stream<Item = btleplug::api::ValueNotification> + Send>>,
    tx: mpsc::UnboundedSender<DeviceEvent>,
    replies: ReplyTap,
    bluetooth: Bluetooth,
    lost_at: u64,
) -> oneshot::Sender<()> {
    let (stop, mut stopped) = oneshot::channel::<()>();
    tokio::spawn(async move {
        loop {
            let n = tokio::select! {
                n = stream.next() => n,
                _ = &mut stopped => None,
            };
            let Some(n) = n else { break };
            // Update replies share TX with the JSON acks; they go to the
            // running update, if any.
            if n.uuid == TX_UUID && ota::is_reply(&n.value) {
                if let (Some(r), Ok(tap)) = (ota::Reply::parse(&n.value), replies.lock()) {
                    if let Some(t) = tap.as_ref() {
                        let _ = t.send(r);
                    }
                }
                continue;
            }
            if let Some(ev) = device_event(n.uuid, &n.value) {
                if tx.send(ev).is_err() {
                    break;
                }
            }
        }
        bluetooth.release(stream, lost_at).await;
    });
    stop
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn lost_corebluetooth_callback_releases_the_next_attempt() {
        let budget = Duration::from_millis(750);
        let response = tokio::time::timeout(
            Duration::from_secs(2),
            callback("connection state", budget, std::future::pending::<bool>()),
        )
        .await;
        assert!(matches!(response, Ok(Err(LinkError::CallbackTimeout("connection state")))));
        assert!(callback("connection state", budget, std::future::ready(true)).await.unwrap());
    }

    #[test]
    fn device_events() {
        assert_eq!(device_event(REQ_UUID, &[1]), Some(DeviceEvent::Refresh));
        assert_eq!(device_event(TX_UUID, br#"{"dismiss":true}"#), Some(DeviceEvent::Dismissed));
        assert_eq!(device_event(TX_UUID, br#"{ "dismiss": true }"#), Some(DeviceEvent::Dismissed));
        assert_eq!(device_event(TX_UUID, br#"{"next":true}"#), Some(DeviceEvent::NextAccount));
        assert_eq!(device_event(TX_UUID, br#"{"ack":true}"#), Some(DeviceEvent::Ack));
    }

    #[test]
    fn gauge_weather_is_optional() {
        assert_eq!(
            v2_event(br#"{"battery":90,"vbus":true,"wx":[-17,3],"wx_at":-1}"#),
            Some(DeviceEvent::Battery(Some(90), true, Some((-17, 3)), Some(-1)))
        );
        assert_eq!(v2_event(br#"{"battery":-1}"#), Some(DeviceEvent::Battery(None, false, None, None)));
    }

    #[test]
    fn device_events_parse_new_tx() {
        assert_eq!(device_event(TX_UUID, br#"{"desk":"cycle"}"#), Some(DeviceEvent::DeskCycle));
        assert_eq!(device_event(TX_UUID, br#"{"desk":"away"}"#), Some(DeviceEvent::DeskPick("away".into())));
        assert_eq!(device_event(TX_UUID, br#"{"desk":"lunch"}"#), None);
        assert_eq!(device_event(TX_UUID, br#"{"aux":true}"#), None, "an aux ack is not a payload ack");
        assert_eq!(
            device_event(TX_UUID, br#"{"hide":["a1b2c3d4","b1b2c3d4"]}"#),
            Some(DeviceEvent::Hide(vec!["a1b2c3d4".into(), "b1b2c3d4".into()]))
        );
        assert_eq!(device_event(TX_UUID, br#"{"night":1}"#), Some(DeviceEvent::NightToggle(true)));
        assert_eq!(device_event(TX_UUID, br#"{"night":0}"#), Some(DeviceEvent::NightToggle(false)));
        assert_eq!(
            device_event(TX_UUID, br#"{"br":{"m":"n","l":2}}"#),
            Some(DeviceEvent::Brightness { day: None, night: Some(2), revision: 0 })
        );
        assert_eq!(
            v2_event(br#"{"br":{"r":2,"d":0,"n":-1}}"#),
            Some(DeviceEvent::Brightness { day: Some(0), night: None, revision: 2 })
        );
        assert_eq!(v2_event(br#"{"br":{"r":2,"d":-1,"n":10}}"#), None);
        assert_eq!(v2_event(br#"{"br":{"r":2,"d":-1,"n":-1}}"#), None);
        assert_eq!(
            v2_event(br#"{"br":{"r":2,"d":9,"n":4}}"#),
            Some(DeviceEvent::Brightness { day: Some(9), night: Some(4), revision: 2 })
        );
        assert_eq!(device_event(TX_UUID, br#"{"need":"3f9a1c"}"#), Some(DeviceEvent::NeedIcon("3f9a1c".into())));
        // Malformed: nothing.
        for bad in [
            &br#"{"desk":"up"}"#[..],
            br#"{"hide":["zz"]}"#,
            br#"{"hide":[]}"#,
            br#"{"night":7}"#,
            br#"{"br":{"m":"x","l":1}}"#,
            br#"{"br":{"m":"d","l":10}}"#,
            br#"{"need":"xyz"}"#,
            br#"{"desk":"cycle""#,
        ] {
            assert_eq!(device_event(TX_UUID, bad), None, "{}", String::from_utf8_lossy(bad));
        }
        assert_eq!(device_event(TX_UUID, br#"{"err":true}"#), None);
        assert_eq!(device_event(TX_UUID, &[0xff, 0xfe]), None);
        assert_eq!(device_event(RX_UUID, br#"{"dismiss":true}"#), None);
        // The same events now leave over the selected transport. Check the
        // active producers, including the distinct usage and accessory ACKs.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../firmware/src");
        let src = std::fs::read_to_string(root.join("main.cpp")).unwrap();
        let question = std::fs::read_to_string(root.join("board_v2_run.cpp")).unwrap();
        let dismiss = r#"link_send_json("{\"dismiss\":true}");"#;
        assert!(src.contains(dismiss) && question.contains(dismiss));
        assert!(src.contains(r#"link_send_json("{\"next\":true}");"#));
        assert!(src.contains(r#"reply("{\"ack\":true}");"#));
        assert!(src.contains(r#"reply("{\"aux\":true}");"#));
    }

    #[test]
    fn uuids_match_firmware() {
        assert_eq!(SERVICE_UUID.to_string(), "4c41555a-4465-7669-6365-000000000001");
        assert_eq!(RX_UUID.to_string(), "4c41555a-4465-7669-6365-000000000002");
        assert_eq!(TX_UUID.to_string(), "4c41555a-4465-7669-6365-000000000003");
        assert_eq!(REQ_UUID.to_string(), "4c41555a-4465-7669-6365-000000000004");
        assert_eq!(INFO_UUID.to_string(), "4c41555a-4465-7669-6365-000000000005");
        assert_eq!(OTA_UUID.to_string(), "4c41555a-4465-7669-6365-000000000006");
        let src = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../firmware/src/ble.cpp"),
        );
        if let Ok(src) = src {
            for u in [SERVICE_UUID, RX_UUID, TX_UUID, REQ_UUID, INFO_UUID, OTA_UUID] {
                assert!(src.contains(&u.to_string()), "{u} not in firmware/src/ble.cpp");
            }
            assert!(src.contains("BLE_BUF_SIZE 512"), "RX buffer size changed; revisit MAX_WRITE");
        }
    }

    #[test]
    fn address_cache() {
        let dir = std::env::temp_dir().join(format!("cm-ble-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let c = AddressCache::new(dir.join("ble-address"));
        assert_eq!(c.load(), None);
        let id = "6F1C2E3A-0000-4000-8000-123456789ABC";
        c.save(id).unwrap();
        assert_eq!(c.load().as_deref(), Some(id));
        c.invalidate("11111111-2222-3333-4444-555555555555");
        c.invalidate("aa:bb:cc:dd:ee:ff");
        c.invalidate(&id.to_ascii_lowercase());
        fs::write(dir.join("ble-address"), "AA:BB:zz\n").unwrap();
        assert_eq!(c.load(), None, "invalid identifier discarded");
        assert!(!dir.join("ble-address").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn zombie_breaker() {
        let h = WriteHealth::default();
        assert!(!h.is_zombie());
        h.record(false);
        assert!(!h.is_zombie(), "one transient failure is ridden out");
        h.record(true);
        h.record(false);
        assert!(!h.is_zombie(), "a success resets the count");
        h.record(false);
        assert!(h.is_zombie());
    }

    #[test]
    fn stale_bond_helpers() {
        assert!(is_encryption_error("Error Domain=CBErrorDomain Code=15 \"Failed to encrypt the connection\""));
        assert!(is_encryption_error("Failed to encrypt"));
        assert!(!is_encryption_error("timed out during connect"));
    }

    #[test]
    fn acceptance_rules() {
        assert!(accept(Some("Mini Display"), true));
        assert!(accept(None, true));
        assert!(accept(Some("Clawdmeter"), false));
        assert!(!accept(Some("Keychron K2"), false));
        assert!(!accept(Some("clawdmeter"), false));
        assert!(!accept(None, false));
    }
}
