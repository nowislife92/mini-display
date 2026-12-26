//! Explicit board updates through the tray's existing owner session.
//! The window passes only bundled image identifiers. The developer command
//! stages a checked application partition, never a path for the daemon to open.
use crate::{
    board_software::{self, Software},
    daemon::{FirmwareRequest, FirmwareUpdate},
    ipc::{self, AppCommand, StatusSnapshot},
};
use mini_display_ble::wifi::{Flash, Lan};
use mini_display_core::{unix_now, Paths};
use mini_display_flash::{device, sha256_hex};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const BOARD: &str = "waveshare_amoled_216";
const MAX_IMAGE: usize = 16 * 1024 * 1024;
fn stage(paths: &Paths, id: u64) -> PathBuf {
    paths.state_dir.join(format!("wifi-update-{id}.bin"))
}
fn partition<'a>(bytes: &'a [u8], version: &str) -> Result<&'a [u8], String> {
    if !board_software::valid_version(version) || bytes.len() > MAX_IMAGE || bytes.first() != Some(&0xe9) {
        return Err("Expected a Mini Display image and a version like mini-2.9.8.".into());
    }
    let app = device::app_image(bytes).unwrap_or(bytes);
    for marker in [version, BOARD] {
        let needle = format!("{marker}\0");
        if !app.windows(needle.len()).any(|w| w == needle.as_bytes()) {
            return Err("The image does not match the board or requested Mini Display version.".into());
        }
    }
    Ok(app)
}
fn read_image(path: &Path) -> Result<Vec<u8>, String> {
    let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > MAX_IMAGE as u64 {
        return Err("Invalid firmware file.".into());
    }
    fs::read(path).map_err(|e| e.to_string())
}

fn request(paths: &Paths, snap: &StatusSnapshot, version: &str, app: &[u8], developer: bool) -> Result<u64, String> {
    let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    if !snap.using_lan
        || snap.firmware_update.as_ref().is_some_and(|u| u.running())
        || !(0..=ipc::STATUS_ALIVE_SECS).contains(&(unix_now() - snap.updated_at))
    {
        return Err("Connect the board over Wi-Fi and wait for any current update to finish.".into());
    }
    let board = snap.board_id.clone().filter(|id| ipc::valid_board_id(id)).ok_or("Pair the board first.")?;
    snap.connections
        .flash
        .as_ref()
        .ok_or("Install the first update over USB.")?
        .check(BOARD, app.len())
        .map_err(|e| e.to_string())?;
    let req = FirmwareRequest {
        id,
        version: version.into(),
        env: BOARD.into(),
        sha256: sha256_hex(app),
        wifi_board: Some(board),
        developer,
    };
    if developer {
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(stage(paths, id))
            .map_err(|e| e.to_string())?;
        if let Err(e) = file.write_all(app) {
            let _ = fs::remove_file(stage(paths, id));
            return Err(e.to_string());
        }
    }
    if let Err(e) =
        ipc::save_firmware_request(paths, &req).and_then(|()| ipc::send_command(paths, &AppCommand::FirmwareUpdate))
    {
        if developer {
            let _ = fs::remove_file(stage(paths, id));
        }
        return Err(e.to_string());
    }
    Ok(id)
}
pub(crate) fn bundled(paths: &Paths, snap: &StatusSnapshot, fw: &Software) -> Result<u64, String> {
    if snap.update_available() != Some(fw.version()) {
        return Err("Check the board version again.".into());
    }
    request(paths, snap, fw.version(), fw.application(), false)
}

/// Send a local test build, with the same power, owner and rollback checks.
pub fn command(paths: &Paths, args: &[String]) -> Result<(), String> {
    let [_, file, version] = args else {
        return Err("Usage: wifi-update IMAGE.bin mini-X.Y.Z".into());
    };
    let data = read_image(Path::new(file))?;
    let snap = ipc::read_status(paths).ok_or("Start Mini Display first.")?;
    let id = request(paths, &snap, version, partition(&data, version)?, true)?;
    let started = Instant::now();
    let mut last = String::new();
    let result = loop {
        if started.elapsed() > Duration::from_secs(420) {
            break Err("No final result. Check Board before retrying.".into());
        }
        if let Some(u) = ipc::read_status(paths).and_then(|s| s.firmware_update).filter(|u| u.id == id) {
            let status = format!("{} {}%", u.state, (100. * u.fraction()) as u32);
            if status != last {
                println!("{status}");
                last = status;
            }
            match u.state.as_str() {
                "done" => break Ok(()),
                "failed" => break Err(u.error.unwrap_or("Update failed.".into())),
                _ => (),
            }
        }
        std::thread::sleep(Duration::from_millis(400));
    };
    let _ = fs::remove_file(stage(paths, id));
    result
}
pub(crate) fn resolve(paths: &Paths, req: &FirmwareRequest, lan: &Lan) -> Result<Vec<u8>, String> {
    if req.env != BOARD
        || req.wifi_board.is_none()
        || req.wifi_board.as_deref() != lan.active_id()
        || !(0..=30).contains(&(unix_now() - (req.id / 1000) as i64))
    {
        return Err("The Wi-Fi connection or request changed. Confirm the update again.".into());
    }
    if !req.developer {
        let image = board_software::bundled()
            .and_then(|fw| fw.for_request(&req.env, &req.version, &req.sha256))
            .ok_or("The update does not match this app.")?;
        if !lan.version().is_some_and(|v| ipc::board_offer(&req.version, &v)) {
            return Err("This board already has the current version.".into());
        }
        return Ok(image.to_vec());
    }
    let file = stage(paths, req.id);
    let bytes = read_image(&file)?;
    let _ = fs::remove_file(file);
    if sha256_hex(&bytes) != req.sha256 || partition(&bytes, &req.version)?.len() != bytes.len() {
        return Err("The image changed after it was selected.".into());
    }
    Ok(bytes)
}

// A clean quit deliberately removes app-status.json. Keep only what is
// needed to observe the reboot. Never replay the transfer on relaunch.
#[derive(serde::Serialize, serde::Deserialize)]
struct Reboot {
    id: u64,
    previous: u32,
    since: i64,
    reinstall: bool,
}

/// Span verification as well as transfer. A transient reconnect to the
/// original slot before the board resets is never successful.
pub(crate) struct Trial {
    _usb: ipc::ProcessLock,
    marker: PathBuf,
    refreshed: Instant,
    // A relaunched tray did not observe the entire trial. Give discovery
    // its own deadline, independent of the time the tray was closed.
    resumed_at: Option<i64>,
    pub previous: u32,
    pub saw_pending: bool,
    pub ack: bool,
}
impl Trial {
    pub fn begin(root: &Path, previous: u32) -> Result<Self, String> {
        let usb = crate::usb_install::lease(root).map_err(|_| "USB is busy. Try again in a moment.")?;
        let marker = root.join("wifi-update-active");
        fs::File::create_new(&marker).map_err(|e| e.to_string())?;
        Ok(Self {
            _usb: usb,
            marker,
            refreshed: Instant::now(),
            resumed_at: None,
            previous,
            saw_pending: false,
            ack: false,
        })
    }
    pub fn restarting(&self, id: u64, since: i64, reinstall: bool) {
        // Atomic replacement keeps the USB exclusion marker in place even
        // if the process exits during the write.
        let record = Reboot { id, previous: self.previous, since, reinstall };
        if let Err(e) = ipc::write_json(self.marker.clone(), &record) {
            log::warn!("Could not save Wi-Fi restart progress: {e}");
        }
    }

    pub fn resume(paths: &Paths, board: Option<&str>, now: i64) -> Option<(Self, FirmwareUpdate, u64)> {
        let root = &paths.state_dir;
        let marker = root.join("wifi-update-active");
        if !marker.exists() {
            return None;
        }
        let usb = crate::usb_install::lock_port(root).ok()?;
        let record: Reboot = serde_json::from_slice(&fs::read(&marker).ok()?).ok()?;
        let req = ipc::load_firmware_request(paths)?;
        if record.id != req.id || board.is_none() || board != req.wifi_board.as_deref() {
            return None;
        }
        let guard = Self {
            _usb: usb,
            marker,
            refreshed: Instant::now(),
            resumed_at: Some(now),
            previous: record.previous,
            saw_pending: false,
            ack: false,
        };
        let job = FirmwareUpdate::Restarting {
            version: req.version,
            since: record.since.min(now),
            reinstall: record.reinstall,
        };
        Some((guard, job, record.id))
    }

    pub fn refresh(&mut self) {
        if self.refreshed.elapsed() >= Duration::from_secs(20) {
            if let Err(e) =
                fs::File::options().write(true).open(&self.marker).and_then(|f| f.set_modified(SystemTime::now()))
            {
                log::warn!("Wi-Fi update: could not renew USB guard: {e}");
            }
            self.refreshed = Instant::now();
        }
    }
    pub fn finish(self) {
        let _ = fs::remove_file(self.marker);
    }

    /// The new software runs on trial and hasn't had its usage frame yet.
    pub fn awaits_receipt(&self, state: Option<&Flash>) -> bool {
        !self.ack && state.is_some_and(|f| f.pending && f.running != self.previous)
    }

    pub fn check(
        &mut self,
        state: Option<&Flash>,
        reported: Option<&str>,
        update: &FirmwareUpdate,
        now: i64,
    ) -> Option<FirmwareUpdate> {
        let FirmwareUpdate::Restarting { version, since, reinstall } = update else { return None };
        let failed =
            |error: &str| Some(FirmwareUpdate::Failed { version: version.clone(), at: now, error: error.into() });
        if now - self.resumed_at.unwrap_or(*since) >= 135 {
            return failed("The board did not confirm the update over Wi-Fi. Check its connection before retrying.");
        }
        let f = state?;
        if f.running == self.previous || reported? != version {
            return if now - *since >= 20 {
                failed("The board returned to its previous software. Try again.")
            } else {
                None
            };
        }
        self.saw_pending |= f.pending;
        // A kept image can already be confirmed before the tray restarts.
        // Continuous observation still requires pending and an owner receipt.
        if f.pending || (self.resumed_at.is_none() && !self.ack) {
            return None;
        }
        if self.resumed_at.is_none() && !self.saw_pending {
            return failed("The new software started without a rollback check. Check the board’s bootloader.");
        }
        Some(FirmwareUpdate::Done { version: version.clone(), at: now, reinstall: *reinstall })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn developer_images_match_the_requested_mini_version_and_board() {
        let app = b"\xe9mini-2.9.8\0waveshare_amoled_216\0";
        assert_eq!(partition(app, "mini-2.9.8").unwrap(), app);
        for invalid in ["2.9.8", "v2.9.8", "mini-", "mini-2.9.7", "mini-2.9.8\0"] {
            assert!(partition(app, invalid).is_err());
        }
        assert!(partition(b"\xe9mini-2.9.8\0wrong_board\0", "mini-2.9.8").is_err());
    }

    #[test]
    fn relaunch_resumes_the_same_trial_without_replaying_it_or_opening_usb() {
        let root = std::env::temp_dir().join(format!("mini-relaunch-{}", std::process::id()));
        let paths = Paths::under(&root);
        let board = "00:11:22:33:44:55";
        let request = FirmwareRequest {
            id: 17,
            wifi_board: Some(board.into()),
            developer: true,
            env: BOARD.into(),
            version: "mini-2.9.9".into(),
            sha256: "0".repeat(64),
        };
        ipc::save_firmware_request(&paths, &request).unwrap();
        let guard = Trial::begin(&paths.state_dir, 65536).unwrap();
        guard.restarting(17, 100, false);
        assert!(Trial::resume(&paths, Some(board), 700).is_none());
        drop(guard);
        assert!(Trial::resume(&paths, Some("00:11:22:33:44:56"), 700).is_none());
        assert!(crate::usb_install::lease(&paths.state_dir).is_err());
        let (mut guard, job, id) = Trial::resume(&paths, Some(board), 700).unwrap();
        assert_eq!(id, 17);
        assert!(crate::usb_install::lease(&paths.state_dir).is_err());
        let old = Flash { env: BOARD.into(), running: 65536, slot: 3342336, pending: false, battery: 85, vbus: true };
        // The old tray quit ten minutes ago. Give a fresh 135 seconds for discovery.
        assert!(guard.check(None, None, &job, 700).is_none());
        assert!(guard.check(None, None, &job, 834).is_none());
        assert!(matches!(guard.check(None, None, &job, 835), Some(FirmwareUpdate::Failed { .. })));
        // Rollback on a fresh relaunch, even when the version string is identical.
        drop(guard);
        let (mut guard, job, _) = Trial::resume(&paths, Some(board), 700).unwrap();
        assert!(matches!(guard.check(Some(&old), Some("mini-2.9.9"), &job, 702),
            Some(FirmwareUpdate::Failed { error, .. }) if error.contains("previous software")));
        drop(guard);
        let kept = Flash { running: 3407872, ..old.clone() };
        let (mut guard, job, _) = Trial::resume(&paths, Some(board), 700).unwrap();
        assert!(matches!(guard.check(Some(&kept), Some("mini-2.9.8"), &job, 702),
            Some(FirmwareUpdate::Failed { error, .. }) if error.contains("previous software")));
        drop(guard);
        // Already kept when we reconnect. No pending frame or ack in this process.
        let (mut guard, job, _) = Trial::resume(&paths, Some(board), 700).unwrap();
        assert!(guard.check(None, None, &job, 700).is_none());
        assert!(matches!(guard.check(Some(&kept), Some("mini-2.9.9"), &job, 702), Some(FirmwareUpdate::Done { .. })));
        drop(guard);
        let (mut guard, job, _) = Trial::resume(&paths, Some(board), 105).unwrap();
        let pending = Flash { pending: true, ..kept.clone() };
        assert!(guard.awaits_receipt(Some(&pending)));
        for other in [None, Some(&old), Some(&kept)] {
            assert!(!guard.awaits_receipt(other), "still sending, back on the old software, or kept");
        }
        assert!(guard.check(Some(&pending), Some("mini-2.9.9"), &job, 106).is_none());
        assert!(matches!(guard.check(Some(&kept), Some("mini-2.9.9"), &job, 108), Some(FirmwareUpdate::Done { .. })));
        guard.finish();
        assert!(crate::usb_install::lease(&paths.state_dir).is_ok());
        assert!(Trial::resume(&paths, Some(board), 700).is_none());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn usb_stays_locked_through_trial_and_same_version_rollback_is_not_success() {
        let root = std::env::temp_dir().join(format!("mini-test-trial-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let make_trial = || Trial::begin(&root, 65536).unwrap();
        let interrupted = make_trial();
        drop(interrupted);
        assert!(crate::usb_install::lease(&root).is_err(), "relaunch after END must not open a cable");
        fs::remove_file(root.join("wifi-update-active")).unwrap();
        let mut guard = make_trial();
        let v = "mini-2.9.8";
        let job = FirmwareUpdate::Restarting { version: v.into(), since: 1, reinstall: true };
        let mut state =
            Flash { env: BOARD.into(), running: 65536, slot: 3342336, pending: false, battery: 70, vbus: false };
        assert!(guard.check(Some(&state), Some(v), &job, 3).is_none());
        assert!(crate::usb_install::lease(&root).is_err());
        assert!(matches!(guard.check(Some(&state), Some(v), &job, 22), Some(FirmwareUpdate::Failed { .. })));
        assert!(matches!(guard.check(None, None, &job, 140), Some(FirmwareUpdate::Failed { .. })));
        guard.finish();
        let mut guard = make_trial();
        state.running = 3407872;
        state.pending = true;
        assert!(guard.check(Some(&state), Some(v), &job, 10).is_none());
        state.pending = false;
        assert!(guard.check(Some(&state), Some(v), &job, 11).is_none());
        guard.ack = true;
        assert!(matches!(guard.check(Some(&state), Some(v), &job, 12), Some(FirmwareUpdate::Done { .. })));
        guard.finish();
        let mut unsupported = make_trial();
        unsupported.ack = true;
        assert!(matches!(unsupported.check(Some(&state), Some(v), &job, 12), Some(FirmwareUpdate::Failed { .. })));
        unsupported.finish();
        fs::remove_dir_all(&root).unwrap();
    }
}
