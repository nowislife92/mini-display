//! Run the blocking ROM protocol in a disposable child. A timed-out writer
//! must be stopped and reaped before releasing the port or resetting the S3.
use crate::{
    board_software::{self, Software},
    ipc::ProcessLock,
};
use mini_display_flash::device::{self, DeviceError, FlashProgress};
use std::fs::File;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

/// Coordinate the daemon and the window across processes. The lock is
/// released by the kernel if the installer dies.
pub(crate) fn lease(root: &std::path::Path) -> std::io::Result<ProcessLock> {
    let f = lock_port(root)?;
    // A tray relaunch releases flock, but must not reset a trial image.
    // The bounded marker exists only for Wi-Fi installs. It also covers
    // the narrow interval between sending END and receiving DONE.
    let marker = root.join("wifi-update-active");
    if let Ok(stamp) = marker.metadata().and_then(|m| m.modified()) {
        if stamp.elapsed().unwrap_or_default() < Duration::from_secs(180) {
            return Err(std::io::Error::new(std::io::ErrorKind::WouldBlock, "Wi-Fi update in progress"));
        }
        std::fs::remove_file(marker)?;
    }
    Ok(f)
}

/// Only the Wi-Fi verifier may reclaim the lock across an app restart.
/// Every caller that opens a USB device must use lease() above.
pub(crate) fn lock_port(root: &std::path::Path) -> std::io::Result<ProcessLock> {
    let f = File::options().create(true).truncate(false).write(true).open(root.join("usb.lock"))?;
    f.try_lock()?;
    Ok(ProcessLock(f))
}

// On the AMOLED's ESP32-S3 the USB Serial/JTAG descriptor carries the
// base eFuse MAC. The firmware's two-universal-MAC configuration assigns
// base + 1 to Bluetooth, the ID advertised by Mini Display. A port name is
// never an identity, even when it was the last working cable.
fn mac(s: &str) -> Option<u64> {
    if !crate::ipc::valid_board_id(s) {
        return None;
    }
    u64::from_str_radix(&s.replace(':', ""), 16).ok()
}

fn choose_port(ports: Vec<device::EspPort>, expected: Option<&str>) -> Option<device::EspPort> {
    if expected.is_none() && ports.len() != 1 {
        return None;
    }
    let mut matches = ports.into_iter().filter(|p| {
        let Some(base) = p.serial_number.as_deref().and_then(mac) else { return false };
        expected.is_none_or(|id| mac(id) == Some(base + 1))
    });
    let one = matches.next()?;
    matches.next().is_none().then_some(one)
}

/// Resolve using USB metadata only. An unpaired board must be the sole candidate.
pub fn selected_port(expected: Option<&str>) -> Option<device::EspPort> {
    choose_port(device::list_ports(), expected)
}

pub(crate) fn verify_port(path: &str, expected: &str) -> Result<device::EspPort, DeviceError> {
    selected_port(Some(expected)).filter(|p| p.path == path).ok_or(DeviceError::Disconnected)
}

fn target_matches(info: &serde_json::Value, expected: &str, serial: Option<&str>, attached: Option<&str>) -> bool {
    crate::ipc::valid_board_id(expected)
        && info["id"] == expected
        && info["env"] == "waveshare_amoled_216"
        && info["ver"].as_str().is_some_and(|v| v.starts_with("mini-"))
        && serial == attached
}

/// Private subprocess entry point. Only the embedded, version-checked image
/// can be written, and only through an explicit request from the parent.
pub fn worker(port: &str) -> i32 {
    let Some(b) = board_software::bundled() else { return 2 };
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line).is_err() {
        return 2;
    }
    let Ok((digest, expected, serial)) = serde_json::from_str::<(String, String, Option<String>)>(&line) else {
        return 2;
    };
    if digest != b.sha256() || serial.is_none() || verify_port(port, &expected).is_err() {
        return 2;
    }
    if device::check_free(port).is_err() {
        println!("busy");
        return 1;
    }
    let info = device::query_json(port, "info", "id", Duration::from_millis(1100));
    let attached = verify_port(port, &expected).ok();
    if !matches!((info,attached), (Ok(Some(ref reply)),Some(ref p))
        if target_matches(reply, &expected, serial.as_deref(), p.serial_number.as_deref()))
    {
        println!("error Couldn’t confirm this is your Mini Display. Check the USB cable and try again.");
        return 1;
    }
    if device::check_free(port).is_err() {
        println!("busy");
        return 1;
    }
    println!("boot");
    let r = device::flash_and_confirm(port, b.merged(), |p| match p {
        FlashProgress::Start { total } => println!("start {total}"),
        FlashProgress::Write { done } => println!("write {done}"),
        FlashProgress::Verify => println!("verify"),
        FlashProgress::Done => println!("restart"),
    });
    match r {
        Ok(info) if info.ver == b.version() => {
            println!("ok");
            0
        }
        Ok(_) => {
            println!("error The board reported a different software version.");
            1
        }
        Err(DeviceError::Busy { .. }) => {
            println!("busy");
            1
        }
        Err(e) => {
            println!("error {e}");
            1
        }
    }
}

fn supervise(
    child: &mut std::process::Child,
    progress: &mut dyn FnMut(FlashProgress),
    entered: &mut bool,
    boot: Duration,
    port: &str,
) -> Result<(), DeviceError> {
    let out = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut step = "checking the board";
    let mut end = Instant::now() + boot;
    let absolute = Instant::now() + Duration::from_secs(240);
    loop {
        let left = end.min(absolute).saturating_duration_since(Instant::now());
        let line = rx.recv_timeout(left).map_err(|e| {
            DeviceError::Flash(match e {
                mpsc::RecvTimeoutError::Timeout => format!("Timed out while {step}. Try again."),
                _ => "The installer stopped unexpectedly. Try again.".into(),
            })
        })?;
        let (tag, val) = line.split_once(' ').unwrap_or((&line, ""));
        let n = || val.parse::<usize>().unwrap_or_default();
        let (msg, next, secs) = match tag {
            "boot" => {
                *entered = true;
                step = "starting the bootloader";
                end = Instant::now() + boot;
                continue;
            }
            "start" => (FlashProgress::Start { total: n() }, "writing board software", 40),
            "write" => (FlashProgress::Write { done: n() }, "writing board software", 40),
            "verify" => (FlashProgress::Verify, "verifying board software", 30),
            "restart" => (FlashProgress::Done, "restarting the board", 27),
            "busy" => return Err(DeviceError::Busy { port: port.to_owned() }),
            "ok" => return Ok(()),
            "error" => return Err(DeviceError::Flash(val.into())),
            _ => continue,
        };
        progress(msg);
        step = next;
        end = Instant::now() + Duration::from_secs(secs);
    }
}

pub(crate) fn install(
    port: &str,
    bundle: &Software,
    expected: &str,
    progress: &mut dyn FnMut(FlashProgress),
) -> Result<(), DeviceError> {
    let paths = mini_display_core::Paths::for_user();
    let until = Instant::now() + Duration::from_secs(2);
    let _guard = loop {
        match lease(&paths.state_dir) {
            Ok(g) => break g,
            Err(_) if Instant::now() < until => std::thread::sleep(Duration::from_millis(60)),
            Err(_) => return Err(DeviceError::Busy { port: port.into() }),
        }
    };
    let serial = verify_port(port, expected)?.serial_number;
    device::check_free(port)?;
    let io = |e: std::io::Error| DeviceError::Flash(e.to_string());
    let mut child = Command::new(std::env::current_exe().map_err(io)?)
        .args(["--install-worker", port])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(io)?;
    let mut entered = false;
    let r = writeln!(child.stdin.take().unwrap(), "{}", serde_json::json!([bundle.sha256(), expected, serial]))
        .map_err(io)
        .and_then(|_| supervise(&mut child, progress, &mut entered, Duration::from_secs(20), port));
    let _ = child.kill();
    let _ = child.wait();
    if let Err(ref error) = r {
        if !entered || matches!(error, DeviceError::Busy { .. }) {
            return r;
        }
        for _ in 0..5 {
            if let Some(p) = selected_port(Some(expected)) {
                if device::recover(&p.path).is_ok() {
                    return r;
                }
            }
            std::thread::sleep(Duration::from_millis(220));
        }
        return Err(DeviceError::Flash(format!(
            "{} Unplug the USB cable and reconnect it to restart the board.",
            error
        )));
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_selects_the_paired_usb_serial_before_any_open() {
        let paired = Some("02:00:00:00:ab:11");
        let port = |path: &str, sn: Option<&str>| device::EspPort {
            path: path.to_string(),
            vid: 0x303a,
            pid: 0x1001,
            serial_number: sn.map(str::to_owned),
        };
        let other = || port("/first", Some("02:00:00:00:ab:20"));
        let ours = |path| port(path, Some("02:00:00:00:AB:10"));
        assert_eq!(choose_port(vec![other(), ours("/second")], paired).unwrap().path, "/second");
        assert_eq!(choose_port(vec![ours("/new")], paired).unwrap().path, "/new");
        assert!(choose_port(vec![other()], paired).is_none());
        assert!(choose_port(vec![port("/first", None)], paired).is_none());
        assert!(choose_port(vec![port("/first", Some("invalid"))], paired).is_none());
        assert!(choose_port(vec![ours("/a"), ours("/b")], paired).is_none());
        assert!(choose_port(vec![other(), ours("/second")], None).is_none());
        assert!(choose_port(vec![ours("/only")], None).is_some());
        assert!(choose_port(vec![ours("/only")], Some("bad-id")).is_none());
    }

    #[test]
    fn silent_bootloader_is_bounded_and_worker_exit_cannot_hang() {
        for (cmd, reason) in [("exec sleep 3", "Timed out"), ("exit 1", "unexpectedly"), ("echo busy", "Another app")] {
            let mut child = Command::new("/bin/sh").args(["-c", cmd]).stdout(Stdio::piped()).spawn().unwrap();
            let err = supervise(&mut child, &mut |_| {}, &mut false, Duration::from_millis(200), "fake").unwrap_err();
            let _ = child.kill();
            let _ = child.wait();
            assert!(err.to_string().contains(reason), "{err}");
        }
    }
    #[test]
    fn installer_requires_matching_live_identity_before_entering_rom() {
        let id = "11:22:33:44:55:66";
        let mut info = serde_json::json!({"env":"waveshare_amoled_216","ver":"mini-2.9.2","id":id});
        assert!(target_matches(&info, id, Some("a"), Some("a")));
        assert!(!target_matches(&info, id, Some("a"), Some("b")));
        assert!(!target_matches(&info, "aa:bb:cc:dd:ee:ff", None, None));
        info["env"] = "other-board".into();
        assert!(!target_matches(&info, id, None, None));
        for (cmd, armed) in [("echo 'error Wrong device'", false), ("echo boot; echo 'error Flash failed'", true)] {
            let mut child = Command::new("/bin/sh").args(["-c", cmd]).stdout(Stdio::piped()).spawn().unwrap();
            let mut entered = false;
            assert!(supervise(&mut child, &mut |_| {}, &mut entered, Duration::from_secs(2), "fake").is_err());
            child.wait().unwrap();
            assert_eq!(entered, armed);
        }
    }
    #[test]
    fn busy_file_prevents_install() {
        let path = std::env::temp_dir().join(format!("mini-busy-{}", std::process::id()));
        let file = File::create(&path).unwrap();
        assert!(matches!(device::check_free(path.to_str().unwrap()), Err(DeviceError::Busy { .. })));
        drop(file);
        std::fs::remove_file(path).unwrap();
    }
}
