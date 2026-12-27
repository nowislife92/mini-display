//! Owner-provisioned board transport. Discovery, handshakes and WebSocket IO
//! stay on a worker thread. Only the daemon decides which writer gets a frame.
mod update;
use crate::{device_event, DeviceEvent, MAX_WRITE, TX_UUID};
use mdns_sd::{ServiceDaemon, ServiceEvent};
use ring::{
    aead, hkdf,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write as _},
    net::{IpAddr, SocketAddr, TcpStream},
    path::{Path, PathBuf},
    sync::{
        mpsc::{self, Receiver, SyncSender},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::sync::Notify;
use tungstenite::{Message, WebSocket};
pub use update::Flash;

type Result<T> = std::result::Result<T, ()>;
const PORT: u16 = 4280;
const SERVICE: &str = "_minidisplay._tcp.local.";
// The first SYN may land during a reboot. On a LAN a fresh attempt
// should not sit behind multi-second TCP retransmission backoff. Keep the
// longer read timeout for the challenge and the main-loop receipt.
const DIAL_TIMEOUT: Duration = Duration::from_millis(700);
const DIAL_PAUSE: Duration = Duration::from_millis(200);
const TIMEOUT: Duration = Duration::from_secs(2);
// Busy home networks can take over three seconds to return a board
// reply. Leave one second of the five-second handover budget for fallback.
const WRITE_ACK_TIMEOUT: Duration = Duration::from_secs(4);
const ACK_LIMIT: Duration = Duration::from_secs(20);
// A rebooted board cannot close the previous TCP session. Give its new
// listener a chance to reject that stale connection within one second.
// A missing beat never changes routes. Only a failed socket or the 20 s
// receipt deadline does. Recent payloads also count as heartbeats.
const HEARTBEAT: Duration = Duration::from_secs(1);
const BEAT: &[u8] = br#"{"beat":1}"#;
const PROFILE: &str = "wifi.json";
/// A setup the board may have saved although its reply never came.
const UNCONFIRMED: &str = "wifi-unconfirmed.json";
const REQUEST: &str = "wifi-request";
const RESPONSE: &str = "wifi-result";

/// One SSID as received from the board, with signal in dBm and privacy flag.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Network(pub String, pub i32, pub bool);

fn rank(networks: &mut Vec<Network>, current: Option<&str>) {
    networks.retain(|Network(name, _, _)| !name.is_empty() && name.len() <= 32 && !name.chars().any(char::is_control));
    networks.sort_by_key(|Network(name, db, _)| (Some(name.as_str()) != current, std::cmp::Reverse(*db), name.clone()));
    let mut seen = std::collections::HashSet::new();
    networks.retain(|n| seen.insert(n.0.clone()));
}

/// Only return names detected by this board's radio.
pub fn scan(root: &Path, current: Option<&str>) -> io::Result<Vec<Network>> {
    let nonce = u32::from_le_bytes(random().map_err(|_| io::Error::other("Couldn't start scan"))?).max(1);
    let frame = serde_json::json!({"wifi":{"scan":nonce}}).to_string().into_bytes();
    let answer = exchange(root, frame)?;
    let mut networks =
        serde_json::from_str(answer.strip_prefix("OK ").ok_or_else(|| io::Error::other("No scan result"))?)?;
    rank(&mut networks, current);
    Ok(networks)
}

/// The daemon publishes this only after the setup write succeeds.
pub fn joining(root: &Path) -> bool {
    fs::read_to_string(root.join(RESPONSE)).is_ok_and(|r| r == "joining")
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new().fill(&mut bytes).map_err(|_| ())?;
    Ok(bytes)
}
fn private_file(root: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let tmp = root.join(format!(".{name}.{}", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);

    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(&tmp)?;
    let r = f.write_all(bytes).and_then(|_| f.sync_all()).and_then(|_| fs::rename(&tmp, root.join(name)));
    if r.is_err() {
        let _ = fs::remove_file(tmp);
    }
    r
}
fn setup_key(w: &serde_json::Value) -> Option<[u8; 32]> {
    let hex = w["key"].as_str().filter(|s| s.len() == 64 && s.is_ascii())?;
    let mut key = [0; 32];
    for (i, v) in key.iter_mut().enumerate() {
        *v = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(key)
}
fn setup(ssid: &str, pass: &str, tz: &str) -> Result<Vec<u8>> {
    if ssid.is_empty()
        || ssid.len() > 32
        || tz.is_empty()
        || tz.len() > 80
        || pass.len() > 64
        || [ssid, pass, tz].iter().any(|s| s.chars().any(char::is_control))
    {
        return Err(());
    }
    let key: String = random::<32>()?.iter().map(|b| format!("{b:02x}")).collect();
    let frame = serde_json::json!({"wifi":{"ssid":ssid,"pass":pass,"tz":tz,"key":key}}).to_string().into_bytes();
    (frame.len() <= MAX_WRITE).then_some(frame).ok_or(())
}
/// CLI bridge. Read the passphrase from stdin so it never appears in argv.
/// A single private request is consumed by the already connected tray process.
pub fn command(root: &Path, args: &[String]) -> io::Result<()> {
    let frame = match args {
        [cmd] if cmd == "wifi-scan" => {
            let networks = scan(root, None)?;
            println!("Board scan returned {} distinct networks", networks.len());
            return Ok(());
        }
        [cmd] if cmd == "wifi-forget" => br#"{"wifi":{"forget":true}}"#.to_vec(),
        [cmd, ssid, tz] if cmd == "wifi-setup" => {
            let mut password = String::new();
            io::stdin().read_line(&mut password)?;
            setup(ssid, password.trim_end_matches(['\r', '\n']), tz)
                .map_err(|_| io::Error::other("Check the SSID, password and POSIX time zone lengths"))?
        }
        _ => {
            return Err(io::Error::other(
                "Use wifi-scan, wifi-setup SSID POSIX_TZ with password on stdin, or wifi-forget",
            ))
        }
    };
    submit(root, frame)
}
/// Submit a network from the window without putting its password on a command line.
pub fn provision(root: &Path, ssid: &str, password: &str, zone: &str) -> io::Result<()> {
    let frame = setup(ssid, password, zone).map_err(|_| io::Error::other("Check the network name and password."))?;
    submit(root, frame)
}
/// Only the network name is exposed to the window.
pub fn known_network(root: &Path) -> Option<String> {
    serde_json::from_slice::<Profile>(&fs::read(root.join(PROFILE)).ok()?).ok().map(|p| p.ssid)
}
fn submit(root: &Path, frame: Vec<u8>) -> io::Result<()> {
    exchange(root, frame).map(|_| ())
}

fn exchange(root: &Path, frame: Vec<u8>) -> io::Result<String> {
    fs::create_dir_all(root)?;
    // One request slot shared by the CLI and sheet. A crashed client
    // can't own the slot past the absolute deadline of the exchange.
    struct Busy(PathBuf);
    impl Drop for Busy {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let path = root.join("wifi-busy");
    if fs::metadata(&path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| at.elapsed().ok())
        .is_some_and(|d| d.as_secs() > 40)
    {
        let _ = fs::remove_file(&path);
    }
    fs::File::create_new(&path).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists {
            io::Error::other("Wi-Fi is busy. Try again in a moment.")
        } else {
            e
        }
    })?;
    let _guard = Busy(path);
    let _ = fs::remove_file(root.join(RESPONSE));
    private_file(root, REQUEST, &frame)?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(33) {
        if let Ok(answer) = fs::read_to_string(root.join(RESPONSE)) {
            if answer == "joining" {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            if answer.starts_with("OK") {
                if answer.starts_with("OK ") {
                    let _ = fs::remove_file(root.join(RESPONSE));
                }
                return Ok(answer);
            }
            return Err(io::Error::other(answer));
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    let _ = fs::remove_file(root.join(REQUEST));
    Err(io::Error::other("No setup reply. Check the app and Bluetooth connection."))
}

#[derive(Serialize, Deserialize, Clone)]
struct Profile {
    ssid: String,
    id: String,
    ip: IpAddr,
    key: [u8; 32],
}
// Keep one browse alive between dials. A board returning during the long
// backoff should wake the writer, not wait for the next scheduled attempt.
type Adverts = mdns_sd::Receiver<ServiceEvent>;
struct Bonjour {
    daemon: ServiceDaemon,
    events: Adverts,
}

impl Bonjour {
    fn start() -> Option<Self> {
        let daemon = ServiceDaemon::new().inspect_err(|e| log::debug!("Wi-Fi: Bonjour unavailable: {e}")).ok()?;
        match daemon.browse(SERVICE) {
            Ok(events) => Some(Self { daemon, events }),
            Err(e) => {
                log::debug!("Wi-Fi: Bonjour browse failed: {e}");
                let _ = daemon.shutdown();
                None
            }
        }
    }
}

impl Drop for Bonjour {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}

fn advertised_ip(events: impl Iterator<Item = ServiceEvent>, id: &str) -> Option<IpAddr> {
    events
        .filter_map(|ev| {
            let ServiceEvent::ServiceResolved(s) = ev else { return None };
            if s.get_port() != PORT || s.get_property_val_str("id") != Some(id) {
                return None;
            }
            s.get_addresses().iter().find(|a| a.is_ipv4()).copied()
        })
        .last()
}

struct Session {
    key: aead::LessSafeKey,
    send: u64,
    receive: u64,
}
struct Size;
impl hkdf::KeyType for Size {
    fn len(&self) -> usize {
        16
    }
}
impl Session {
    fn derive(key: &[u8; 32], mac: &[u8; 16], board: &[u8]) -> Result<Self> {
        if board.len() != 16 {
            return Err(());
        }
        let salt = [&mac[..], board].concat();
        let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &salt).extract(key);
        let mut enc = [0; 16];
        prk.expand(&[b"Mini Display v1"], Size).map_err(|_| ())?.fill(&mut enc).map_err(|_| ())?;
        Ok(Self {
            key: aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &enc).map_err(|_| ())?),
            send: 0,
            receive: 0,
        })
    }
    fn nonce(tag: [u8; 4], counter: &mut u64) -> Result<aead::Nonce> {
        let mut iv = [0; 12];
        iv[..4].copy_from_slice(&tag);
        iv[4..].copy_from_slice(&counter.to_be_bytes());
        *counter = counter.checked_add(1).ok_or(())?;
        Ok(aead::Nonce::assume_unique_for_key(iv))
    }
    fn seal(&mut self, bytes: &[u8], tag: [u8; 4]) -> Result<Message> {
        if bytes.is_empty() || !update::valid_outgoing(bytes) {
            return Err(());
        }
        let mut data = bytes.to_vec();
        self.key
            .seal_in_place_append_tag(Self::nonce(tag, &mut self.send)?, aead::Aad::empty(), &mut data)
            .map_err(|_| ())?;
        Ok(Message::binary(data))
    }
    fn open(&mut self, message: Message, tag: [u8; 4]) -> Result<Vec<u8>> {
        let Message::Binary(data) = message else { return Err(()) };
        if !(17..=MAX_WRITE + 16).contains(&data.len()) {
            return Err(());
        }
        let mut raw = data.to_vec();
        self.key
            .open_in_place(Self::nonce(tag, &mut self.receive)?, aead::Aad::empty(), &mut raw)
            .map(|s| s.to_vec())
            .map_err(|_| ())
    }
}
fn heartbeat(frame: &[u8]) -> Option<i32> {
    if frame == BEAT {
        return Some(0);
    }
    let v: serde_json::Value = serde_json::from_slice(frame).ok()?;
    (v["beat"] == 1).then(|| v["rssi"].as_i64().unwrap_or_default().clamp(-120, 0) as i32)
}
/// New software includes diagnostics in the authenticated first beat.
/// Older boards still send just the beat, optionally with RSSI and version.
fn boot_sample(reply: &[u8]) -> Option<(u64, u64, Option<bool>)> {
    let v: serde_json::Value = serde_json::from_slice(reply).ok()?;
    if v["beat"] != 1 {
        return None;
    }
    Some((v["ms"].as_u64()?, v["reset"].as_u64()?, v["vbus"].as_bool()))
}

struct Socket {
    flash: Option<Flash>,
    version: Option<String>,
    ws: WebSocket<TcpStream>,
    session: Session,
}
impl Socket {
    fn connect_at(profile: &Profile, addr: SocketAddr, handshake: impl FnOnce()) -> Result<Self> {
        let dialed = Instant::now();
        let stream = TcpStream::connect_timeout(&addr, DIAL_TIMEOUT)
            .map_err(|e| log::debug!("Wi-Fi: TCP connection failed ({:?})", e.kind()))?;
        log::debug!("Wi-Fi: TCP connected in {} ms", dialed.elapsed().as_millis());
        // The protocol exchanges small, independent frames.
        stream.set_nodelay(true).map_err(|_| ())?;
        stream.set_read_timeout(Some(TIMEOUT)).map_err(|_| ())?;
        stream.set_write_timeout(Some(TIMEOUT)).map_err(|_| ())?;
        let config =
            tungstenite::protocol::WebSocketConfig::default().max_frame_size(Some(516)).max_message_size(Some(516));
        let (mut ws, _) = tungstenite::client::client_with_config(format!("ws://{addr}/"), stream, Some(config))
            .map_err(|_| log::debug!("Wi-Fi: WebSocket upgrade failed"))?;
        let mac = random::<16>()?;
        ws.send(Message::binary(mac.to_vec())).map_err(|_| ())?;
        let Message::Binary(board) = ws.read().map_err(|_| log::debug!("Wi-Fi: missing board challenge"))? else {
            return Err(());
        };
        let session = Session::derive(&profile.key, &mac, &board)?;
        handshake();
        let mut sock = Self { ws, session, version: None, flash: None };
        sock.send(br#"{"hello":1}"#)?;
        if sock.receive().ok().flatten().as_deref() != Some(br#"{"ready":1}"#) {
            log::warn!("Wi-Fi: auth failed (no verified ready reply)");
            return Err(());
        }
        log::debug!("Wi-Fi: encrypted owner session authenticated");
        // ready comes from the HTTP thread. Only the main loop can
        // acknowledge a heartbeat. Keep BLE live until both succeed.
        sock.send(BEAT)?;
        let reply = sock.receive()?.ok_or(())?;
        if heartbeat(&reply).is_none() {
            log::warn!("Wi-Fi: board did not acknowledge the initial heartbeat");
            return Err(());
        }
        if let Some((ms, reason, vbus)) = boot_sample(&reply) {
            log::debug!("Wi-Fi: board uptime {ms} ms, reset reason {reason}, VBUS {vbus:?}");
        }
        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&reply) {
            if let (Some(free), Some(largest)) = (v["mem"][0].as_u64(), v["mem"][1].as_u64()) {
                log::debug!("Wi-Fi connected: internal free {free}, largest {largest}");
            }
        }
        sock.flash = serde_json::from_slice(&reply).ok();
        sock.version = serde_json::from_slice::<serde_json::Value>(&reply)
            .ok()
            .and_then(|v| v["ver"].as_str().filter(|x| x.starts_with("mini-")).map(str::to_owned));
        log::debug!("Wi-Fi: board acknowledged first heartbeat");
        sock.ws.get_mut().set_read_timeout(Some(Duration::from_millis(65))).map_err(|_| ())?;
        Ok(sock)
    }
    fn send(&mut self, bytes: &[u8]) -> Result<()> {
        self.ws.send(self.session.seal(bytes, *b"MAC1")?).map_err(|_| ())
    }
    fn receive(&mut self) -> Result<Option<Vec<u8>>> {
        match self.ws.read() {
            Ok(m) => self.session.open(m, *b"BRD1").map(Some),
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) =>
            {
                Ok(None)
            }
            _ => Err(()),
        }
    }
}
enum Write {
    Payload(Vec<u8>, tokio::sync::oneshot::Sender<bool>),
    Update(update::Upload),
}
enum State {
    Handshake(bool),
    Flash(Flash),
    Ready(IpAddr, Instant, Option<String>),
    Ack(Instant),
    Signal(i32),
    Event(DeviceEvent),
}
fn run(
    profile: Profile,
    queue: Receiver<Write>,
    tx: SyncSender<State>,
    transition: &Notify,
    adverts: Option<Adverts>,
) -> Result<()> {
    let epoch = Instant::now();
    let mut ip = profile.ip;
    loop {
        if !matches!(queue.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            return Err(());
        }
        let mut answered = false;
        let result = Socket::connect_at(&profile, SocketAddr::new(ip, PORT), || {
            answered = true;
            let _ = tx.send(State::Handshake(true));
        });
        if let Ok(mut sock) = result {
            log::debug!("Wi-Fi: authenticated and acknowledged at {} ms", epoch.elapsed().as_millis());
            tx.send(State::Ready(ip, Instant::now(), sock.version.take())).map_err(|_| ())?;
            if let Some(f) = sock.flash.take() {
                tx.send(State::Flash(f)).map_err(|_| ())?;
            }
            transition.notify_one();
            return serve_socket(sock, queue, tx);
        }
        if answered {
            tx.send(State::Handshake(false)).map_err(|_| ())?;
        }
        // Anyone on the network can advertise this board's ID.
        if epoch.elapsed() >= Duration::from_secs(12) {
            return Err(());
        }
        // An advert during the last dial earns another attempt, even at the
        // same IP: a rebooted board may just have started listening there.
        if let Some(new) = adverts.as_ref().and_then(|rx| advertised_ip(rx.try_iter(), &profile.id)) {
            ip = new;
        } else if epoch.elapsed() >= Duration::from_secs(3) {
            return Err(());
        } else {
            std::thread::sleep(DIAL_PAUSE);
        }
    }
}

fn serve_socket(mut sock: Socket, queue: Receiver<Write>, tx: SyncSender<State>) -> Result<()> {
    let mut ack = Instant::now();
    // TCP delivers in order. During a scan the board can be off channel
    // for five seconds. Stacking a probe each second would overflow its
    // three-message inbox when the radio returns and close a healthy socket.
    let mut awaiting_probe = false;
    let mut pending: Option<tokio::sync::oneshot::Sender<bool>> = None;
    while ack.elapsed() < ACK_LIMIT {
        if pending.is_none() {
            match queue.try_recv() {
                Ok(Write::Update(upload)) => {
                    let result = upload.run(&mut sock, &tx);
                    let _ = upload.result.send(result);
                    return Ok(());
                }
                Ok(Write::Payload(frame, done)) => {
                    if done.is_closed() {
                        return Err(());
                    }
                    sock.send(&frame)?;
                    pending = Some(done);
                }
                Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                Err(mpsc::TryRecvError::Empty) => {}
            }
        } else if pending.as_ref().is_some_and(|d| d.is_closed()) {
            return Err(());
        }
        if !awaiting_probe && ack.elapsed() >= HEARTBEAT && pending.is_none() {
            sock.send(BEAT)?;
            awaiting_probe = true;
        }
        if let Some(frame) = sock.receive()? {
            let payload_ack = matches!(frame.as_slice(), br#"{"ack":true}"# | br#"{"aux":true}"#);
            let pulse = heartbeat(&frame);
            if let Some(rssi) = pulse.filter(|s| *s < 0) {
                let _ = tx.try_send(State::Signal(rssi));
            }
            if pulse.is_some() {
                if let Ok(f) = serde_json::from_slice::<Flash>(&frame) {
                    tx.try_send(State::Flash(f)).map_err(|_| ())?;
                }
            }
            if payload_ack || pulse.is_some() {
                ack = Instant::now();
                awaiting_probe = false;
                tx.try_send(State::Ack(ack)).map_err(|_| ())?;
                if payload_ack {
                    if let Some(done) = pending.take() {
                        let _ = done.send(true);
                    }
                }
            } else if frame == br#"{"err":true}"# {
                log::warn!("Wi-Fi: board rejected a payload");
                return Err(());
            }
            // The heartbeat carries a battery sample for the OTA check,
            // but lacks the separate gauge event's weather fields.
            if pulse.is_some() {
                continue;
            }
            let event = if frame == br#"{"refresh":true}"# {
                Some(DeviceEvent::Refresh)
            } else {
                device_event(TX_UUID, &frame)
            };
            if let Some(e) = event {
                tx.try_send(State::Event(e)).map_err(|_| ())?;
            }
        }
    }
    log::warn!("Wi-Fi: no board acknowledgement for 20 seconds, selecting a fallback");
    Err(())
}
struct Worker {
    flash: Option<Flash>,
    version: Option<String>,
    queue: SyncSender<Write>,
    events: Receiver<State>,
    acknowledged: Option<Instant>,
}
impl Worker {
    fn start(profile: Profile, transition: Arc<Notify>, bonjour: &mut Option<Bonjour>) -> Option<Self> {
        // If discovery is unavailable, retry it on the dial schedule, not every tick.
        if bonjour.as_ref().is_none_or(|b| b.events.is_disconnected()) {
            *bonjour = Bonjour::start();
        }
        let adverts = bonjour.as_ref().map(|b| b.events.clone());
        let (tx, events) = mpsc::sync_channel(32);
        let (queue, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("display-wifi".into())
            .spawn(move || {
                if run(profile, rx, tx, &transition, adverts).is_err() {
                    log::debug!("Wi-Fi: session unavailable");
                }
                // The event sender has dropped. The daemon can now observe the
                // disconnect without waiting for the next periodic tick.
                transition.notify_one();
            })
            .ok()?;
        Some(Self { queue, events, flash: None, version: None, acknowledged: None })
    }

    fn live(&self) -> bool {
        self.acknowledged.is_some_and(|t| t.elapsed() < ACK_LIMIT)
    }
}
/// At most one live session, independent of the fallback BLE connection.
pub struct Lan {
    signal: Option<i32>,
    root: PathBuf,
    profile: Option<Profile>,
    transition: Arc<Notify>,
    worker: Option<Worker>,
    bonjour: Option<Bonjour>,
    handshaking: bool,
    searching_since: Option<i64>,
    last_dial: Option<i64>,
    // Standby searches can wait while another transport is carrying data.
    standby: bool,
    last_tick: i64,
    settled: bool,
    retried: bool,
    retry: i64,
    found: Vec<Network>,
    pending: Option<(serde_json::Value, i64)>,
    // Its key is tried in turn with the saved one. Whichever the board
    // answers to stays.
    unconfirmed: Option<Profile>,
    // What `unconfirmed` was before the setup now under way.
    unconfirmed_before: Option<Profile>,
    dialing_unconfirmed: bool,
    // Where Bonjour saw a board whose first setup got no reply. Not saved: it
    // counts only once that board has proven its key.
    found_ip: Option<IpAddr>,
    // What the running worker was given.
    dialed_key: Option<[u8; 32]>,
}
impl Lan {
    /// Load the device-specific random key, never the network password.
    pub fn new(root: &Path) -> Self {
        let load = |name| -> Option<Profile> { serde_json::from_slice(&fs::read(root.join(name)).ok()?).ok() };
        let profile = load(PROFILE);
        // Never one of another board, left behind by a failed removal.
        let unconfirmed = load(UNCONFIRMED).filter(|u| profile.as_ref().is_none_or(|p| p.id == u.id));
        Self {
            signal: None,
            root: root.to_owned(),
            profile,
            transition: Arc::new(Notify::new()),
            worker: None,
            bonjour: None,
            handshaking: false,
            searching_since: None,
            last_dial: None,
            standby: false,
            last_tick: 0,
            settled: false,
            retried: false,
            retry: 0,
            found: Vec::new(),
            pending: None,
            unconfirmed,
            unconfirmed_before: None,
            dialing_unconfirmed: false,
            found_ip: None,
            dialed_key: None,
        }
    }
    /// Wake the scheduler only for a newly verified connection or a closed
    /// worker. Ordinary heartbeats never change the scheduler's cadence.
    pub fn transitions(&self) -> Arc<Notify> {
        self.transition.clone()
    }

    /// Firmware reported by the current authenticated main-loop heartbeat.
    pub fn version(&self) -> Option<String> {
        self.worker.as_ref().filter(|w| w.live())?.version.clone()
    }

    /// Signal strength from the last authenticated heartbeat.
    pub fn signal(&self) -> Option<i32> {
        self.network().and(self.signal)
    }
    /// The peer returned a board challenge. A dial or an advert alone is silent.
    pub fn handshaking(&self) -> bool {
        self.handshaking
    }

    /// Last background attempt, for the daemon's single outage report.
    pub fn last_dial(&self) -> Option<i64> {
        self.last_dial
    }

    /// At least one dial ended without an authenticated receipt.
    pub fn search_failed(&self) -> bool {
        self.searching_since.is_some() && self.retry > 0
    }
    /// Retry after a route change or resume. Discard pre-sleep receipts.
    pub fn restart(&mut self) {
        self.bonjour = None;
        self.handshaking = false;
        self.searching_since = None;
        self.last_dial = None;
        self.worker = None;
        self.signal = None;
        self.settled = false;
        self.retried = false;
        self.retry = 0;
    }
    /// Keep a live standby socket when USB disappears. The next actual
    /// write must still be acknowledged. Only a verified board restart
    /// invalidates all receipts. A disconnected worker retries at once.
    pub fn retry_unavailable(&mut self) {
        if self.worker.as_ref().is_some_and(|w| w.acknowledged.is_some() && !w.live()) {
            self.restart();
        } else if self.worker.is_none() {
            self.retry = 0;
        }
    }
    /// Match the board's BLE identity before discarding its LAN key.
    pub fn forget_board(&mut self, id: &str) -> io::Result<()> {
        if self.profile.as_ref().is_some_and(|p| p.id == id) {
            self.restart();
            self.pending = None;
            self.profile = None;
            self.set_unconfirmed(None)?;
            self.persist()?;
        }
        Ok(())
    }
    /// Used only to prevent a different board from being selected over USB.
    pub fn saved_id(&self) -> Option<&str> {
        self.profile.as_ref().map(|p| p.id.as_str())
    }

    /// Only the authenticated board may be presented as the selected one.
    pub fn active_id(&self) -> Option<&str> {
        self.network()?;
        Some(&self.profile.as_ref()?.id)
    }
    /// Authenticated network, for the status line.
    pub fn network(&self) -> Option<&str> {
        self.worker.as_ref().filter(|w| w.live())?;
        self.profile.as_ref().map(|p| p.ssid.as_str())
    }
    /// A second, fresh board receipt is required to take over a healthy route.
    pub fn settled(&self) -> bool {
        self.settled
            && self.worker.as_ref().is_some_and(|w| w.acknowledged.is_some_and(|at| at.elapsed() < HEARTBEAT * 2))
    }

    fn lost_session(&mut self, now: i64, was_live: bool) {
        self.worker = None;
        self.handshaking = false;
        self.signal = None;
        self.settled = false;
        let immediate = was_live && !self.retried;
        self.retried |= was_live;
        self.retry = if immediate {
            now
        } else if self.standby {
            now + 60
        } else if self.searching_since.is_some_and(|at| now - at >= 60) {
            (self.last_dial.unwrap_or(now) + 30).max(now + 1)
        } else {
            now + 1
        };
    }

    /// Write once. Failure drops this socket and lets the next tick use BLE.
    pub async fn write(&mut self, bytes: &[u8]) -> bool {
        let start = Instant::now();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let why = match self.worker.as_ref().filter(|w| w.live()) {
            None => "no current receipt",
            Some(w) if w.queue.try_send(Write::Payload(bytes.to_vec(), tx)).is_err() => "session stopped before send",
            Some(_) => match tokio::time::timeout(WRITE_ACK_TIMEOUT, rx).await {
                Ok(Ok(true)) => {
                    self.retried = false;
                    return true;
                }
                Ok(Ok(false)) => "negative receipt",
                Ok(Err(_)) => "connection closed",
                Err(_) => "receipt timeout",
            },
        };
        log::warn!(
            "Wi-Fi: write not acknowledged after {} ms ({why}), selecting a fallback",
            start.elapsed().as_millis()
        );
        self.lost_session(self.last_tick, true);
        // The old socket may still be blocked. Re-evaluate immediately.
        self.transition.notify_one();
        false
    }
    fn persist(&self) -> io::Result<()> {
        if let Some(p) = &self.profile {
            private_file(&self.root, PROFILE, &serde_json::to_vec(p)?)
        } else {
            match fs::remove_file(self.root.join(PROFILE)) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                r => r,
            }
        }
    }
    fn set_unconfirmed(&mut self, profile: Option<Profile>) -> io::Result<()> {
        let file = self.root.join(UNCONFIRMED);
        let saved = match &profile {
            Some(p) => {
                serde_json::to_vec(p).map_err(io::Error::other).and_then(|b| private_file(&self.root, UNCONFIRMED, &b))
            }
            None if file.exists() => fs::remove_file(file),
            None => Ok(()),
        };
        if let Err(e) = saved {
            log::warn!("Wi-Fi: couldn't note the setup in progress: {e}");
            return Err(e);
        }
        self.unconfirmed = profile;
        self.dialing_unconfirmed = false;
        Ok(())
    }
    fn reply(&self, message: &str) {
        let _ = private_file(&self.root, RESPONSE, message.as_bytes());
    }
    /// Return a setup write only for the currently connected, capable board.
    /// `ble_id`: the board at the other end when it isn't the cable.
    pub fn setup_frame(
        &mut self,
        now: i64,
        allowed: bool,
        usb_id: Option<&str>,
        ble_id: Option<&str>,
    ) -> Option<Vec<u8>> {
        let path = self.root.join(REQUEST);
        if self.pending.is_some() {
            return None;
        }
        let bytes = fs::read(&path).ok()?;
        let fresh = fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|d| d.as_secs() < 8);
        let _ = fs::remove_file(path);
        if !allowed || !fresh || bytes.len() > MAX_WRITE {
            self.reply("Connect Mini Display by USB or Bluetooth");
            return None;
        }
        let mut frame: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        let w = frame["wifi"].as_object_mut()?;
        // Only the live cable reader supplies the destination, never the request file.
        w.remove("id");
        if let Some(id) = usb_id {
            w.insert("id".into(), id.into());
        }
        // An earlier setup of this board may have taken effect unseen, and a
        // failed new one takes the board back to it. So its key stays in use
        // until one setup is confirmed.
        let id = usb_id.or(ble_id).or_else(|| self.saved_id()).map(str::to_owned);
        let earlier = self.unconfirmed.as_ref().filter(|u| Some(&u.id) == id.as_ref());
        if let Some(u) = earlier.filter(|_| w.contains_key("ssid")) {
            w.insert("key".into(), u.key.iter().map(|b| format!("{b:02x}")).collect::<String>().into());
        }
        let bytes = serde_json::to_vec(&frame).ok()?;
        if bytes.len() > MAX_WRITE {
            self.reply("Wi-Fi settings are too long");
            return None;
        }
        let mut w = frame["wifi"].take();
        w.as_object_mut()?.remove("pass");
        self.found.clear();
        if w["scan"].is_null() {
            self.worker = None;
        }
        if let Some((ssid, key, id)) =
            w["ssid"].as_str().zip(setup_key(&w)).zip(id).map(|((s, k), id)| (s.to_owned(), k, id))
        {
            let saved = self.profile.as_ref();
            // Beside another board's link there is nothing to lose here.
            if saved.is_none_or(|p| p.id == id) {
                let ip = saved.map_or(IpAddr::from([0, 0, 0, 0]), |p| p.ip);
                let before = self.unconfirmed.clone().filter(|u| u.id == id);
                if self.set_unconfirmed(Some(Profile { ssid, id, ip, key })).is_err() {
                    self.reply("Could not save the board link");
                    return None;
                }
                self.unconfirmed_before = before;
            }
        }
        self.pending = Some((w, now));
        Some(bytes)
    }
    /// The radio can leave the home channel for about five seconds during a
    /// scan, longer than the ordinary four-second write timeout. Defer usage
    /// without consuming the queue. Heartbeats and actual socket errors still
    /// run, and a lost scan result cannot hold usage until setup times out.
    pub fn scanning(&self, now: i64) -> bool {
        self.pending.as_ref().is_some_and(|(w, at)| !w["scan"].is_null() && (0..9).contains(&(now - *at)))
    }

    /// Transition the sheet from sending to joining after the write.
    pub fn setup_sent(&self) {
        if self.pending.as_ref().is_some_and(|(w, _)| w["ssid"].is_string()) {
            self.reply("joining");
        }
    }
    /// A late scan or setup reply from a different link must not install a profile.
    pub fn answer_from(&mut self, reply: &serde_json::Value, usb: bool) {
        let Some((pending, _)) = &self.pending else { return };
        if pending["id"].is_string() != usb {
            return;
        }
        let expected = pending["id"].as_str().or_else(|| self.saved_id());
        if reply["ok"] == true && pending["ssid"].is_string() && expected.is_some_and(|id| reply["id"] != id) {
            return;
        }
        self.answer(reply);
    }
    fn answer(&mut self, reply: &serde_json::Value) {
        let Some((pending, _)) = self.pending.as_ref() else { return };
        if !reply["scan"].is_null() && reply["scan"] != pending["scan"] {
            return;
        }
        if !pending["scan"].is_null() {
            if let Some(page) = reply["aps"].as_array().filter(|_| reply["scan"] == pending["scan"]) {
                let available = 128usize.saturating_sub(self.found.len());
                self.found.extend(
                    page.iter().take(available).filter_map(|v| serde_json::from_value::<Network>(v.clone()).ok()),
                );
            }
            if !reply["ap"].is_null() {
                if self.found.len() < 128 {
                    if let Ok(ap) = serde_json::from_value::<Network>(reply["ap"].clone()) {
                        self.found.push(ap);
                    }
                }
                return;
            }
            if reply["done"] == true && reply["ok"] == true && reply["scan"] == pending["scan"] {
                self.reply(&format!("OK {}", serde_json::to_string(&self.found).unwrap_or_default()));
            } else if reply["err"].is_string() || reply["done"] == true {
                self.reply(reply["err"].as_str().unwrap_or("scan"));
            } else {
                return;
            }
            self.found.clear();
            self.pending = None;
            return;
        }
        let Some((w, _)) = self.pending.take() else { return };
        if reply["ok"] != true {
            // The board says it went back, if an earlier setup is still open
            // maybe to that one. Without its answer either may be in use.
            if w["ssid"].is_string() && !matches!(reply["err"].as_str(), Some("timeout" | "link")) {
                let before = self.unconfirmed_before.take();
                let _ = self.set_unconfirmed(before);
            }
            self.reply(reply["err"].as_str().unwrap_or("Wi-Fi setup failed"));
            return;
        }
        let previous = self.profile.clone();
        if w["forget"] == true && reply["forgotten"] == true {
            self.profile = None;
        } else {
            let Some(ip) = reply["ip"].as_str().and_then(|s| s.parse().ok()) else { return };
            let Some(id) = reply["id"].as_str().filter(|s| !s.is_empty()) else { return };
            let Some(key) = setup_key(&w) else { return };
            self.profile =
                Some(Profile { ssid: w["ssid"].as_str().unwrap_or_default().into(), key, ip, id: id.into() });
        }
        self.restart();
        if self.persist().is_ok() {
            let _ = self.set_unconfirmed(None);
            self.reply("OK")
        } else {
            self.profile = previous;
            self.reply("Could not save the board link")
        }
    }
    fn target(&self, now: i64, hint: Option<IpAddr>) -> Option<Profile> {
        if now < self.retry && hint.is_none() {
            return None;
        }
        // The saved address changes only after an authenticated Ready.
        let other = self.unconfirmed.as_ref().filter(|_| self.dialing_unconfirmed);
        let mut target = other.or(self.profile.as_ref())?.clone();
        let known = if target.ip.is_unspecified() { self.found_ip.unwrap_or(target.ip) } else { target.ip };
        target.ip = hint.unwrap_or(known);
        Some(target)
    }

    /// Poll without blocking the daemon. Suspend Wi-Fi during OTA.
    pub fn tick(&mut self, now: i64, paused: bool, standby: bool) -> Vec<DeviceEvent> {
        self.tick_with(now, paused, standby, Worker::start)
    }
    fn tick_with(
        &mut self,
        now: i64,
        paused: bool,
        standby: bool,
        start: impl FnOnce(Profile, Arc<Notify>, &mut Option<Bonjour>) -> Option<Worker>,
    ) -> Vec<DeviceEvent> {
        self.last_tick = now;
        if self.standby && !standby && self.worker.is_none() {
            self.retry = 0;
        }
        self.standby = standby;
        if self.pending.as_ref().is_some_and(|(_, at)| now - *at > 28) {
            self.answer(&serde_json::json!({"err":"timeout"}));
        }
        if paused || self.pending.as_ref().is_some_and(|(w, _)| w["scan"].is_null()) {
            self.restart();
            return vec![];
        }
        if self.profile.is_none() && self.unconfirmed.is_none() {
            return vec![];
        }
        let mut events = Vec::new();
        let mut changed = false;
        if let Some(w) = self.worker.as_mut() {
            loop {
                match w.events.try_recv() {
                    Ok(State::Handshake(on)) => self.handshaking = on,
                    Ok(State::Flash(f)) => w.flash = Some(f),
                    Ok(State::Signal(v)) => self.signal = Some(v),
                    Ok(State::Ack(at)) => {
                        self.settled = w.acknowledged.is_some();
                        w.acknowledged = Some(at);
                    }
                    Ok(State::Ready(ip, at, ver)) => {
                        self.handshaking = false;
                        self.bonjour = None;
                        self.searching_since = None;
                        self.settled = false;
                        w.version = ver;
                        w.acknowledged = Some(at);
                        changed = self.unconfirmed.is_some() || self.profile.as_ref().is_none_or(|p| p.ip != ip);
                        // This key opened the session, so the board has it.
                        let dialed = self.unconfirmed.as_ref().filter(|u| self.dialed_key == Some(u.key));
                        if let Some(u) = dialed {
                            self.profile = Some(u.clone());
                        }
                        if let Some(p) = &mut self.profile {
                            p.ip = ip;
                        }
                    }
                    Ok(State::Event(e)) => events.push(e),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        // Give a previously healthy session one immediate recovery
                        // attempt. A failed search on a working fallback waits a minute.
                        let had_link = w.acknowledged.is_some();
                        self.lost_session(now, had_link);
                        break;
                    }
                }
            }
        }
        // Drain the old worker first. On a confirmed loss the one immediate
        // recovery attempt must run alongside any fallback handshake.
        if self.worker.is_none() {
            let known = self.profile.as_ref().or(self.unconfirmed.as_ref()).unwrap();
            // While a worker is dialing, it consumes the same stream instead.
            let hint = self.bonjour.as_ref().and_then(|b| advertised_ip(b.events.try_iter(), &known.id));
            let no_address = known.ip.is_unspecified();
            self.found_ip = hint.filter(|_| no_address).or(self.found_ip);
            // A first setup without a reply left no address, only the board's id.
            if no_address && self.found_ip.is_none() {
                if self.bonjour.as_ref().is_none_or(|b| b.events.is_disconnected()) && now >= self.retry {
                    self.bonjour = Bonjour::start();
                    self.retry = now + 30;
                }
                return events;
            }
            if self.unconfirmed.is_some() && (now >= self.retry || hint.is_some()) {
                self.dialing_unconfirmed = self.profile.is_none() || !self.dialing_unconfirmed;
            }
            if let Some(target) = self.target(now, hint) {
                self.searching_since.get_or_insert(now);
                self.last_dial = Some(now);
                self.dialed_key = Some(target.key);
                self.worker = start(target, self.transitions(), &mut self.bonjour);
                if self.worker.is_none() {
                    self.lost_session(now, false);
                }
            }
        }
        if changed && self.persist().is_ok() && self.unconfirmed.is_some() {
            let _ = self.set_unconfirmed(None);
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reconnect_repair_and_failed_join_preserve_the_saved_profile() {
        let root = std::env::temp_dir().join(format!("mini-profile-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let mut lan = Lan::new(&root);
        let id = "aa:bb:cc:dd:ee:ff";
        lan.profile =
            Some(Profile { ssid: "Fixture".into(), ip: "192.0.2.4".parse().unwrap(), id: id.into(), key: [7; 32] });
        lan.persist().unwrap();
        let before = fs::read(root.join(PROFILE)).unwrap();
        // Losing the BLE bond, entering pair-again, then reconnecting the
        // same owner is a pause, never a Forget request.
        for paused in [false, true, false] {
            lan.tick_with(1, paused, true, mock_worker);
            lan.restart();
            assert_eq!(Lan::new(&root).saved_id(), Some(id));
        }
        private_file(&root, REQUEST, &setup("Replacement", "dummy", "UTC0").unwrap()).unwrap();
        assert!(lan.setup_frame(2, true, None, None).is_some());
        lan.answer_from(&serde_json::json!({"ok":true,"ip":"192.0.2.2","id":"not-this-board"}), false);
        assert!(lan.pending.is_some());
        lan.answer_from(&serde_json::json!({"ok":false,"err":"auth"}), false);
        assert!(fs::read(root.join(PROFILE)).unwrap() == before);
        private_file(&root, REQUEST, &setup("Replacement", "dummy", "UTC0").unwrap()).unwrap();
        assert!(lan.setup_frame(4, true, None, None).is_some());
        lan.answer_from(&serde_json::json!({"ok":true,"ip":"192.0.2.5","id":id}), false);
        assert_eq!(known_network(&root).as_deref(), Some("Replacement"));
        let new = Lan::new(&root).profile.unwrap();
        assert!(new.key != [7; 32]);
        lan.forget_board(id).unwrap();
        assert!(Lan::new(&root).profile.is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_setup_without_a_reply_keeps_both_keys_until_the_board_answers_to_one() {
        let id = "aa:bb:cc:dd:ee:ff";
        for new_key_works in [true, false] {
            let root = std::env::temp_dir().join(format!("mini-unconfirmed-{new_key_works}-{}", std::process::id()));
            fs::create_dir_all(&root).unwrap();
            let mut lan = Lan::new(&root);
            lan.profile =
                Some(Profile { ssid: "Old".into(), ip: "192.0.2.4".parse().unwrap(), id: id.into(), key: [7; 32] });
            lan.persist().unwrap();
            private_file(&root, REQUEST, &setup("New", "dummy", "UTC0").unwrap()).unwrap();
            assert!(lan.setup_frame(2, true, Some(id), None).is_some());
            lan.tick_with(31, false, false, |_, _, _| None);
            assert!(lan.pending.is_none(), "timed out");
            // The app restarts too. Dial until the key the board has comes up.
            let mut lan = Lan::new(&root);
            let mut tried = vec![];
            for now in 100..110 {
                let mut session = None;
                lan.tick_with(now, false, false, |p, _, _| {
                    tried.push(p.ssid.clone());
                    let (queue, _) = mpsc::sync_channel(1);
                    let (tx, events) = mpsc::sync_channel(4);
                    if (p.key != [7; 32]) == new_key_works {
                        tx.send(State::Ready(p.ip, Instant::now(), None)).unwrap();
                        session = Some(tx);
                    }
                    Some(Worker { queue, events, flash: None, version: None, acknowledged: None })
                });
                if session.is_some() {
                    lan.tick_with(now, false, false, |_, _, _| None);
                    break;
                }
            }
            assert!(tried.iter().any(|s| s == "New") && tried.len() <= 2, "{tried:?}");
            assert_eq!(known_network(&root).as_deref(), Some(if new_key_works { "New" } else { "Old" }));
            assert!(!root.join(UNCONFIRMED).exists() && lan.unconfirmed.is_none());
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn a_retried_setup_keeps_the_key_the_board_may_already_have() {
        let root = std::env::temp_dir().join(format!("mini-retried-{}", std::process::id()));
        let id = "aa:bb:cc:dd:ee:ff";
        let saved = |name: &str, id: &str, key| {
            let p = Profile { ssid: "Old".into(), ip: "192.0.2.4".parse().unwrap(), id: id.into(), key: [key; 32] };
            private_file(&root, name, &serde_json::to_vec(&p).unwrap()).unwrap();
        };
        let send = |lan: &mut Lan, now, ssid| {
            private_file(&root, REQUEST, &setup(ssid, "dummy", "UTC0").unwrap()).unwrap();
            let frame = lan.setup_frame(now, true, Some(id), None).unwrap();
            setup_key(&serde_json::from_slice::<serde_json::Value>(&frame).unwrap()["wifi"]).unwrap()
        };
        for known in [true, false] {
            fs::create_dir_all(&root).unwrap();
            if known {
                saved(PROFILE, id, 7);
            }
            let mut lan = Lan::new(&root);
            // The first reply is lost. The second try has a mistyped password,
            // and the board goes back to what it had: the first key.
            let first = send(&mut lan, 2, "First");
            lan.answer(&serde_json::json!({"err":"timeout"}));
            assert_eq!(send(&mut lan, 40, "Typo"), first);
            lan.answer_from(&serde_json::json!({"ok":false,"err":"auth"}), true);
            let open = Lan::new(&root).unconfirmed.unwrap();
            assert_eq!((open.key, open.ssid.as_str()), (first, "First"));
            // Seen by Bonjour: dialed there, but not written down yet.
            if !known {
                lan.found_ip = Some("192.0.2.77".parse().unwrap());
                lan.pending = None;
                let mut dialed = None;
                lan.tick_with(60, false, false, |p, _, _| {
                    dialed = Some(p.ip.to_string());
                    None
                });
                assert_eq!(dialed.as_deref(), Some("192.0.2.77"));
                assert!(Lan::new(&root).unconfirmed.unwrap().ip.is_unspecified());
            }
            // Confirmed at last: saved, and nothing is left open.
            assert_eq!(send(&mut lan, 80, "New"), first);
            lan.answer_from(&serde_json::json!({"ok":true,"ip":"192.0.2.9","id":id}), true);
            let lan = Lan::new(&root);
            assert_eq!(lan.profile.unwrap().key, first);
            assert!(lan.unconfirmed.is_none());
            fs::remove_dir_all(&root).unwrap();
        }
        // Another board's leftover is never tried.
        fs::create_dir_all(&root).unwrap();
        saved(PROFILE, "B", 7);
        saved(UNCONFIRMED, "A", 8);
        assert!(Lan::new(&root).unconfirmed.is_none());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn explicit_unpair_forgets_only_the_matching_network() {
        let root = std::env::temp_dir().join(format!("mini-reset-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut lan = Lan::new(&root);
        lan.profile =
            Some(Profile { ssid: "sample".into(), ip: "192.0.2.1".parse().unwrap(), key: [1; 32], id: "A".into() });
        lan.persist().unwrap();
        lan.forget_board("B").unwrap();
        assert!(Lan::new(&root).profile.is_some());
        lan.forget_board("A").unwrap();
        assert!(Lan::new(&root).profile.is_none() && lan.profile.is_none());
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn a_saved_network_and_an_unacknowledged_socket_are_not_live() {
        let mut lan = Lan::new(&std::env::temp_dir().join("mini-link-test-empty"));
        lan.profile = Some(Profile {
            ssid: "Studio".into(),
            key: [0; 32],
            ip: "192.0.2.1".parse().unwrap(),
            id: "fixture".into(),
        });
        assert!(lan.network().is_none());
        let (queue, _rx) = mpsc::sync_channel(1);
        let (tx, events) = mpsc::sync_channel(4);
        lan.worker = Some(Worker { queue, events, flash: None, version: None, acknowledged: None });
        assert!(lan.network().is_none());
        let start = Instant::now();
        tx.send(State::Ready("192.0.2.1".parse().unwrap(), start, Some("mini-2.9.2".into()))).unwrap();
        lan.tick(1, false, false);
        assert_eq!(lan.network(), Some("Studio"));
        assert!(!lan.settled(), "one receipt must not displace an active fallback");
        assert_eq!(lan.version().as_deref(), Some("mini-2.9.2"));
        lan.worker.as_mut().unwrap().acknowledged = Some(start - ACK_LIMIT);
        tx.send(State::Event(DeviceEvent::Refresh)).unwrap();
        lan.tick(2, false, false);
        assert!(lan.network().is_none());
        assert!(lan.version().is_none());
        tx.send(State::Ack(Instant::now())).unwrap();
        lan.tick(3, false, false);
        assert!(lan.settled());
        assert_eq!(lan.network(), Some("Studio"));
    }
    fn mock_worker(_: Profile, _: Arc<Notify>, _: &mut Option<Bonjour>) -> Option<Worker> {
        let (queue, _) = mpsc::sync_channel(1);
        let (_, events) = mpsc::sync_channel(1);
        Some(Worker { queue, events, flash: None, version: None, acknowledged: None })
    }

    #[test]
    fn away_dials_slow_down_without_showing_progress_and_a_retry_bypasses_the_wait() {
        let mut lan = Lan::new(&std::env::temp_dir().join("mini-quiet-wifi"));
        lan.profile =
            Some(Profile { ssid: "Test".into(), ip: "192.0.2.1".parse().unwrap(), id: "A".into(), key: [0; 32] });
        let mut starts = vec![];
        for now in 100..=225 {
            lan.tick_with(now, false, false, |p, n, b| {
                starts.push(now);
                mock_worker(p, n, b)
            });
            assert!(!lan.handshaking());
            assert_eq!(lan.search_failed(), now > 100);
        }
        assert_eq!(starts[0..3], [100, 102, 104]);
        assert_eq!(&starts[starts.len() - 3..], &[160, 190, 220]);
        lan.retry_unavailable();
        lan.tick_with(226, false, false, mock_worker);
        assert_eq!(lan.last_dial(), Some(226));
        assert!(!lan.handshaking());
    }

    #[test]
    fn only_an_advert_for_the_paired_board_bypasses_backoff_and_never_changes_the_profile() {
        let mut lan = Lan::new(&std::env::temp_dir().join("mini-advert-test"));
        lan.profile =
            Some(Profile { ssid: "Test".into(), ip: "192.0.2.1".parse().unwrap(), id: "A".into(), key: [0; 32] });
        lan.retry = 190;
        let advert = |id: &str, port| {
            let txt = [("id", id)];
            ServiceEvent::ServiceResolved(
                mdns_sd::ServiceInfo::new(SERVICE, "Test", "test.local.", "192.0.2.7", port, &txt[..]).unwrap(),
            )
        };
        let wrong = advertised_ip([advert("B", PORT), advert("A", PORT + 1)].into_iter(), "A");
        assert!(lan.target(162, wrong).is_none());
        let hint = advertised_ip([advert("A", PORT)].into_iter(), "A");
        assert_eq!(lan.target(162, hint).unwrap().ip.to_string(), "192.0.2.7");
        assert_eq!(lan.target(190, None).unwrap().ip.to_string(), "192.0.2.1");
        assert!(!lan.handshaking());
        assert!(lan.network().is_none());
    }

    #[test]
    fn a_board_challenge_is_visible_only_until_the_attempt_ends() {
        let mut lan = Lan::new(&std::env::temp_dir().join("mini-quiet-challenge"));
        lan.profile =
            Some(Profile { ssid: "Test".into(), ip: "192.0.2.1".parse().unwrap(), id: "A".into(), key: [0; 32] });
        let (queue, _rx) = mpsc::sync_channel(1);
        let (tx, events) = mpsc::sync_channel(1);
        lan.worker = Some(Worker { queue, events, flash: None, version: None, acknowledged: None });
        assert!(!lan.handshaking());
        tx.send(State::Handshake(true)).unwrap();
        lan.tick_with(100, false, false, mock_worker);
        assert!(lan.handshaking());
        assert!(lan.network().is_none());
        drop(tx);
        lan.tick_with(101, false, false, mock_worker);
        assert!(!lan.handshaking());
    }

    #[test]
    fn verified_drop_starts_recovery_without_waiting_for_another_tick() {
        let mut lan = Lan::new(&std::env::temp_dir().join("mini-wifi-immediate"));
        lan.profile =
            Some(Profile { ssid: "Test".into(), ip: "127.0.0.1".parse().unwrap(), id: "A".into(), key: [0; 32] });
        let (queue, _rx) = mpsc::sync_channel(1);
        let (tx, events) = mpsc::sync_channel(1);
        lan.worker = Some(Worker { queue, events, flash: None, version: None, acknowledged: Some(Instant::now()) });
        // A healthy connection suppresses all work. A lost one earns one immediate try.
        lan.tick_with(99, false, true, |_, _, _| panic!("healthy session must not be restarted"));
        assert!(lan.network().is_some());
        drop(tx);
        lan.tick_with(100, false, true, mock_worker);
        assert!(lan.worker.is_some(), "reconnect must start before a standby BLE write can block the daemon");
        assert!(lan.network().is_none());
    }

    #[test]
    fn established_wifi_reconnects_once_before_slow_standby_search() {
        let mut lan = Lan::new(&std::env::temp_dir().join("mini-reconnect-test"));
        lan.profile =
            Some(Profile { ssid: "Test".into(), ip: "192.0.2.1".parse().unwrap(), id: "A".into(), key: [0; 32] });
        for confirmed in [true, false] {
            let (queue, _rx) = mpsc::sync_channel::<Write>(1);
            let (tx, events) = mpsc::sync_channel(1);
            lan.worker =
                Some(Worker { queue, events, flash: None, version: None, acknowledged: confirmed.then(Instant::now) });
            drop(tx);
            lan.tick_with(100, false, true, mock_worker);
            assert_eq!(lan.retry, if confirmed { 100 } else { 160 });
        }
    }

    #[test]
    fn wifi_disconnect_backs_off_on_a_healthy_cable_only() {
        for (standby, delay) in [(true, 60), (false, 1)] {
            let mut lan = Lan::new(&std::env::temp_dir().join("mini-standby-test"));
            lan.profile =
                Some(Profile { ssid: "Test".into(), ip: "192.0.2.1".parse().unwrap(), id: "A".into(), key: [0; 32] });
            let (queue, _rx) = mpsc::sync_channel::<Write>(1);
            let (tx, events) = mpsc::sync_channel(1);
            lan.worker = Some(Worker { queue, events, flash: None, version: None, acknowledged: None });
            drop(tx);
            lan.tick(100, false, standby);
            assert_eq!(lan.retry, 100 + delay);
        }
    }
    #[test]
    fn a_second_failed_payload_waits_on_the_working_link() {
        let mut lan = Lan::new(&std::env::temp_dir().join("mini-second-failure"));
        lan.tick(100, false, true);
        lan.lost_session(100, true);
        assert_eq!(lan.retry, 100);
        lan.lost_session(102, true);
        assert_eq!(lan.retry, 162);
        lan.tick(103, false, false);
        assert!(lan.retry <= 103);
    }

    #[test]
    fn loss_of_last_fallback_cancels_standby_cooldown_once() {
        let mut lan = Lan::new(&std::env::temp_dir().join("mini-lost-standby"));
        lan.tick(100, false, true);
        lan.retry = 160;
        lan.tick(101, false, false);
        assert!(lan.retry <= 101);
        lan.retry = 104;
        lan.tick(102, false, false);
        assert_eq!(lan.retry, 104);
    }

    #[test]
    fn usb_loss_preserves_an_acknowledged_wifi_backup() {
        let mut lan = Lan::new(&std::env::temp_dir().join("mini-usb-lost"));
        let (queue, _rx) = mpsc::sync_channel::<Write>(1);
        let (_tx, events) = mpsc::sync_channel(1);
        lan.worker = Some(Worker { queue, events, flash: None, version: None, acknowledged: Some(Instant::now()) });
        lan.retry_unavailable();
        assert!(lan.worker.is_some());
        lan.worker.as_mut().unwrap().acknowledged = None;
        lan.retry_unavailable();
        assert!(lan.worker.is_some(), "never abort a handshake in progress");
        lan.worker.as_mut().unwrap().acknowledged = Some(Instant::now() - Duration::from_secs(2));
        lan.retry_unavailable();
        assert!(lan.worker.as_ref().unwrap().live(), "a 2 s old reply is still live");
        lan.worker.as_mut().unwrap().acknowledged = Some(Instant::now() - Duration::from_secs(21));
        lan.retry_unavailable();
        assert!(lan.worker.is_none());
        lan.retry = 60;
        lan.retry_unavailable();
        assert_eq!(lan.retry, 0);
    }
    #[test]
    fn off_channel_scan_defers_usage_until_last_page_with_a_bound() {
        let tmp = std::env::temp_dir().join(format!("mini-scan-gap-{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        let mut lan = Lan::new(&tmp);
        for id in [None, Some("board")] {
            private_file(&tmp, REQUEST, br#"{"wifi":{"scan":23}}"#).unwrap();
            lan.setup_frame(100, true, id, None).unwrap();
            assert!(lan.scanning(105));
            assert!(!lan.scanning(109));
            lan.answer_from(&serde_json::json!({"scan":22,"ok":true,"done":true}), id.is_some());
            assert!(lan.scanning(106));
            lan.answer_from(&serde_json::json!({"scan":23,"ok":true,"done":true}), id.is_some());
            assert!(!lan.scanning(106));
        }
        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn a_slow_board_ack_within_the_handover_budget_keeps_the_link() {
        let mut lan = Lan::new(&std::env::temp_dir().join("mini-slow-ack-test"));
        let (queue, rx) = mpsc::sync_channel::<Write>(1);
        let (_tx, events) = mpsc::sync_channel(1);
        lan.worker = Some(Worker { queue, events, flash: None, version: None, acknowledged: Some(Instant::now()) });
        let board = std::thread::spawn(move || {
            let Write::Payload(_, done) = rx.recv().unwrap() else { panic!() };
            std::thread::sleep(Duration::from_millis(2200));
            let _ = done.send(true);
        });
        let delivered = lan.write(b"write").await;
        board.join().unwrap();
        assert!(delivered && lan.worker.is_some());
    }
    #[tokio::test]
    async fn socket_write_only_succeeds_after_the_board_replies() {
        let mut lan = Lan::new(&std::env::temp_dir().join("mini-ack-test-empty"));
        let (queue, rx) = mpsc::sync_channel::<Write>(1);
        let (_tx, events) = mpsc::sync_channel(1);
        lan.worker = Some(Worker { queue, events, flash: None, version: None, acknowledged: Some(Instant::now()) });
        let board = std::thread::spawn(move || {
            let Write::Payload(_, done) = rx.recv().unwrap() else { panic!() };
            done.send(true).unwrap();
            let Write::Payload(_, dropped) = rx.recv().unwrap() else { panic!() };
            drop(dropped);
        });
        assert!(lan.write(b"write").await);
        let edge = lan.transitions();
        assert!(!lan.write(b"drop").await);
        assert!(lan.worker.is_none());
        // The worker may still be blocked in IO. Losing a write must
        // wake the scheduler without waiting for it to exit.
        assert!(tokio::time::timeout(Duration::from_millis(120), edge.notified()).await.is_ok());
        board.join().unwrap();
    }
    #[test]
    fn boot_diagnostics_need_a_complete_heartbeat() {
        assert_eq!(boot_sample(BEAT), None);
        assert_eq!(boot_sample(br#"{"beat":1,"ms":0}"#), None);
        assert_eq!(boot_sample(br#"{"ms":450,"reset":1}"#), None);
        assert_eq!(boot_sample(br#"{"beat":1,"ms":450,"reset":1,"vbus":false}"#), Some((450, 1, Some(false))));
        assert_eq!(heartbeat(br#"{"beat":1,"rssi":-54,"ver":"mini-2.9.2"}"#), Some(-54));
    }

    #[test]
    fn gcm_direction_replay_and_limit() {
        let session = || Session::derive(&[4; 32], &[7; 16], &[9; 16]).unwrap();
        let mut s = session();
        let m = s.seal(&[3; 500], *b"MAC1").unwrap();
        assert_eq!(m.len(), 516);
        assert!(s.seal(&[0; 501], *b"MAC1").is_err());
        let mut r = session();
        assert_eq!(r.open(m.clone(), *b"MAC1").unwrap(), vec![3; 500]);
        assert!(r.open(m.clone(), *b"MAC1").is_err());
        assert!(session().open(m.clone(), *b"BRD1").is_err());
        let mut bad = m.into_data().to_vec();
        bad[3] ^= 1;
        assert!(session().open(Message::binary(bad), *b"MAC1").is_err());
    }
    #[test]
    fn websocket_challenge_then_both_directions() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let profile = Profile { ssid: "Demo".into(), key: [0xab; 32], ip: addr.ip(), id: "demo".into() };
        let key = profile.key;
        let board = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(TIMEOUT)).unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let mac: [u8; 16] = ws.read().unwrap().into_data().as_ref().try_into().unwrap();
            let mut session = Session::derive(&key, &mac, &[9; 16]).unwrap();
            ws.send(Message::binary(vec![9; 16])).unwrap();
            assert_eq!(session.open(ws.read().unwrap(), *b"MAC1").unwrap(), br#"{"hello":1}"#);
            ws.send(session.seal(br#"{"ready":1}"#, *b"BRD1").unwrap()).unwrap();
            assert_eq!(session.open(ws.read().unwrap(), *b"MAC1").unwrap(), BEAT);
            ws.send(session.seal(BEAT, *b"BRD1").unwrap()).unwrap();
            assert_eq!(session.open(ws.read().unwrap(), *b"MAC1").unwrap(), br#"{"ma":[]}"#);
            ws.send(session.seal(br#"{"next":true}"#, *b"BRD1").unwrap()).unwrap();
        });
        let mut answered = false;
        let mut sock = Socket::connect_at(&profile, addr, || answered = true).unwrap();
        assert!(answered);
        sock.send(br#"{"ma":[]}"#).unwrap();
        sock.ws.get_mut().set_read_timeout(Some(TIMEOUT)).unwrap();
        assert_eq!(device_event(TX_UUID, &sock.receive().unwrap().unwrap()), Some(DeviceEvent::NextAccount));
        board.join().unwrap();
    }

    #[test]
    fn off_channel_probe_waits_for_the_previous_reply() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let profile = Profile { ssid: "Demo".into(), key: [0xab; 32], ip: addr.ip(), id: "demo".into() };
        let key = profile.key;
        let (queue, writes) = mpsc::sync_channel(1);
        let (states, events) = mpsc::sync_channel(8);
        let board = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(TIMEOUT)).unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let mac: [u8; 16] = ws.read().unwrap().into_data().as_ref().try_into().unwrap();
            let mut session = Session::derive(&key, &mac, &[9; 16]).unwrap();
            ws.send(Message::binary(vec![9; 16])).unwrap();
            assert_eq!(session.open(ws.read().unwrap(), *b"MAC1").unwrap(), br#"{"hello":1}"#);
            ws.send(session.seal(br#"{"ready":1}"#, *b"BRD1").unwrap()).unwrap();
            assert_eq!(session.open(ws.read().unwrap(), *b"MAC1").unwrap(), BEAT);
            ws.send(session.seal(BEAT, *b"BRD1").unwrap()).unwrap();
            assert_eq!(session.open(ws.read().unwrap(), *b"MAC1").unwrap(), BEAT);
            // The radio is scanning. A second unacknowledged beat would
            // queue behind the first and burst into the small board inbox.
            ws.get_mut().set_read_timeout(Some(HEARTBEAT + Duration::from_millis(300))).unwrap();
            assert!(
                matches!(ws.read(), Err(tungstenite::Error::Io(e)) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut))
            );
            ws.send(session.seal(BEAT, *b"BRD1").unwrap()).unwrap();
            assert!(matches!(events.recv_timeout(TIMEOUT), Ok(State::Ack(_))));
            drop(queue);
        });
        let sock = Socket::connect_at(&profile, addr, || {}).unwrap();
        let _ = serve_socket(sock, writes, states);
        board.join().unwrap();
    }

    #[test]
    fn scan_prefers_visible_current_and_keeps_strongest_per_name() {
        let mut networks = vec![
            Network("A".into(), -90, false),
            Network("B".into(), -70, true),
            Network("A".into(), -40, true),
            Network("C".into(), -55, false),
            Network("".into(), -20, false),
        ];
        rank(&mut networks, Some("B"));
        assert_eq!(
            networks,
            vec![Network("B".into(), -70, true), Network("A".into(), -40, true), Network("C".into(), -55, false)]
        );
        rank(&mut networks, Some("not visible"));
        assert_eq!(networks[0].0, "A");
        assert_eq!(networks.len(), 3);
    }
    #[test]
    fn scanning_on_either_setup_link_preserves_acknowledged_wifi() {
        let root = std::env::temp_dir().join(format!("mini-live-scan-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let mut lan = Lan::new(&root);
        lan.profile =
            Some(Profile { ssid: "Live".into(), ip: "127.0.0.1".parse().unwrap(), id: "A".into(), key: [0; 32] });
        let (queue, _rx) = mpsc::sync_channel(1);
        let (_tx, events) = mpsc::sync_channel(1);
        lan.worker = Some(Worker { queue, events, flash: None, version: None, acknowledged: Some(Instant::now()) });
        for id in [None, Some("A")] {
            private_file(&root, REQUEST, br#"{"wifi":{"scan":22}}"#).unwrap();
            lan.retry_unavailable();
            assert!(lan.setup_frame(1, true, id, None).is_some());
            lan.tick_with(2, false, true, |_, _, _| panic!("a scan must not restart Wi-Fi"));
            assert_eq!(lan.network(), Some("Live"));
            lan.answer_from(&serde_json::json!({"scan":22,"done":true,"ok":true}), id.is_some());
            assert!(lan.pending.is_none());
            assert_eq!(lan.network(), Some("Live"));
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scan_replies_cannot_complete_a_join_or_a_newer_scan() {
        let root = std::env::temp_dir().join(format!("mini-scan-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let mut lan = Lan::new(&root);
        private_file(&root, REQUEST, br#"{"wifi":{"scan":22}}"#).unwrap();
        assert!(lan.setup_frame(1, true, None, None).is_some());
        lan.answer(&serde_json::json!({"scan":21,"done":true,"ok":true}));
        assert!(lan.pending.is_some());
        lan.answer(&serde_json::json!({"scan":22,"ap":["Demo",-62,true]}));
        lan.answer(&serde_json::json!({"scan":22,"done":true,"ok":true}));
        assert!(lan.pending.is_none());
        assert!(fs::read_to_string(root.join(RESPONSE)).unwrap().contains("Demo"));
        private_file(&root, REQUEST, &setup("Example", "pass", "UTC0").unwrap()).unwrap();
        lan.setup_frame(2, true, None, None).unwrap();
        lan.setup_sent();
        assert!(joining(&root));
        lan.answer(&serde_json::json!({"scan":22,"done":true,"ok":false}));
        assert!(lan.pending.is_some());
        lan.answer(&serde_json::json!({"err":"server"}));
        assert_eq!(fs::read_to_string(root.join(RESPONSE)).unwrap(), "server");
        assert!(lan.profile.is_none());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn usb_setup_uses_board_id_and_accepts_only_its_own_replies() {
        let root = std::env::temp_dir().join(format!("mini-usb-scan-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let id = "aa:bb:cc:dd:ee:ff";
        let mut lan = Lan::new(&root);
        private_file(&root, REQUEST, br#"{"wifi":{"scan":14}}"#).unwrap();
        let raw = lan.setup_frame(1, true, Some(id), None).unwrap();
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&raw).unwrap()["wifi"]["id"], id);
        lan.answer_from(&serde_json::json!({"scan":14,"done":true,"ok":true}), false);
        assert!(lan.pending.is_some());
        lan.answer_from(&serde_json::json!({"scan":14,"aps":[["A",-32,true]],"done":false}), true);
        lan.answer_from(&serde_json::json!({"scan":14,"aps":[["B",-43,false]],"done":true,"ok":true}), true);
        let result = fs::read_to_string(root.join(RESPONSE)).unwrap();
        assert!(result.contains(r#""A""#) && result.contains(r#""B""#));
        let raw = setup(&"\"".repeat(32), &"\\".repeat(64), &"\"".repeat(80)).unwrap();
        private_file(&root, REQUEST, &raw).unwrap();
        assert!(lan.setup_frame(2, true, Some(id), None).unwrap().len() <= MAX_WRITE);
        assert!(lan.pending.as_ref().unwrap().0.get("pass").is_none());
        lan.answer_from(&serde_json::json!({"ip":"192.0.2.4","ok":true,"id":"11:22:33:44:55:66"}), true);
        assert!(lan.pending.is_some());
        lan.answer_from(&serde_json::json!({"ip":"192.0.2.4","ok":true,"id":id}), true);
        assert_eq!(lan.saved_id(), Some(id));
        assert_eq!(fs::read_to_string(root.join(RESPONSE)).unwrap(), "OK");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn escaped_setup_fits_ble() {
        let raw = setup(&"\"".repeat(32), &"\\".repeat(64), &"\"".repeat(80)).unwrap();
        assert!(raw.len() <= 500);
        assert!(setup("bad\nssid", "", "UTC0").is_err());
    }
}
