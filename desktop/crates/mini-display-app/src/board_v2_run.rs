//! Board v2's background work for the daemon: Orca's waiting chats and
//! repos, Desk Status (GET every 10 s, the owner's changes one at a time),
//! project icons, and whether the computer is locked (the night clock). Each
//! call runs on a blocking task, so a slow CLI or server never holds up the
//! BLE loop; the daemon calls [`V2Runner::tick`] every 0.5 s and hands the
//! results to the engine.

use std::collections::HashMap;
use std::path::PathBuf;

use mini_display_core::desk::{self, Desk, DeskQueue, DESK_TIMEOUT};
use mini_display_core::engine::Engine;
use mini_display_core::events::{HookEvent, HookKind};
use mini_display_core::icon;
use mini_display_core::orca::{self, RepoBadge, Snapshot};
use tokio::task::JoinHandle;

struct IconJob {
    src: String,
    task: JoinHandle<Result<crate::project_icon::ProjectIcon, String>>,
}

/// Orca's chats are read this often (more often on hook events and wake).
const ORCA_EVERY: i64 = 15;
/// No two Orca reads closer than this.
const ORCA_MIN_GAP: i64 = 2;
/// The account Orca launches Claude chats with is read this often.
const ACCOUNT_EVERY: i64 = 30;
/// Orca's repos (names, colours, icons) are read this often.
const REPOS_EVERY: i64 = 600;
/// Desk Status is read this often.
const DESK_EVERY: i64 = 10;
/// The lock is checked this often.
const LOCK_EVERY: i64 = 2;
/// An icon that couldn't be fetched is tried again after this long.
const ICON_RETRY: i64 = 30;
const REPO_RETRY: i64 = 15;
fn repo_refresh_due(now: i64, last: Option<i64>, failed: bool, unknown: bool) -> bool {
    let interval = if failed || unknown { REPO_RETRY } else { REPOS_EVERY };
    last.is_none_or(|t| now < t || now - t >= interval)
}
/// A tick this late means the computer slept.
const WAKE_GAP: i64 = 30;

/// A Desk Status `GET` running.
type DeskGet = JoinHandle<Result<Option<Desk>, String>>;

/// Board v2's tasks.
#[derive(Default)]
pub struct V2Runner {
    orca_cli: Option<PathBuf>,
    orca_job: Option<JoinHandle<Snapshot>>,
    orca_at: i64,
    orca_nudged: bool,
    repos_job: Option<JoinHandle<Result<Vec<RepoBadge>, String>>>,
    /// `orca account list`: the Claude account in use.
    account_job: Option<JoinHandle<Result<Option<PathBuf>, String>>>,
    account_at: Option<i64>,
    repos_at: Option<i64>,
    repos_failed: bool,
    /// Desk Status requests and what's shown.
    pub desk: DeskQueue,
    /// A `GET` and its number (`DeskQueue::begin_poll`).
    desk_get: Option<(u64, DeskGet)>,
    desk_set: Option<JoinHandle<Result<(), String>>>,
    desk_at: i64,
    /// The Desk Status server the queue's state and requests belong to
    /// (`None` while Desk Status is off). Turning it off or pointing it
    /// elsewhere forgets them, and results of calls made before are dropped.
    desk_url: Option<String>,
    desk_failure_shown_at: Option<i64>,
    icon_jobs: HashMap<String, IconJob>,
    icon_failed: HashMap<String, (String, i64)>,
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

    /// The board pressed its Desk Status button (older board firmware):
    /// the next state after the confirmed one, or nothing.
    pub fn desk_cycle(&mut self) -> Option<Desk> {
        self.desk_url.as_ref()?;
        let d = self.desk.request_next()?;
        self.desk_failure_shown_at = None;
        Some(d)
    }

    /// The app's switcher, or the board's picker (an explicit state): taken
    /// only while Desk Status is on, from a confirmed state, as a change.
    pub fn desk_set(&mut self, d: Desk) -> bool {
        if self.desk_url.is_none() || !self.desk.request_change(d) {
            return false;
        }
        self.desk_failure_shown_at = None;
        true
    }

    /// One pass: collect what finished, start what's due, tell the engine.
    pub async fn tick(&mut self, engine: &mut Engine, now: i64, utc_offset_secs: i64) {
        let settings = engine.settings().clone();
        let woke = self.last_tick > 0 && now - self.last_tick > WAKE_GAP;
        if now < self.last_tick {
            // The clock was set back. The lock above all must be read now.
            log::info!("the computer's clock went back: reading everything again");
            (self.lock_at, self.orca_at, self.desk_at) = (0, 0, 0);
            (self.repos_at, self.account_at) = (None, None);
            self.icon_failed.clear();
            engine.resend_night();
        }
        self.last_tick = now;
        if woke {
            log::info!("the computer woke: night clock and chats again");
            engine.network_changed(now);
            engine.resend_night();
            self.orca_nudged = true;
            // A read started before the sleep answers for back then: dropped,
            // and so is a Desk Status change not sent yet (chosen again, if
            // still wanted).
            self.orca_job = None;
            self.desk_get = None;
            self.desk.cancel_waiting();
        }

        // ---- the lock (the night clock) ----
        if now - self.lock_at >= LOCK_EVERY {
            self.lock_at = now;
            let locked = screen_locked();
            if locked != self.locked {
                log::info!("the computer {}", if locked { "locked" } else { "unlocked" });
                if !locked {
                    engine.network_changed(now);
                }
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
        // One Orca CLI call at a time (chats or repos).
        if (settings.orca_chats || settings.notify_chats)
            && self.orca_job.is_none()
            && self.repos_job.is_none()
            && self.account_job.is_none()
            && !quiet_lock
        {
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
            self.repos_at = Some(now);
            self.repos_failed = true;
            match job.await {
                Ok(Ok(repos)) => {
                    self.repos_failed = false;
                    engine.set_repos(repos);
                }
                Ok(Err(e)) => log::debug!("orca repos: {e}"),
                Err(_) => {}
            }
        }
        // The account Orca uses for new Claude chats: the one in use. A read
        // that fails keeps the last answer.
        if let Some(job) = self.account_job.take_if(|j| j.is_finished()) {
            match job.await {
                Ok(Ok(home)) => engine.set_orca_active(home),
                Ok(Err(e)) => log::debug!("orca accounts: {e}"),
                Err(_) => {}
            }
        }
        if self.account_job.is_none()
            && self.orca_job.is_none()
            && self.repos_job.is_none()
            && self.account_at.is_none_or(|t| now - t >= ACCOUNT_EVERY)
        {
            if let Some(cli) = self.orca_cli.clone() {
                self.account_at = Some(now);
                self.account_job = Some(tokio::task::spawn_blocking(move || orca::poll_active_claude(&cli)));
            }
        }
        if settings.orca_chats
            && self.repos_job.is_none()
            && self.orca_job.is_none()
            && self.account_job.is_none()
            && repo_refresh_due(now, self.repos_at, self.repos_failed, engine.v2().missing_repo())
        {
            if let Some(cli) = self.orca_cli.clone() {
                self.repos_job = Some(tokio::task::spawn_blocking(move || orca::poll_repos(&cli)));
            }
        }

        // ---- icons ----
        let done: Vec<String> =
            self.icon_jobs.iter().filter(|(_, j)| j.task.is_finished()).map(|(k, _)| k.clone()).collect();
        for repo in done {
            let job = self.icon_jobs.remove(&repo).expect("listed");
            if !settings.project_icons || engine.v2().icon_source(&repo) != Some(job.src.as_str()) {
                continue;
            }
            match job.task.await {
                Ok(Ok(icon)) => {
                    log::info!("project thumbnail ready, {} bytes for board", icon.packed.len());
                    self.icon_failed.remove(&repo);
                    engine.set_board_icon(&repo, icon.packed, icon.png);
                }
                Ok(Err(e)) => {
                    log::info!("icon for {repo}: {e} (initials instead)");
                    self.icon_failed.insert(repo, (job.src, now));
                }
                Err(_) => {}
            }
        }
        for (repo, src) in engine.v2().icons_to_fetch() {
            if !settings.project_icons
                || !settings.orca_chats
                || self.icon_jobs.contains_key(&repo)
                || self.icon_failed.get(&repo).is_some_and(|(source, t)| *source == src && now - t < ICON_RETRY)
            {
                continue;
            }
            let source = src.clone();
            let task = tokio::task::spawn_blocking(move || {
                let bytes = icon::fetch(&source, std::time::Duration::from_secs(5))?;
                crate::project_icon::icon_from_bytes(&bytes)
            });
            self.icon_jobs.insert(repo, IconJob { src, task });
        }

        // ---- Desk Status ----
        let want_url = settings.desk_status.then(|| settings.desk_url.clone());
        if want_url != self.desk_url {
            // Off, or another server: nothing asked of the old one may go to
            // the new, and nothing it answers counts.
            if self.desk_url.is_some() {
                log::info!("desk status: {}", if want_url.is_some() { "server changed" } else { "off" });
            }
            self.desk = DeskQueue::default();
            self.desk_get = None;
            self.desk_set = None;
            self.desk_at = 0;
            self.desk_failure_shown_at = None;
            self.desk_url = want_url;
        }
        if let Some(job) = self.desk_set.take_if(|j| j.is_finished()) {
            let ok = matches!(job.await, Ok(Ok(())));
            if !ok {
                log::warn!("desk status: the change didn't go through");
            }
            self.desk.finished(ok);
            // Confirm with a GET soon.
            self.desk_at = now - DESK_EVERY + 1;
        }
        if let Some((n, job)) = self.desk_get.take_if(|(_, j)| j.is_finished()) {
            if let Ok(answer) = job.await {
                self.desk.polled_from(n, answer);
            }
        }
        if let Some(url) = self.desk_url.clone() {
            let idle = self.desk_set.is_none() && self.desk_get.is_none();
            // A change goes out only once a GET begun after it found the
            // server still where it started (DeskQueue).
            if idle {
                if let Some(d) = self.desk.take() {
                    log::info!("desk status: asking for {}", d.word());
                    let u = url.clone();
                    self.desk_set = Some(tokio::task::spawn_blocking(move || desk::set_state(&u, d, DESK_TIMEOUT)));
                }
            }
            let due = now - self.desk_at >= DESK_EVERY || self.desk.needs_check();
            if due && self.desk_get.is_none() && self.desk_set.is_none() {
                self.desk_at = now;
                let n = self.desk.begin_poll();
                self.desk_get = Some((n, tokio::task::spawn_blocking(move || desk::get_state(&url, DESK_TIMEOUT))));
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
        engine.set_desk(if self.desk_url.is_some() { self.desk.view() } else { desk::DeskView::Unknown });
    }
}

/// Whether the computer's screen is locked (or its display asleep): the
/// board's night clock. macOS reads the session's lock flag; elsewhere, never.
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

#[cfg(test)]
mod tests {
    use super::*;
    use mini_display_core::config::{ConfigFile, Settings};
    use mini_display_core::paths::Paths;
    use std::io::{BufRead, BufReader, Write};
    use std::sync::{Arc, Mutex};

    /// A Desk Status server on a spare port: answers `GET /state` with
    /// `here` and `POST /set` with 303, and records every request line.
    fn fake_desk() -> (String, Arc<Mutex<Vec<String>>>) {
        fake_desk_scripted(vec!["200 here"])
    }

    /// The same, with `GET /state` answering from `gets` in turn ("200
    /// away", "200 busy", "503"), the last one from then on.
    fn fake_desk_scripted(gets: Vec<&'static str>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!("http://{}", listener.local_addr().expect("addr"));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            let mut g = 0usize;
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().expect("clone"));
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                // Headers, then the body by its length.
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).is_err() || h.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; len];
                let _ = std::io::Read::read_exact(&mut reader, &mut body);
                log.lock().unwrap().push(line.trim().to_owned());
                let mut out = stream;
                let reply = if line.starts_with("POST") {
                    "HTTP/1.1 303 See Other\r\nLocation: /\r\nContent-Length: 0\r\n\r\n".to_owned()
                } else {
                    let step = gets[g.min(gets.len() - 1)];
                    g += 1;
                    let (code, body) = step.split_once(' ').unwrap_or((step, ""));
                    format!("HTTP/1.1 {code} X\r\nContent-Length: {}\r\n\r\n{body}", body.len())
                };
                let _ = out.write_all(reply.as_bytes());
            }
        });
        (url, seen)
    }

    fn engine_with(config: &str) -> Engine {
        let dir = std::env::temp_dir().join(format!("mini-display-v2run-{}", std::process::id()));
        Engine::new(Settings::from_config(&ConfigFile::parse(config), &Paths::under(&dir), None))
    }

    /// Ticks the runner `n` times a second apart, letting its calls finish.
    async fn run(r: &mut V2Runner, e: &mut Engine, now: &mut i64, n: usize) {
        for _ in 0..n {
            *now += 1;
            r.tick(e, *now, 0).await;
            tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        }
    }

    fn posts(seen: &Arc<Mutex<Vec<String>>>) -> usize {
        seen.lock().unwrap().iter().filter(|l| l.starts_with("POST")).count()
    }

    /// Confirmed Here, a few quiet seconds, then Phone chosen while the
    /// server answers `then`: how many POSTs went out.
    async fn choose_phone_while(then: Vec<&'static str>) -> usize {
        let mut gets = vec!["200 here"];
        gets.extend(then);
        let (url, seen) = fake_desk_scripted(gets);
        let mut e = engine_with("");
        e.update_settings(Settings::from_config(
            &ConfigFile::parse(&format!("desk_status = on\ndesk_url = {url}\n")),
            &Paths::under(&std::env::temp_dir()),
            None,
        ));
        let mut r = V2Runner::default();
        let mut now = 1_000;
        run(&mut r, &mut e, &mut now, 3).await;
        assert_eq!(r.desk.confirmed(), Some(Desk::Here));
        assert!(r.desk_set(Desk::Phone));
        run(&mut r, &mut e, &mut now, 40).await;
        posts(&seen)
    }

    #[tokio::test]
    async fn a_change_never_overrides_a_newer_choice_or_outlives_an_outage() {
        assert_eq!(choose_phone_while(vec!["200 away"]).await, 0, "chosen elsewhere meanwhile");
        assert_eq!(choose_phone_while(vec!["200 busy"]).await, 0, "an answer it can't read");
        assert_eq!(choose_phone_while(vec!["503", "503", "503", "200 here"]).await, 0, "back after an outage");
        assert_eq!(choose_phone_while(vec!["200 here"]).await, 1, "still Here: it goes, once");
    }

    #[tokio::test]
    async fn a_clock_set_back_reads_the_lock_at_once() {
        let mut e = engine_with("desk_status = off\n");
        let mut r = V2Runner::default();
        r.tick(&mut e, 10_000, 0).await;
        assert_eq!(r.lock_at, 10_000);
        r.tick(&mut e, 6_400, 0).await;
        assert_eq!(r.lock_at, 6_400);
    }

    #[tokio::test]
    async fn a_press_while_off_never_goes_out() {
        let (url, seen) = fake_desk();
        let mut e = engine_with(&format!("desk_status = off\ndesk_url = {url}\n"));
        let mut r = V2Runner::default();
        let mut now = 1_000;
        run(&mut r, &mut e, &mut now, 2).await;
        assert_eq!(r.desk_cycle(), None, "off: refused");
        assert!(!r.desk_set(Desk::Away));
        e.update_settings(Settings::from_config(
            &ConfigFile::parse(&format!("desk_status = on\ndesk_url = {url}\n")),
            &Paths::under(&std::env::temp_dir()),
            None,
        ));
        run(&mut r, &mut e, &mut now, 4).await;
        assert_eq!(posts(&seen), 0, "{:?}", seen.lock().unwrap());
        assert!(seen.lock().unwrap().iter().any(|l| l.starts_with("GET")), "it reads the state");
    }

    #[tokio::test]
    async fn a_waiting_change_never_crosses_to_another_server() {
        let (a, seen_a) = fake_desk();
        let (b, seen_b) = fake_desk();
        let cfg = |u: &str| {
            Settings::from_config(
                &ConfigFile::parse(&format!("desk_status = on\ndesk_url = {u}\n")),
                &Paths::under(&std::env::temp_dir()),
                None,
            )
        };
        let mut e = engine_with("");
        e.update_settings(cfg(&a));
        let mut r = V2Runner::default();
        let mut now = 1_000;
        run(&mut r, &mut e, &mut now, 3).await;
        assert_eq!(r.desk.confirmed(), Some(Desk::Here));
        // A change asked for, then the server switched before it went.
        assert!(r.desk_set(Desk::Away));
        e.update_settings(cfg(&b));
        run(&mut r, &mut e, &mut now, 4).await;
        assert_eq!(posts(&seen_a) + posts(&seen_b), 0);
        // On the new server, a change made there goes there, once.
        assert_eq!(r.desk.confirmed(), Some(Desk::Here));
        assert!(r.desk_set(Desk::Phone));
        run(&mut r, &mut e, &mut now, 4).await;
        assert_eq!((posts(&seen_a), posts(&seen_b)), (0, 1));
    }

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
    fn a_failed_or_missing_repo_gets_a_prompt_bounded_retry() {
        assert!(!repo_refresh_due(114, Some(100), true, true));
        assert!(repo_refresh_due(115, Some(100), true, false));
        assert!(repo_refresh_due(115, Some(100), false, true));
        assert!(!repo_refresh_due(115, Some(100), false, false));
        assert!(repo_refresh_due(700, Some(100), false, false));
    }

    #[test]
    fn desk_presses_need_desk_status_on_and_a_known_state() {
        let mut r = V2Runner::default();
        assert_eq!(r.desk_cycle(), None, "off: nothing");
        assert!(!r.desk_set(Desk::Phone));
        r.desk_url = Some("http://127.0.0.1:9".into());
        assert_eq!(r.desk_cycle(), None, "on, nothing known yet: nothing");
        r.desk.polled(Ok(Some(Desk::Here)));
        assert!(!r.desk_set(Desk::Here), "the same state: nothing");
        assert_eq!(r.desk_cycle(), Some(Desk::Phone));
        assert_eq!(r.desk.view(), desk::DeskView::Pending(Desk::Phone));
    }

    #[test]
    fn lock_check_answers() {
        // Unlocked while tests run; this only proves the call works.
        let _ = screen_locked();
    }
}
