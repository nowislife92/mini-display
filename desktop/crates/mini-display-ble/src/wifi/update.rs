//! The one authenticated WebSocket worker owns both nonce counters.
//! During an update it services only the OTA window, then drops the socket.
use super::*;
use crate::{
    ota::{self, Reply},
    UpdateError as Error, UpdateProgress,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

const TAG: u8 = 0xf0;
const CHUNK: usize = 4096;
type Outcome<T> = std::result::Result<T, Error>;

/// Capabilities returned by the current authenticated main loop.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Flash {
    /// PlatformIO board target.
    pub env: String,
    /// Inactive partition capacity.
    pub slot: u32,
    /// Running partition offset, changes after a successful update.
    pub running: u32,
    /// A trial boot awaiting owner usage.
    pub pending: bool,
    /// Battery percent, negative if unknown.
    pub battery: i32,
    /// External power present.
    pub vbus: bool,
}
impl Flash {
    /// Refuse unsupported targets and insufficient power before transferring.
    pub fn check(&self, env: &str, size: usize) -> Outcome<()> {
        if self.env != env {
            return Err(Error::Board(3));
        }
        if self.slot == 0 || self.running == 0 {
            return Err(Error::Board(1));
        }
        if self.pending {
            return Err(Error::Board(13));
        }
        if size == 0 || size > self.slot as usize {
            return Err(Error::Board(2));
        }
        if !self.vbus && !(30..=100).contains(&self.battery) {
            return Err(Error::Board(14));
        }
        Ok(())
    }
}

pub(super) struct Upload {
    image: Vec<u8>,
    env: String,
    progress: Arc<Mutex<UpdateProgress>>,
    cancel: Arc<AtomicBool>,
    pub(super) result: tokio::sync::oneshot::Sender<Outcome<()>>,
}

impl Lan {
    /// The paired board's current OTA capability. None on old firmware.
    pub fn flash(&self) -> Option<&Flash> {
        self.worker.as_ref().filter(|w| w.live())?.flash.as_ref()
    }

    /// Queue a transfer on this exact session, never on a future connection.
    pub fn upload(
        &self,
        image: Vec<u8>,
        env: String,
        progress: Arc<Mutex<UpdateProgress>>,
        cancel: Arc<AtomicBool>,
    ) -> Outcome<tokio::sync::oneshot::Receiver<Outcome<()>>> {
        self.flash().ok_or(Error::Wifi)?.check(&env, image.len())?;
        let worker = self.worker.as_ref().ok_or(Error::Wifi)?;
        let (result, rx) = tokio::sync::oneshot::channel();
        worker
            .queue
            .try_send(Write::Update(Upload { image, env, progress, cancel, result }))
            .map_err(|_| Error::Wifi)?;
        Ok(rx)
    }
}

pub(super) fn valid_outgoing(data: &[u8]) -> bool {
    data.len() <= MAX_WRITE || (data.starts_with(&[TAG, 2]) && data.len() <= CHUNK + 6)
}

fn send(sock: &mut Socket, frame: &[u8]) -> Outcome<()> {
    let mut data = Vec::with_capacity(frame.len() + 1);
    data.push(TAG);
    data.extend_from_slice(frame);
    sock.send(&data).map_err(|_| Error::Wifi)
}

#[derive(Deserialize)]
struct Receipt {
    ota: Vec<u8>,
    heap: Option<[u32; 2]>,
}

impl Upload {
    fn read(&self, sock: &mut Socket, end: bool) -> Outcome<Reply> {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(12) {
            if !end && (self.cancel.load(Ordering::Relaxed) || self.result.is_closed()) {
                let _ = send(sock, &ota::ABORT_FRAME);
                return Err(Error::Cancelled);
            }
            let Some(bytes) = sock.receive().map_err(|_| if end { Error::LostAfterEnd } else { Error::Wifi })? else {
                continue;
            };
            // A heartbeat or an unsolicited board event can precede READY.
            let Ok(r) = serde_json::from_slice::<Receipt>(&bytes) else { continue };
            let reply = Reply::parse(&r.ota).ok_or(Error::Wifi)?;
            if let Some([free, largest]) = r.heap {
                if !matches!(reply, Reply::At(n) if n % (256 * 1024) != 0) {
                    log::info!("Wi-Fi update {reply:?}: internal free {free}, largest {largest}");
                }
            }
            return match reply {
                Reply::Error(code) => Err(Error::Board(code)),
                other => Ok(other),
            };
        }
        Err(if end { Error::LostAfterEnd } else { Error::Wifi })
    }

    /// Wait for a tap on the board, keeping the session alive: the board
    /// drops an owner it hasn't heard from.
    fn allowed(&self, sock: &mut Socket, tx: &SyncSender<State>, limit: Duration) -> Outcome<Reply> {
        let started = Instant::now();
        let mut beat: Option<Instant> = None;
        // One beat at a time: a stall would otherwise deliver several at once
        // and overflow the board's inbox, which closes the session.
        let mut awaiting = false;
        while started.elapsed() < limit {
            if self.cancel.load(Ordering::Relaxed) || self.result.is_closed() {
                let _ = send(sock, &ota::ABORT_FRAME);
                return Err(Error::Cancelled);
            }
            if !awaiting && beat.is_none_or(|t| t.elapsed() >= HEARTBEAT) {
                sock.send(BEAT).map_err(|_| Error::Wifi)?;
                beat = Some(Instant::now());
                awaiting = true;
            }
            let Some(bytes) = sock.receive().map_err(|_| Error::Wifi)? else { continue };
            tx.try_send(State::Ack(Instant::now())).map_err(|_| Error::Cancelled)?;
            awaiting &= heartbeat(&bytes).is_none();
            let Ok(r) = serde_json::from_slice::<Receipt>(&bytes) else { continue };
            return match Reply::parse(&r.ota).ok_or(Error::Wifi)? {
                Reply::Error(code) => Err(Error::Board(code)),
                other => Ok(other),
            };
        }
        Err(Error::Board(12))
    }

    pub(super) fn run(&self, sock: &mut Socket, tx: &SyncSender<State>) -> Outcome<()> {
        let total = self.image.len() as u32;
        let hash = ring::digest::digest(&ring::digest::SHA256, &self.image);
        let begin = ota::begin_frame(total, hash.as_ref().try_into().expect("SHA-256"), &self.env);
        let start = Instant::now();
        send(sock, &begin)?;
        let mut reply = self.read(sock, false)?;
        if let Reply::Confirm { secs } = reply {
            *self.progress.lock().map_err(|_| Error::Cancelled)? = UpdateProgress::Confirming { secs };
            reply = self.allowed(sock, tx, Duration::from_secs(u64::from(secs) + 5))?;
        }
        let Reply::Ready { mtu: 4096, window: window @ 4096..=65536 } = reply else {
            return Err(Error::Wifi);
        };
        let mut sender = ota::Sender::new(total, CHUNK, window);
        let mut ack = Instant::now();
        let mut last_progress = ack;
        while !sender.complete() {
            while let Some(range) = sender.next_chunk() {
                send(sock, &ota::data_frame(range.start as u32, &self.image[range]))?;
            }
            let reply = self.read(sock, false)?;
            if !matches!(reply, Reply::At(n) | Reply::Resend(n) if n <= total) {
                return Err(Error::Wifi);
            }
            let old = sender.acked();
            sender.on_reply(reply);
            if sender.acked() > old {
                last_progress = Instant::now();
                *self.progress.lock().map_err(|_| Error::Cancelled)? =
                    UpdateProgress::Sending { done: sender.acked(), total };
            } else if last_progress.elapsed() > Duration::from_secs(12) {
                return Err(Error::Wifi);
            }
            if ack.elapsed() >= HEARTBEAT {
                ack = Instant::now();
                tx.try_send(State::Ack(ack)).map_err(|_| Error::Cancelled)?;
            }
        }
        *self.progress.lock().map_err(|_| Error::Cancelled)? = UpdateProgress::Verifying;
        send(sock, &ota::END_FRAME).map_err(|_| Error::LostAfterEnd)?;
        if self.read(sock, true)? != Reply::Done {
            return Err(Error::LostAfterEnd);
        }
        log::info!(
            "Wi-Fi update verified {total} bytes in {} ms ({:.1} KiB/s)",
            start.elapsed().as_millis(),
            total as f64 / 1024.0 / start.elapsed().as_secs_f64()
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flash() -> Flash {
        Flash {
            env: "waveshare_amoled_216".into(),
            slot: 3342336,
            running: 65536,
            pending: false,
            battery: 30,
            vbus: false,
        }
    }

    #[test]
    fn battery_slot_and_target_are_checked_before_sending() {
        let mut f = flash();
        assert!(f.check(&f.env, 1).is_ok());
        assert!(matches!(f.check("other", 1), Err(Error::Board(3))));
        assert!(matches!(f.check(&f.env, 3342337), Err(Error::Board(2))));
        for b in [-1, 0, 29] {
            f.battery = b;
            assert!(matches!(f.check(&f.env, 1), Err(Error::Board(14))));
        }
        f.vbus = true;
        assert!(f.check(&f.env, 1).is_ok());
        f.pending = true;
        assert!(matches!(f.check(&f.env, 1), Err(Error::Board(13))));
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Case {
        DropHalf,
        RejectHash,
        Success,
        Tapped,
        NotTapped,
        LostAfterEnd,
        Cancel,
    }
    // Read the Mac direction using the same nonce + tag checks as the
    // regular socket, with the larger board-side DATA bound.
    fn from_mac(ws: &mut WebSocket<TcpStream>, session: &mut Session) -> Vec<u8> {
        let mut bytes = ws.read().unwrap().into_data().to_vec();
        let nonce = Session::nonce(*b"MAC1", &mut session.receive).unwrap();
        let frame = session.key.open_in_place(nonce, aead::Aad::empty(), &mut bytes).unwrap();
        assert!(valid_outgoing(frame));
        frame.to_owned()
    }

    fn exchange(case: Case) -> Outcome<()> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let profile = Profile { ssid: "Demo".into(), key: [0xab; 32], ip: addr.ip(), id: "demo".into() };
        let key = profile.key;
        let image: Vec<_> = (0..CHUNK * 8).map(|n| (n % 251) as u8).collect();
        let expected = image.clone();
        let board = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(TIMEOUT)).unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let mac: [u8; 16] = ws.read().unwrap().into_data().as_ref().try_into().unwrap();
            let mut session = Session::derive(&key, &mac, &[7; 16]).unwrap();
            ws.send(Message::binary(vec![7; 16])).unwrap();
            assert_eq!(from_mac(&mut ws, &mut session), br#"{"hello":1}"#);
            ws.send(session.seal(br#"{"ready":1}"#, *b"BRD1").unwrap()).unwrap();
            assert_eq!(from_mac(&mut ws, &mut session), BEAT);
            let mut beat = serde_json::to_value(flash()).unwrap();
            beat["beat"] = 1.into();
            beat["ver"] = "mini-2.9.8".into();
            beat["rssi"] = (-50).into();
            ws.send(session.seal(&serde_json::to_vec(&beat).unwrap(), *b"BRD1").unwrap()).unwrap();
            let begin = from_mac(&mut ws, &mut session);
            assert_eq!(&begin[..2], &[TAG, 1]);
            assert_eq!(&begin[2..6], &(expected.len() as u32).to_le_bytes());
            assert_eq!(&begin[6..38], ring::digest::digest(&ring::digest::SHA256, &expected).as_ref());
            assert_eq!(&begin[38..], flash().env.as_bytes());
            if case == Case::Cancel {
                assert_eq!(from_mac(&mut ws, &mut session), [TAG, 4]);
                return;
            }
            if matches!(case, Case::Tapped | Case::NotTapped) {
                ws.send(session.seal(br#"{"ota":[134,30]}"#, *b"BRD1").unwrap()).unwrap();
                for _ in 0..2 {
                    assert_eq!(from_mac(&mut ws, &mut session), BEAT);
                    // No second beat while one is unanswered.
                    if case == Case::NotTapped {
                        ws.get_mut().set_read_timeout(Some(HEARTBEAT + Duration::from_millis(300))).unwrap();
                        assert!(ws.read().is_err());
                        ws.get_mut().set_read_timeout(Some(TIMEOUT)).unwrap();
                    }
                    ws.send(session.seal(br#"{"beat":1}"#, *b"BRD1").unwrap()).unwrap();
                }
                if case == Case::NotTapped {
                    ws.send(session.seal(br#"{"ota":[133,12]}"#, *b"BRD1").unwrap()).unwrap();
                    return;
                }
            }
            ws.send(session.seal(br#"{"ota":[129,0,16,0,32,0,0]}"#, *b"BRD1").unwrap()).unwrap();
            let mut received = Vec::new();
            while received.len() < expected.len() {
                let data = from_mac(&mut ws, &mut session);
                assert_eq!(&data[..2], &[TAG, 2]);
                assert_eq!(&data[2..6], &(received.len() as u32).to_le_bytes());
                received.extend_from_slice(&data[6..]);
                if case == Case::DropHalf && received.len() == expected.len() / 2 {
                    return;
                }
                let mut at = vec![130];
                at.extend_from_slice(&(received.len() as u32).to_le_bytes());
                let reply = serde_json::json!({"ota":at});
                ws.send(session.seal(&serde_json::to_vec(&reply).unwrap(), *b"BRD1").unwrap()).unwrap();
            }
            assert_eq!(received, expected);
            assert_eq!(from_mac(&mut ws, &mut session), [TAG, 3]);
            if case == Case::LostAfterEnd {
                return;
            }
            let end: &[u8] = if case == Case::RejectHash { br#"{"ota":[133,6]}"# } else { br#"{"ota":[132]}"# };
            ws.send(session.seal(end, *b"BRD1").unwrap()).unwrap();
        });
        let sock = Socket::connect_at(&profile, addr, || {}).unwrap();
        assert_eq!(sock.flash.as_ref(), Some(&flash()));
        let (queue, rx) = mpsc::sync_channel(1);
        let (tx, _events) = mpsc::sync_channel(16);
        let (result, done) = tokio::sync::oneshot::channel();
        let progress = Arc::new(Mutex::new(UpdateProgress::Starting));
        let upload = Upload {
            env: flash().env,
            image,
            progress: progress.clone(),
            cancel: Arc::new(AtomicBool::new(case == Case::Cancel)),
            result,
        };
        queue.send(Write::Update(upload)).unwrap();
        serve_socket(sock, rx, tx).unwrap();
        board.join().unwrap();
        done.blocking_recv().unwrap()
    }

    #[test]
    fn encrypted_transfer_retries_from_zero_and_propagates_failures() {
        assert!(matches!(exchange(Case::DropHalf), Err(Error::Wifi)));
        exchange(Case::Success).unwrap();
        exchange(Case::Tapped).unwrap();
        assert!(matches!(exchange(Case::NotTapped), Err(Error::Board(12))));
        assert!(matches!(exchange(Case::RejectHash), Err(Error::Board(6))));
        assert!(matches!(exchange(Case::LostAfterEnd), Err(Error::LostAfterEnd)));
        assert!(matches!(exchange(Case::Cancel), Err(Error::Cancelled)));
    }
}
