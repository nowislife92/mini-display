//! Board v2's background work for the daemon: Orca's waiting chats and
//! repos, Desk Status (GET every 10 s, the owner's changes one at a time),
//! project icons, and whether the computer is locked (the night clock). Each
//! call runs on a blocking task, so a slow CLI or server never holds up the
//! BLE loop; the daemon calls [`V2Runner::tick`] every 0.5 s and hands the
//! results to the engine.

use std::collections::HashMap;
use std::path::PathBuf;

use clawdmeter_core::desk::{self, Desk, DeskQueue, DESK_TIMEOUT};
use clawdmeter_core::engine::Engine;
use clawdmeter_core::events::{HookEvent, HookKind};
use clawdmeter_core::icon;
use clawdmeter_core::orca::{self, RepoBadge, Snapshot};
use tokio::task::JoinHandle;

/// Orca's chats are read this often (more often on hook events and wake).
const ORCA_EVERY: i64 = 15;
/// No two Orca reads closer than this.
const ORCA_MIN_GAP: i64 = 2;
/// Orca's repos (names, colours, icons) are read this often.
const REPOS_EVERY: i64 = 600;
/// Desk Status is read this often.
const DESK_EVERY: i64 = 10;
/// The lock is checked this often.
const LOCK_EVERY: i64 = 2;
/// An icon that couldn't be fetched is tried again after this long.
const ICON_RETRY: i64 = 600;
/// A tick this late means the computer slept.
const WAKE_GAP: i64 = 30;

/// Board v2's tasks.
#[derive(Default)]
pub struct V2Runner {
    orca_cli: Option<PathBuf>,
    orca_job: Option<JoinHandle<Snapshot>>,
    orca_at: i64,
    orca_nudged: bool,
    repos_job: Option<JoinHandle<Result<Vec<RepoBadge>, String>>>,
    repos_at: Option<i64>,
    /// Desk Status requests and what's shown.
    pub desk: DeskQueue,
    desk_get: Option<JoinHandle<Result<Option<Desk>, String>>>,
    desk_set: Option<JoinHandle<Result<(), String>>>,
    desk_at: i64,
    desk_failure_shown_at: Option<i64>,
    icon_jobs: HashMap<String, JoinHandle<Result<Vec<u8>, String>>>,
    icon_failed: HashMap<String, i64>,
    locked: bool,
    lock_at: i64,
    last_tick: i64,
}

impl V2Runner {
    /// Find the Orca CLI (`ORCA_CLI_COMMAND`, else Orca's app bundle).
    pub fn new(home: &std::path::Path) -> Self {
        let orca_cli = orca::find_orca(home);
        match &orca_cli {
            Some(p) => log::info!("orca CLI: {}", p.display()),
            None => log::info!("orca CLI not found: no waiting chats on the board"),
        }
        V2Runner { orca_cli, ..Default::default() }
    }

    /// A hook event: chats may have started or stopped waiting.
    pub fn on_hook(&mut self, ev: &HookEvent) {
        if matches!(
            ev.kind,
            HookKind::UserPromptSubmit | HookKind::Stop | HookKind::Notification | HookKind::PreToolUse
        ) {
            self.orca_nudged = true;
        }
    }

    /// The board pressed its Desk Status button.
    pub fn desk_cycle(&mut self) -> Desk {
        self.desk_failure_shown_at = None;
        self.desk.request_next()
    }

    /// The app's switcher.
    pub fn desk_set(&mut self, d: Desk) {
        self.desk_failure_shown_at = None;
        self.desk.request(d);
    }

    /// One pass: collect what finished, start what's due, tell the engine.
    pub async fn tick(&mut self, engine: &mut Engine, now: i64, utc_offset_secs: i64) {
        let settings = engine.settings().clone();
        let woke = self.last_tick > 0 && now - self.last_tick > WAKE_GAP;
        self.last_tick = now;
        if woke {
            log::info!("the computer woke: night clock and chats again");
            engine.resend_night();
            self.orca_nudged = true;
        }

        // ---- the lock (the night clock) ----
        if now - self.lock_at >= LOCK_EVERY {
            self.lock_at = now;
            let locked = screen_locked();
            if locked != self.locked {
                log::info!("the computer {}", if locked { "locked" } else { "unlocked" });
                if !locked {
                    self.orca_nudged = true;
                }
                self.locked = locked;
            }
            engine.set_locked(locked);
        }

        // ---- Orca ----
        if let Some(job) = self.orca_job.take_if(|j| j.is_finished()) {
            if let Ok(snapshot) = job.await {
                if snapshot == Snapshot::Failed {
                    log::debug!("orca: no answer");
                }
                engine.on_orca(snapshot, now, utc_offset_secs);
            }
        }
        engine.orca_tick(now);
        let quiet_lock = self.locked && engine.v2().tracker.all().is_empty();
        if settings.orca_chats && self.orca_job.is_none() && !quiet_lock {
            if let Some(cli) = self.orca_cli.clone() {
                let due = now - self.orca_at >= ORCA_EVERY || (self.orca_nudged && now - self.orca_at >= ORCA_MIN_GAP);
                if due {
                    self.orca_at = now;
                    self.orca_nudged = false;
                    self.orca_job = Some(tokio::task::spawn_blocking(move || orca::poll_agents(&cli)));
                }
            }
        }
        if let Some(job) = self.repos_job.take_if(|j| j.is_finished()) {
            match job.await {
                Ok(Ok(repos)) => engine.set_repos(repos),
                Ok(Err(e)) => log::debug!("orca repos: {e}"),
                Err(_) => {}
            }
        }
        if settings.orca_chats && self.repos_job.is_none() && self.repos_at.is_none_or(|t| now - t >= REPOS_EVERY) {
            if let Some(cli) = self.orca_cli.clone() {
                self.repos_at = Some(now);
                self.repos_job = Some(tokio::task::spawn_blocking(move || orca::poll_repos(&cli)));
            }
        }

        // ---- icons ----
        let done: Vec<String> =
            self.icon_jobs.iter().filter(|(_, j)| j.is_finished()).map(|(k, _)| k.clone()).collect();
        for repo in done {
            let job = self.icon_jobs.remove(&repo).expect("listed");
            match job.await {
                Ok(Ok(bytes)) => {
                    log::info!("icon for {repo}: {} bytes", bytes.len());
                    engine.set_board_icon(&repo, bytes);
                }
                Ok(Err(e)) => {
                    log::info!("icon for {repo}: {e} (initials instead)");
                    self.icon_failed.insert(repo, now);
                }
                Err(_) => {}
            }
        }
        for (repo, src) in engine.v2().icons_to_fetch() {
            if self.icon_jobs.contains_key(&repo) || self.icon_failed.get(&repo).is_some_and(|t| now - t < ICON_RETRY) {
                continue;
            }
            let job = tokio::task::spawn_blocking(move || {
                let bytes = icon::fetch(&src, std::time::Duration::from_secs(5))?;
                crate::board_icon::icon_from_bytes(&bytes)
            });
            self.icon_jobs.insert(repo, job);
        }

        // ---- Desk Status ----
        if let Some(job) = self.desk_set.take_if(|j| j.is_finished()) {
            let ok = matches!(job.await, Ok(Ok(())));
            if !ok {
                log::warn!("desk status: the change didn't go through");
            }
            self.desk.finished(ok);
            // Confirm with a GET soon.
            self.desk_at = now - DESK_EVERY + 1;
        }
        if let Some(job) = self.desk_get.take_if(|j| j.is_finished()) {
            if let Ok(answer) = job.await {
                self.desk.polled(answer);
            }
        }
        if settings.desk_status {
            let url = settings.desk_url.clone();
            if self.desk_set.is_none() && self.desk_get.is_none() {
                if let Some(d) = self.desk.take() {
                    log::info!("desk status: asking for {}", d.word());
                    let u = url.clone();
                    self.desk_set = Some(tokio::task::spawn_blocking(move || desk::set_state(&u, d, DESK_TIMEOUT)));
                }
            }
            let due = now - self.desk_at >= DESK_EVERY;
            if due && self.desk_get.is_none() && self.desk_set.is_none() {
                self.desk_at = now;
                self.desk_get = Some(tokio::task::spawn_blocking(move || desk::get_state(&url, DESK_TIMEOUT)));
            }
        }
        // A failure is shown for a while, then the state as known again.
        if matches!(self.desk.view(), desk::DeskView::Failed(_)) {
            let shown = *self.desk_failure_shown_at.get_or_insert(now);
            if now - shown >= 10 {
                self.desk.clear_failure();
                self.desk_failure_shown_at = None;
            }
        }
        engine.set_desk(if settings.desk_status { self.desk.view() } else { desk::DeskView::Unknown });
    }
}

/// Whether the computer's screen is locked (or its display asleep): the
/// board's night clock. macOS reads the session's lock flag; elsewhere, never.
#[cfg(target_os = "macos")]
pub fn screen_locked() -> bool {
    use std::ffi::{c_char, c_void};

    type CFTypeRef = *const c_void;
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringCreateWithCString(alloc: CFTypeRef, s: *const c_char, encoding: u32) -> CFTypeRef;
        fn CFDictionaryGetValue(dict: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
        fn CFBooleanGetValue(b: CFTypeRef) -> bool;
        fn CFGetTypeID(cf: CFTypeRef) -> usize;
        fn CFBooleanGetTypeID() -> usize;
        fn CFRelease(cf: CFTypeRef);
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGSessionCopyCurrentDictionary() -> CFTypeRef;
        fn CGMainDisplayID() -> u32;
        fn CGDisplayIsAsleep(display: u32) -> u32;
    }
    const UTF8: u32 = 0x0800_0100;
    // SAFETY: plain CoreFoundation calls; every object we create or copy is
    // released, and values got from the dictionary are borrowed.
    unsafe {
        let asleep = CGDisplayIsAsleep(CGMainDisplayID()) != 0;
        let dict = CGSessionCopyCurrentDictionary();
        if dict.is_null() {
            return asleep;
        }
        let key = CFStringCreateWithCString(std::ptr::null(), c"CGSSessionScreenIsLocked".as_ptr(), UTF8);
        let value = if key.is_null() { std::ptr::null() } else { CFDictionaryGetValue(dict, key) };
        let locked = !value.is_null() && CFGetTypeID(value) == CFBooleanGetTypeID() && CFBooleanGetValue(value);
        if !key.is_null() {
            CFRelease(key);
        }
        CFRelease(dict);
        locked || asleep
    }
}

/// Elsewhere the night clock follows only the board's own toggle.
#[cfg(not(target_os = "macos"))]
pub fn screen_locked() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hook_events_nudge_orca() {
        let mut r = V2Runner::default();
        let ev = |k: &str| HookEvent { ts: 0, kind: HookKind::parse(k), session: String::new(), account: None };
        r.on_hook(&ev("PostToolUse"));
        assert!(!r.orca_nudged);
        r.on_hook(&ev("Stop"));
        assert!(r.orca_nudged);
    }

    #[test]
    fn desk_cycle_from_unknown_is_here() {
        let mut r = V2Runner::default();
        assert_eq!(r.desk_cycle(), Desk::Here);
        assert_eq!(r.desk.view(), desk::DeskView::Pending(Desk::Here));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn lock_check_answers() {
        // Unlocked while tests run; this only proves the call works.
        let _ = screen_locked();
    }
}
