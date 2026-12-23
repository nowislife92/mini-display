//! A tiny stderr logger (`[HH:MM:SS] message`), so the
//! binary doesn't carry env_logger's regex engine. Level from `MINI_DISPLAY_LOG`
//! (`error|warn|info|debug|trace`, default `info`).

use log::{Level, LevelFilter, Log, Metadata, Record};
use std::sync::atomic::{AtomicBool, Ordering};

// btleplug 0.13.5 drains the CoreBluetooth disconnect future with Err when
// cancelling an unanswered connect. disconnect() still returns Ok. Keep the
// cancellation (otherwise a stale connect can linger) and report it once.
static DISCONNECT_REPORTED: AtomicBool = AtomicBool::new(false);

pub(crate) fn bluetooth_connected() {
    DISCONNECT_REPORTED.store(false, Ordering::Relaxed);
}

fn cancelled_connect(r: &Record) -> bool {
    r.target() == "btleplug::corebluetooth::peripheral" && r.args().as_str() == Some("Shouldn't get anything but Ok!")
}

struct Stderr {
    level: LevelFilter,
    file: Option<std::sync::Mutex<std::fs::File>>,
}

impl Log for Stderr {
    fn enabled(&self, m: &Metadata) -> bool {
        m.level() <= self.level && (m.target().starts_with("mini_display") || m.level() <= Level::Warn)
    }

    fn log(&self, r: &Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let cancelled = cancelled_connect(r);
        if cancelled && DISCONNECT_REPORTED.swap(true, Ordering::Relaxed) {
            return;
        }
        let t = chrono::Local::now().format("%H:%M:%S");
        let lvl = match r.level() {
            Level::Error => "error: ",
            Level::Warn => "warning: ",
            _ => "",
        };
        let line = if cancelled {
            format!("[{t}] Bluetooth: CoreBluetooth ended the pending connection")
        } else {
            format!("[{t}] {lvl}{}", r.args())
        };
        eprintln!("{line}");
        if let Some(f) = &self.file {
            if let Ok(mut f) = f.lock() {
                use std::io::Write as _;
                let _ = writeln!(f, "{line}");
            }
        }
    }

    fn flush(&self) {}
}

/// Install the logger once (stderr only).
pub fn init() {
    install(None);
}

/// Log to stderr and to `path` as well (the tray app has no terminal). The
/// previous log is kept as `<path>.1`.
pub fn init_with_file(path: &std::path::Path) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::rename(path, path.with_extension("log.1"));
    install(std::fs::File::create(path).ok());
}

fn install(file: Option<std::fs::File>) {
    let level = match std::env::var("MINI_DISPLAY_LOG").unwrap_or_default().to_ascii_lowercase().as_str() {
        "error" => LevelFilter::Error,
        "warn" => LevelFilter::Warn,
        "debug" => LevelFilter::Debug,
        "trace" => LevelFilter::Trace,
        "off" => LevelFilter::Off,
        _ => LevelFilter::Info,
    };
    let logger: &'static Stderr = Box::leak(Box::new(Stderr { level, file: file.map(std::sync::Mutex::new) }));
    if log::set_logger(logger).is_ok() {
        log::set_max_level(level);
    }
}

#[test]
fn only_the_known_corebluetooth_disconnect_is_coalesced_until_reconnection() {
    let path = std::env::temp_dir().join(format!("mini-disconnect-{}.log", std::process::id()));
    let logger = Stderr {
        level: LevelFilter::Info,
        file: Some(std::sync::Mutex::new(std::fs::File::create_new(&path).unwrap())),
    };
    let cancellation = Record::builder()
        .level(Level::Error)
        .target("btleplug::corebluetooth::peripheral")
        .args(format_args!("Shouldn't get anything but Ok!"))
        .build();
    bluetooth_connected();
    logger.log(&cancellation);
    logger.log(&cancellation);
    logger.log(&cancellation.to_builder().target("another::peripheral").build());
    logger.log(&cancellation.to_builder().args(format_args!("different error")).build());
    bluetooth_connected();
    logger.log(&cancellation);
    bluetooth_connected();
    drop(logger);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(text.matches("ended the pending connection").count(), 2);
    assert_eq!(text.matches("error: Shouldn't get anything but Ok!").count(), 1);
    assert!(text.contains("error: different error"));
}
