//! A cable session holds the device only for a request/reply, so unplug,
//! debug capture and the USB installer do not compete with an open reader.
use mini_display_ble::{device_event, DeviceEvent, TX_UUID};
use mini_display_flash::device;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tokio::task::JoinHandle;

#[derive(Clone, Debug)]
struct Board {
    path: String,
    id: String,
    version: String,
    uptime_ms: Option<u64>,
    usb_wifi: bool,
}
type Reply = Option<(Board, Option<DeviceEvent>)>;

fn identity(path: &str, info: &serde_json::Value, expected: Option<&str>) -> Option<Board> {
    let id = info["id"].as_str()?;
    let version = info["ver"].as_str()?;
    if info["usb"] != 1
        || info["env"] != "waveshare_amoled_216"
        || !version.starts_with("mini-")
        || !crate::ipc::valid_board_id(id)
        || expected.is_some_and(|v| v != id)
    {
        return None;
    }
    Some(Board {
        path: path.into(),
        id: id.into(),
        version: version.into(),
        usb_wifi: info["usb_wifi"] == 1,
        uptime_ms: info["ms"].as_u64(),
    })
}
fn exchange(root: &Path, expected: Option<String>, board: Option<Board>, frame: Option<Vec<u8>>) -> Probe {
    let Ok(_guard) = crate::usb_install::lease(root) else { return Probe::default() };
    let timeout = Duration::from_millis(550);
    let id = expected.as_deref().or_else(|| board.as_ref().map(|b| b.id.as_str()));
    let Some(port) = crate::usb_install::selected_port(id) else { return Probe::default() };
    let path = &port.path;
    if board.as_ref().is_some_and(|b| b.path != *path) {
        return Probe::default();
    }
    if let Err(err) = device::check_free(path) {
        return Probe { busy: matches!(err, device::DeviceError::Busy { .. }), ..Default::default() };
    }
    let mut silent = false;
    let reply = request(path, id, board.as_ref(), frame.as_deref(), |cmd, key| {
        // Each query reopens the port. A hot-plug can reuse a path between
        // the info response and the write, including a Wi-Fi setup write.
        let present = crate::usb_install::selected_port(id)?;
        if present.path != *path || present.serial_number != port.serial_number {
            return None;
        }
        let answer = device::query_json(path, cmd, key, timeout);
        // After a Mac restart macOS answers for the dead port with a device
        // error. Busy, refused or unplugged are other cases.
        silent = matches!(answer, Ok(None) | Err(device::DeviceError::Serial(_)));
        answer.ok().flatten()
    });
    Probe { silent: silent && reply.is_none(), reply, busy: false }
}
fn request(
    path: &str,
    expected: Option<&str>,
    board: Option<&Board>,
    frame: Option<&[u8]>,
    mut query: impl FnMut(&str, &str) -> Option<serde_json::Value>,
) -> Reply {
    // A hardware reset can leave the port present throughout. Re-read
    // identity and uptime even on a healthy path so a restart between
    // two polls doesn't silently keep the previous delivery receipts.
    let info = query("info", "id");
    let expected = expected.or_else(|| board.map(|b| b.id.as_str()));
    let b = if let Some(info) = info.as_ref().filter(|v| v.get("factory").is_none()) {
        identity(path, info, expected)?
    } else {
        // A physical reset erases NVS, then drains only poll-id (not info)
        // for 3.3 seconds. On a previously verified port ask for the receipt
        // only. No payload may be sent or credited without fresh identity.
        let known = board.filter(|b| b.path == path && expected == Some(b.id.as_str()))?;
        if info.is_some_and(|v| v["id"] != known.id || v["factory"] != "done") {
            return None;
        }
        let ack = query(&format!("poll-id {}", known.id), "ok")?;
        if ack["usb"] != true
            || ack["ok"] != true
            || ack["event"]["id"] != known.id
            || ack["event"]["factory"] != "done"
        {
            return None;
        }
        return Some((known.clone(), Some(DeviceEvent::Factory(known.id.clone(), "done".into()))));
    };
    if board.is_none() {
        log::info!("USB: first reply, Mini Display identity verified");
    }
    let line = if let Some(bytes) = frame {
        let s = std::str::from_utf8(bytes).ok()?;
        if s.len() > 500 || !s.starts_with('{') || s.contains(['\r', '\n']) {
            return None;
        }
        // The board can reboot into older software between the UI check and this write.
        if let Some(setup) = serde_json::from_str::<serde_json::Value>(s).ok()?.get("wifi") {
            if !b.usb_wifi || setup["id"] != b.id {
                return None;
            }
        }
        s.to_string()
    } else {
        format!("poll-id {}", b.id)
    };
    // Both info and the actual reply include "usb". Only the
    // acknowledgement has an "ok" field.
    let v = query(&line, "ok")?;
    if v["usb"] != true || v["ok"] != true {
        return None;
    }
    let ev = if v["event"]["refresh"] == true {
        Some(DeviceEvent::Refresh)
    } else {
        device_event(TX_UUID, v["event"].to_string().as_bytes())
    };
    Some((b, ev))
}
pub(crate) struct Cable {
    root: PathBuf,
    board: Option<Board>,
    last: Option<Instant>,
    probe: Option<JoinHandle<Probe>>,
    busy: bool,
    attached: bool,
    next: Instant,
    events: Vec<DeviceEvent>,
    restarted: bool,
    epoch: Instant,
    /// Since when every try on the free port went without an answer.
    silent: Option<Instant>,
    reattach_after: Option<Instant>,
}
/// How long a listed port may stay silent before the board is asked to attach
/// again, and how long until it is asked once more.
const SILENT: Duration = Duration::from_secs(45);
const REATTACH_AGAIN: Duration = Duration::from_secs(1800);
/// The request itself got lost. The board takes one a minute.
const REATTACH_RETRY: Duration = Duration::from_secs(90);
/// How one try on the port went.
#[derive(Default)]
struct Probe {
    reply: Reply,
    busy: bool,
    /// The port was free, took the question and gave nothing back.
    silent: bool,
}
impl Cable {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            board: None,
            last: None,
            probe: None,
            busy: false,
            attached: false,
            next: Instant::now(),
            events: vec![],
            restarted: false,
            epoch: Instant::now(),
            silent: None,
            reattach_after: None,
        }
    }
    /// After a Mac restart the port can be listed and dead both ways until the
    /// board attaches again. True when it is time to ask for that over Wi-Fi:
    /// only after real tries on a free port, the last of them just now, never
    /// while an installer or another program has the port.
    pub fn reattach_due(&self, now: Instant) -> bool {
        self.attached
            && self.probe.is_none()
            && self.silent.is_some_and(|t| now.duration_since(t) >= SILENT)
            && self.reattach_after.is_none_or(|t| now >= t)
    }
    /// Take the port for the request itself: whoever took it since the last
    /// try, an installer above all, must not lose the board under its hands.
    /// Hold the result until the request is through.
    pub async fn claim(&self, expected: Option<String>) -> Option<crate::ipc::ProcessLock> {
        let root = self.root.clone();
        tokio::task::spawn_blocking(move || {
            let lease = crate::usb_install::lease(&root).ok()?;
            let port = crate::usb_install::selected_port(expected.as_deref())?;
            device::check_free(&port.path).ok()?;
            Some(lease)
        })
        .await
        .ok()?
    }
    pub fn reattach_asked(&mut self, now: Instant, acknowledged: bool) {
        self.silent = None;
        self.reattach_after = Some(now + if acknowledged { REATTACH_AGAIN } else { REATTACH_RETRY });
    }
    pub fn reset(&mut self) {
        if let Some(h) = self.probe.take() {
            h.abort()
        }
        self.board = None;
        self.busy = false;
        self.last = None;
        self.next = Instant::now();
        self.restarted = false;
        self.silent = None;
        self.events.clear()
    }
    pub fn take_restart(&mut self) -> bool {
        std::mem::take(&mut self.restarted)
    }
    pub fn live(&self) -> bool {
        self.board.is_some() && self.last.is_some_and(|t| t.elapsed() < Duration::from_secs(20))
    }
    pub fn id(&self) -> Option<&str> {
        self.board.as_ref().map(|b| b.id.as_str()).filter(|_| self.live())
    }
    /// Keep the verified identity until a pending reset is sent. Dropping
    /// a spawn_blocking task does not close its serial handle.
    pub async fn suspend(&mut self) {
        self.collect().await;
    }
    pub fn port(&self) -> Option<&str> {
        self.board.as_ref().filter(|_| self.live()).map(|b| b.path.as_str())
    }
    pub fn setup_id(&self) -> Option<&str> {
        self.id().filter(|_| self.board.as_ref().is_some_and(|b| b.usb_wifi))
    }
    pub fn version(&self) -> Option<String> {
        self.board.as_ref().filter(|_| self.live()).map(|b| b.version.clone())
    }
    /// USB metadata only. A port is not proof of an answering board.
    pub fn attached(&self) -> bool {
        self.attached
    }
    pub fn busy(&self) -> bool {
        self.busy
    }
    fn completed(&mut self, p: Probe) -> bool {
        let since = self.silent;
        let accepted = self.accept(p.reply);
        self.busy = p.busy && !accepted;
        self.silent = (p.silent && !accepted).then(|| since.unwrap_or_else(Instant::now));
        accepted
    }
    fn accept(&mut self, r: Reply) -> bool {
        let Some((board, event)) = r else {
            self.reset();
            self.next = Instant::now() + Duration::from_millis(800);
            return false;
        };
        if !self.live() {
            log::info!("USB ready at {} ms, board uptime {:?} ms", self.epoch.elapsed().as_millis(), board.uptime_ms)
        }
        if let Some((previous, current)) = self.board.as_ref().and_then(|b| b.uptime_ms).zip(board.uptime_ms) {
            if current < previous {
                log::info!("USB: board restarted, uptime {current} ms");
                self.restarted = true;
            }
        }
        self.board = Some(board);
        self.last = Some(Instant::now());
        self.next = if matches!(&event, Some(DeviceEvent::Wifi(v)) if v["done"] == false) {
            Instant::now() // pull the next scan page on the next tick
        } else {
            Instant::now() + Duration::from_millis(900)
        };
        self.events.extend(event);
        !self.reset_received()
    }
    fn reset_received(&self) -> bool {
        self.events.iter().any(|ev| matches!(ev,DeviceEvent::Factory(_,state) if state=="done"))
    }
    async fn collect(&mut self) {
        if let Some(h) = self.probe.take() {
            self.completed(h.await.unwrap_or_default());
        }
    }
    pub async fn tick(&mut self, expected: Option<String>, paused: bool) -> Vec<DeviceEvent> {
        if paused {
            self.reset();
            return vec![];
        }
        if self.probe.as_ref().is_some_and(|p| p.is_finished()) {
            self.collect().await
        }
        // The port can vanish between the receipt and this tick.
        if self.reset_received() {
            return std::mem::take(&mut self.events);
        }
        if self
            .board
            .as_ref()
            .is_some_and(|b| !Path::new(&b.path).exists() || expected.as_ref().is_some_and(|s| s != &b.id))
        {
            self.reset()
        }
        if self.probe.is_none() && Instant::now() >= self.next {
            self.attached = crate::usb_install::selected_port(expected.as_deref()).is_some();
            if !self.attached {
                self.next = Instant::now() + Duration::from_millis(800);
                self.busy = false;
                self.silent = None;
                return std::mem::take(&mut self.events);
            }
            let (root, b) = (self.root.clone(), self.board.clone());
            self.probe = Some(tokio::task::spawn_blocking(move || exchange(&root, expected, b, None)));
        }
        std::mem::take(&mut self.events)
    }
    pub async fn write(&mut self, bytes: &[u8]) -> bool {
        self.collect().await;
        if !self.live() || self.reset_received() {
            return false;
        }
        let (root, b, data) = (self.root.clone(), self.board.clone(), bytes.to_vec());
        self.completed(
            tokio::task::spawn_blocking(move || exchange(&root, None, b, Some(data))).await.unwrap_or_default(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_busy_cable_is_neither_disconnected_nor_still_connecting() {
        let mut cable = Cable::new(&std::env::temp_dir());
        assert!(!cable.completed(Probe { busy: true, ..Default::default() }));
        assert!(cable.busy() && !cable.live());
        cable.completed(Probe::default());
        assert!(!cable.busy());
    }
    #[test]
    fn only_real_silence_on_a_free_port_asks_for_a_new_attachment() {
        let silent = || Probe { silent: true, ..Default::default() };
        let mut cable = Cable::new(&std::env::temp_dir());
        cable.attached = true;
        let later = |s| Instant::now() + SILENT + Duration::from_secs(s);
        // Kept from the port by an installer or its marker: no try, no silence.
        cable.completed(Probe::default());
        assert!(!cable.reattach_due(later(600)));
        cable.completed(silent());
        cable.completed(silent());
        assert!(!cable.reattach_due(Instant::now()));
        assert!(cable.reattach_due(later(0)));
        cable.attached = false;
        assert!(!cable.reattach_due(later(0)), "unplugged since");
        cable.attached = true;
        // Someone else's serial monitor starts the wait over.
        cable.completed(Probe { busy: true, ..Default::default() });
        assert!(!cable.reattach_due(later(0)));
        // The request got lost: again after a short pause, else a long one.
        let t = later(0);
        for (acknowledged, wait) in [(false, REATTACH_RETRY), (true, REATTACH_AGAIN)] {
            cable.completed(silent());
            cable.reattach_asked(t, acknowledged);
            assert!(!cable.reattach_due(t + wait));
            cable.completed(silent());
            assert!(!cable.reattach_due(t + wait - Duration::from_secs(1)));
            assert!(cable.reattach_due(t + wait));
        }
    }
    #[test]
    fn physical_reset_replies_only_to_poll_id_and_never_gets_a_settings_frame() {
        let id = "aa:bb:cc:dd:ee:ff";
        let board = Board {
            path: "port".into(),
            id: id.into(),
            version: "mini-2.9.2".into(),
            usb_wifi: false,
            uptime_ms: Some(10000),
        };
        let done = serde_json::json!({"factory":"done","id":id});
        for info in [None, Some(done.clone())] {
            let mut commands = Vec::new();
            let reply = request("port", Some(id), Some(&board), Some(b"{}"), |cmd, _| {
                commands.push(cmd.to_owned());
                if cmd == "info" {
                    info.clone()
                } else {
                    Some(serde_json::json!({"ok":true,"usb":true,"event":done}))
                }
            });
            assert_eq!(commands, ["info", "poll-id aa:bb:cc:dd:ee:ff"]);
            assert!(
                matches!(reply,Some((_,Some(DeviceEvent::Factory(board_id,state)))) if board_id==id && state=="done")
            );
        }
        for ack in [
            serde_json::json!({"ok":true,"usb":true}),
            serde_json::json!({"ok":true,"usb":true,"event":{"factory":"done","id":"aa:bb:cc:dd:ee:00"}}),
        ] {
            assert!(
                request("port", Some(id), Some(&board), None, |cmd, _| (cmd != "info").then(|| ack.clone())).is_none()
            );
        }
        for (known, info) in [(Some(&board), Some(serde_json::json!({"id":"aa:bb:cc:dd:ee:00"}))), (None, None)] {
            assert!(request("port", Some(id), known, None, |cmd, _| {
                assert_eq!(cmd, "info");
                info.clone()
            })
            .is_none());
        }
    }

    #[tokio::test]
    async fn reset_survives_port_loss_and_does_not_ack_a_write() {
        let id = "aa:bb:cc:dd:ee:ff";
        let mut cable = Cable::new(Path::new("."));
        let board = Board {
            path: "missing".into(),
            id: id.into(),
            version: "mini-2.9.2".into(),
            usb_wifi: false,
            uptime_ms: Some(16000),
        };
        assert!(!cable.accept(Some((board, Some(DeviceEvent::Factory(id.into(), "done".into()))))));
        assert!(!cable.write(b"{}").await);
        assert!(
            matches!(cable.tick(Some(id.into()),false).await.as_slice(),[DeviceEvent::Factory(i,state)] if i==id && state=="done")
        );
    }

    #[test]
    fn restart_on_the_same_usb_path_needs_a_fresh_list_even_when_no_poll_failed() {
        let mut cable = Cable::new(Path::new("."));
        let board = |ms| {
            identity(
                "port",
                &serde_json::json!({
                    "env":"waveshare_amoled_216","ver":"mini-2.9.2","id":"aa:bb:cc:dd:ee:ff","ms":ms,"usb":1
                }),
                None,
            )
            .unwrap()
        };
        cable.accept(Some((board(54000), None)));
        cable.accept(Some((board(55500), None)));
        assert!(!cable.take_restart());
        cable.accept(Some((board(1200), None)));
        assert!(cable.take_restart());
        assert!(!cable.take_restart());
        assert!(cable.live());
    }

    #[tokio::test]
    async fn pausing_for_reset_waits_for_the_reader_and_keeps_the_identity() {
        let mut c = Cable::new(Path::new("."));
        c.probe = Some(tokio::task::spawn_blocking(|| Probe {
            reply: Some((
                Board {
                    path: "port".into(),
                    id: "aa:bb:cc:dd:ee:ff".into(),
                    version: "mini-2.9.2".into(),
                    usb_wifi: false,
                    uptime_ms: None,
                },
                None,
            )),
            ..Default::default()
        }));
        c.suspend().await;
        assert_eq!(c.id(), Some("aa:bb:cc:dd:ee:ff"));
        assert_eq!(c.port(), Some("port"));
        assert!(c.probe.is_none());
    }
    #[test]
    fn cable_wifi_requires_fresh_capability_for_the_target_board() {
        let id = "aa:bb:cc:dd:ee:ff";
        let mut info = serde_json::json!({"id":id,"ver":"mini-2.9.2","env":"waveshare_amoled_216","usb":1});
        let frame = serde_json::json!({"wifi":{"id":id,"scan":42}}).to_string();
        let mut c = Cable::new(Path::new("/"));
        c.accept(Some((identity("usb", &info, Some(id)).unwrap(), None)));
        assert_eq!(c.setup_id(), None);
        info["usb_wifi"] = 1.into();
        c.accept(Some((identity("usb", &info, Some(id)).unwrap(), None)));
        assert_eq!(c.setup_id(), Some(id));
        info["usb_wifi"] = 0.into();
        assert!(request("usb", Some(id), c.board.as_ref(), Some(frame.as_bytes()), |cmd, _| {
            assert_eq!(cmd, "info");
            Some(info.clone())
        })
        .is_none());
    }
    #[test]
    fn an_info_reply_alone_or_wrong_device_cannot_claim_usage() {
        let id = "aa:bb:cc:dd:ee:ff";
        let mut info = serde_json::json!({"env":"waveshare_amoled_216","ver":"mini-2.9.2","id":id});
        assert!(identity("usb", &info, None).is_none());
        info["usb"] = 1.into();
        assert!(identity("usb", &info, Some("aa:bb:cc:dd:ee:00")).is_none());
        let mut cable = Cable::new(Path::new("/"));
        cable.board = identity("usb", &info, Some(id));
        assert!(!cable.live());
        cable.last = Some(Instant::now());
        assert!(cable.live());
        cable.last = Some(Instant::now() - Duration::from_secs(21));
        assert!(!cable.live());
    }
}
