//! Restart Mini Display when its main thread stops.
//!
//! macOS can block a status item update for good. The daemon thread keeps
//! the board going, but no click or quit gets through. Only another thread
//! can notice, and only a new process recovers.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::time::Duration;

use mini_display_core::autostart::LAUNCH_AGENT_LABEL;
use tokio::sync::watch;

use crate::daemon::{FirmwareUpdate, Status};

const CHECK: Duration = Duration::from_secs(5);
/// Two minutes without a turn; one is due every second. A busy Mac can hold
/// the main thread for several seconds at a time.
const LIMIT: u32 = 24;

/// Counts checks rather than time, so sleep or a suspended process adds at
/// most one.
#[derive(Default)]
struct Stall {
    turns: u64,
    missed: u32,
}

impl Stall {
    /// Has the main thread been stuck for the whole limit? Never before its
    /// first turn.
    fn check(&mut self, turns: u64) -> bool {
        if turns == 0 || turns != self.turns {
            *self = Self { turns, missed: 0 };
            return false;
        }
        self.missed = self.missed.saturating_add(1);
        self.missed >= LIMIT
    }
}

unsafe extern "C" {
    /// Skips `atexit` hooks, which may wait for the stuck main thread.
    fn _exit(status: i32) -> !;
}

pub(super) fn start(status: watch::Receiver<Status>) {
    let spawned = std::thread::Builder::new().name("mini-display-watchdog".into()).spawn(move || {
        let mut stall = Stall::default();
        loop {
            std::thread::sleep(CHECK);
            if !stall.check(super::event_loop::turns()) {
                continue;
            }
            // The daemon finishes a board update without the main thread.
            if status.borrow().firmware_update.as_ref().is_some_and(FirmwareUpdate::running) {
                continue;
            }
            if super::QUIT.load(Ordering::SeqCst) {
                log::error!("The menu bar stopped responding while quitting. Closing.");
                unsafe { _exit(0) };
            }
            log::error!("The menu bar stopped responding. Restarting Mini Display.");
            // launchd restarts its own job after a failed exit.
            if std::env::var("XPC_SERVICE_NAME").as_deref() != Ok(LAUNCH_AGENT_LABEL) {
                let started = std::env::current_exe().and_then(|exe| {
                    let mut c = successor(std::process::id(), &exe, Path::new("/usr/bin/open"));
                    c.spawn()
                });
                if let Err(e) = started {
                    log::error!("Could not restart Mini Display: {e}");
                    continue;
                }
            }
            unsafe { _exit(75) };
        }
    });
    if let Err(e) = spawned {
        log::warn!("No watchdog: {e}");
    }
}

/// The app bundle around `exe`.
fn bundle(exe: &Path) -> Option<PathBuf> {
    exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_owned)
}

/// Waits for `pid` to end, which frees its locks, then starts the app again
/// in the background. `-n`: the window is a process of the same bundle, and
/// `open` would only bring that one forward.
fn successor(pid: u32, exe: &Path, open: &Path) -> Command {
    let mut c = Command::new("/bin/sh");
    c.arg("-c").arg("pid=$1; shift; while kill -0 \"$pid\" 2>/dev/null; do sleep 0.2; done; exec \"$@\"").arg("sh");
    c.arg(pid.to_string());
    match bundle(exe) {
        Some(app) => c.arg(open).args(["-n", "-g"]).arg(app),
        None => c.arg(exe),
    };
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Outlive this process's group.
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_long_unbroken_stall_counts() {
        let mut s = Stall::default();
        assert!((0..LIMIT * 2).all(|_| !s.check(0)), "still starting");
        assert!(!s.check(1));
        assert!((1..LIMIT).all(|_| !s.check(1)));
        // One turn, however late, starts it over.
        assert!(!s.check(2));
        assert!((1..LIMIT).all(|_| !s.check(2)));
        assert!(s.check(2));
        // It stays due while a board update holds the restart back.
        assert!(s.check(2));
        assert!(!s.check(3));
    }

    #[test]
    fn the_successor_waits_for_the_old_process_and_opens_the_bundle() {
        let dir = std::env::temp_dir().join(format!("mini-watchdog-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (open, out) = (dir.join("open"), dir.join("out"));
        std::fs::write(&open, format!("#!/bin/sh\nprintf '%s|' \"$@\" > '{}'\n", out.display())).unwrap();
        std::fs::set_permissions(&open, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let mut old = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        let exe = Path::new("/Applications/Mini Display.app/Contents/MacOS/mini-display");
        let mut next = successor(old.id(), exe, &open).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert!(!out.exists(), "started before the old one ended");
        old.kill().unwrap();
        old.wait().unwrap();
        assert!(next.wait().unwrap().success());
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "-n|-g|/Applications/Mini Display.app|");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_build_outside_a_bundle_runs_itself() {
        assert_eq!(bundle(Path::new("/work/target/debug/mini-display")), None);
    }
}
