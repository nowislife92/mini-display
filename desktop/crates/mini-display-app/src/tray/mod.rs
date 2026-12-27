//! The tray process: the daemon, the tray icon and menu, the firmware
//! update check, and the app window process it launches.
//!
//! AppKit owns the status items on the main thread.

mod event_loop;
mod shortcut;
mod watchdog;

pub mod header;

pub mod mac_menu;
pub(crate) mod menubar;
pub mod pace;

use std::process::{Child, Command as Proc};
use std::sync::atomic::{AtomicBool, Ordering};

use mini_display_core::keep_awake::Mode as KeepAwake;
use mini_display_core::{unix_now, Paths, Settings};

use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::daemon::{self, Command, DaemonHandle};
use crate::ipc::{self, AppCommand, StatusSnapshot};
use crate::ui::overview::{refresh_settled, refresh_state};
use crate::Page;

/// Status file refresh even when nothing changed (windows use it as a
/// liveness signal).
const STATUS_REFRESH_SECS: i64 = 5;
/// Menu text refresh ("updated N s ago").
const MENU_REFRESH_SECS: i64 = 2;
/// Set by SIGINT/SIGTERM.
static QUIT: AtomicBool = AtomicBool::new(false);

/// Does this desktop show tray icons? (Always true off Linux.)
/// `MINI_DISPLAY_NO_TRAY=1` forces the window fallback.
pub fn tray_supported() -> bool {
    std::env::var_os("MINI_DISPLAY_NO_TRAY").is_none_or(|v| v == "0")
}

/// Launch the window process (`mini-display --window <page>`). If one is
/// already running, the new process hands it the page and exits.
pub fn spawn_window(page: Page) -> std::io::Result<Child> {
    let exe = std::env::current_exe()?;
    Proc::new(exe).arg("--window").arg(page.command()).spawn()
}

/// `keep_awake` and `keep_awake_until`: the choice and a timed one's deadline.
type KeepAwakeChoice = (KeepAwake, Option<i64>);

/// The keep-awake choice to go by after a re-read of the config, which said
/// `last_file` the time before: the file's when it changed (a hand edit, or
/// our own save), else `ours`. So a choice that couldn't be saved (a config
/// that can't be written) stands for this run, and one that ended stays
/// ended: the file still naming it doesn't start it again.
fn keep_awake_after_reload(
    file: KeepAwakeChoice,
    last_file: KeepAwakeChoice,
    ours: KeepAwakeChoice,
) -> KeepAwakeChoice {
    if file == last_file {
        ours
    } else {
        file
    }
}

struct Items {
    header: std::cell::RefCell<mac_menu::MenuHeader>,
}

impl Items {
    fn new(tray: &TrayIcon) -> Self {
        Self { header: std::cell::RefCell::new(mac_menu::MenuHeader::install(tray)) }
    }

    /// Keep the refresh state visible until the daemon handles the request.
    fn update(&self, snap: &StatusSnapshot, settings: &Settings, pressed: bool, now: i64) {
        let refresh = refresh_state(snap, pressed, now);
        let mut h = header::Header::new(snap, refresh, now, settings.menu_used);
        h.mute(settings, now);
        h.focus_on(menubar::items(settings, snap, now).last().map(|x| x.page));
        self.header.borrow_mut().update(&h);
    }
}

/// Live link and visible waiting state for the template mark.
type IconKey = (bool, bool);

/// The icon state for `snap`.
fn icon_key(snap: &StatusSnapshot) -> IconKey {
    header::glyph_state(snap)
}

/// The icon before any status: the board not found yet.
const FIRST_ICON: IconKey = (false, false);

fn icon_for(key: IconKey) -> Option<Icon> {
    let px = mac_menu::GLYPH_PX;
    Icon::from_rgba(mac_menu::glyph_rgba(key.0), px, px).ok()
}

/// Show `key` on the tray (a template image on macOS, so it follows the
/// menu bar's appearance).
fn set_icon(t: &TrayIcon, key: IconKey) {
    mac_menu::status_mark(t, key.0, key.1);
}

/// The session and weekly meters' names. A Codex account's main meter (its
/// 5-hour window, else its week) is "Codex", as the device labels it.
fn provider(snap: &StatusSnapshot) -> mini_display_core::usage::Provider {
    snap.provider
}
fn meter_labels(snap: &StatusSnapshot) -> (&'static str, &'static str) {
    match (snap.provider == mini_display_core::usage::Provider::Codex, snap.no_session_limit) {
        (true, true) => ("Session", "Codex"),
        (true, false) => ("Codex", "Weekly"),
        (false, _) => ("Session", "Weekly"),
    }
}

fn tooltip(snap: &StatusSnapshot) -> String {
    let mut t = format!("Mini Display · {}", snap.tray_state().label());
    let (session, weekly) = meter_labels(snap);
    match (snap.session_pct, snap.week_pct) {
        (Some(s), _) if snap.spend => t.push_str(&format!(" · Spend {s}%")),
        (Some(s), Some(w)) => t.push_str(&format!(" · {session} {s}% · {weekly} {w}%")),
        (None, Some(w)) if snap.no_session_limit => t.push_str(&format!(" · {weekly} {w}%")),
        _ => {}
    }
    t
}

/// Everything the main-thread tick owns.
struct TrayApp {
    paths: Paths,
    daemon: Option<DaemonHandle>,
    items: Option<Items>,
    tray: Option<TrayIcon>,
    use_tray: bool,
    shown_icon: Option<IconKey>,
    extra_items: Vec<(TrayIcon, std::cell::RefCell<mac_menu::MenuHeader>)>,

    shown_items: Vec<menubar::Item>,
    shown_tooltip: Option<String>,
    last_written: Option<StatusSnapshot>,
    last_written_at: i64,
    menu_at: i64,
    /// When a refresh was asked for, until that check has run.
    refresh_pressed: Option<i64>,
    /// The window process, while it runs.
    window: Option<Child>,
    settings: Settings,
    settings_at: i64,
    /// The thread that keeps the computer awake with the lid closed while
    /// `keep_awake` is on.
    keep_awake: crate::keep_awake::Handle,
    /// What the config file last said of `keep_awake` and its deadline
    /// ([`keep_awake_after_reload`]).
    keep_awake_file: KeepAwakeChoice,
}

impl TrayApp {
    /// Show the window on `page`: switch the open one, or start it.
    fn open(&mut self, page: Page) {
        if let Some(c) = self.window.as_mut() {
            if matches!(c.try_wait(), Ok(None)) {
                if let Err(e) = ipc::send_window_command(&self.paths, page) {
                    log::warn!("couldn't switch the window to {}: {e}", page.as_str());
                }
                return;
            }
        }
        match spawn_window(page) {
            Ok(c) => self.window = Some(c),
            Err(e) => log::error!("couldn't open the window: {e}"),
        }
    }

    /// Keep the computer awake with the lid closed for `mode` (`keep_awake`):
    /// saved with its deadline
    /// (`keep_awake_until`, so a restart carries on), and handed to its
    /// thread at once, so a closed lid a second later is already covered (or
    /// no longer is).
    fn choose_keep_awake(&mut self, mode: KeepAwake, now: i64) {
        let until = mode.secs().map(|secs| now + secs);
        let saved = crate::ui::settings::write_settings(&self.paths, |s, _| {
            s.keep_awake = mode;
            s.keep_awake_until = until;
        });
        match saved {
            Ok(()) => self.keep_awake_file = (mode, until),
            // The choice stands for this run all the same
            // ([`keep_awake_after_reload`]).
            Err(e) => log::warn!("couldn't save keep_awake: {e}"),
        }
        self.settings.keep_awake = mode;
        self.settings.keep_awake_until = until;
        // A pick of what is already on starts it over.
        self.keep_awake.pick(mode.wish(until));
        // Put the tick where the setting is (muda moved it already).
        self.menu_at = 0;
    }

    /// Keep the keep-awake thread in step with the setting, and the setting
    /// with the thread: a choice whose time is up goes back to off, so
    /// nothing holds again by itself.
    fn sync_keep_awake(&mut self, now: i64) {
        self.keep_awake.note_work(self.daemon.as_ref().and_then(|d| d.status.borrow().engine.claude_work_at));
        let (mode, until) = (self.settings.keep_awake, self.settings.keep_awake_until);
        if mode.deadline(until, now) != until {
            // A timed choice with no deadline, or one too far off, starts
            // now ([`KeepAwake::deadline`]). A deadline left under a choice
            // with no timer (a hand edit of `keep_awake` alone) is saved
            // away, so it can't end a timed choice picked later.
            self.choose_keep_awake(mode, now);
            return;
        }
        // A hand edit of `keep_awake`, like a click. It goes to the thread
        // before the thread is asked whether the choice ended, so the end
        // of the choice before it doesn't switch the new one off.
        self.keep_awake.set(mode.wish(until));
        if self.keep_awake.ended() {
            log::info!("keep awake: \"{}\" is over; switching it off", mode.label());
            self.choose_keep_awake(KeepAwake::Off, now);
        }
    }

    fn send(&self, cmd: Command) {
        if let Some(d) = &self.daemon {
            let _ = d.commands.send(cmd);
        }
    }

    fn handle(&mut self, cmd: AppCommand) -> bool {
        match cmd {
            AppCommand::Refresh => {
                self.send(Command::RefreshNow);
                self.refresh_pressed = Some(unix_now());
                // Show the spinner now, not at the next menu refresh.
                self.menu_at = 0;
            }
            AppCommand::RetryWifi => self.send(Command::RetryWifi),
            AppCommand::Reconnect => self.send(Command::Reconnect { manual: true }),
            AppCommand::AfterFlash => self.send(Command::Reconnect { manual: false }),
            AppCommand::FactoryReset(id) => self.send(Command::FactoryReset(id)),
            AppCommand::BoardReset(id) => self.send(Command::BoardReset(id)),
            AppCommand::Forget => self.send(Command::Forget),
            AppCommand::Open(w) => {
                if let Some(p) = Page::parse(&w) {
                    self.open(p);
                }
            }
            AppCommand::CheckUpdate => self.menu_at = 0,
            AppCommand::SettingsChanged => {
                // Re-read on the next tick too (the menu bar text).
                self.settings_at = 0;
                self.send(Command::ReloadSettings);
            }
            AppCommand::FirmwareUpdate => match ipc::load_firmware_request(&self.paths) {
                Some(req) => self.send(Command::UpdateFirmware(req)),
                None => log::warn!(
                    "firmware update asked for, but {} is unreadable",
                    ipc::firmware_request_file(&self.paths).display()
                ),
            },
            AppCommand::CancelFirmwareUpdate => self.send(Command::CancelFirmwareUpdate),
            AppCommand::SetDesk(d) => {
                if let Some(d) = mini_display_core::desk::Desk::parse(&d) {
                    self.send(Command::SetDesk(d));
                }
            }
            AppCommand::HideChat(id) => self.send(Command::HideChats(vec![id])),
            AppCommand::Quit => return false,
        }
        true
    }

    fn snapshot(&self, now: i64) -> StatusSnapshot {
        let status = self.daemon.as_ref().map(|d| d.status.borrow().clone()).unwrap_or_default();
        let mut snap = StatusSnapshot::from_status(&status, now);

        if let Some(previous) = &self.last_written {
            snap.retain_readings(previous, &self.settings);
        }
        status.copilot.add_to(&mut snap, &self.settings, now, self.last_written.as_ref());
        snap.record_samples(self.last_written.as_ref());
        snap.windowed = !self.use_tray;
        let saved = ipc::load_firmware_record(&self.paths);
        snap.device_firmware = snap.device_ver.clone().or_else(|| saved.as_ref().map(|r| r.ver.clone()));
        snap.latest_firmware = crate::board_software::available_version(snap.device_env.as_deref()).map(str::to_owned);
        snap
    }

    /// One main-thread tick; false = quit.
    fn tick(&mut self) -> bool {
        if QUIT.load(Ordering::SeqCst) {
            return false;
        }
        let now = unix_now();
        if self.use_tray && self.tray.is_none() {
            self.create_tray();
        }

        if let Some(tray) = self.tray.as_ref() {
            shortcut::tick(&self.settings.menu_key, tray, &self.paths.state_dir);
        }
        // Clicks in the macOS panel.

        for action in mac_menu::take_actions() {
            use mac_menu::Action;
            let cmd = match action {
                Action::Profile(page) => {
                    self.open(page);
                    continue;
                }
                Action::Orca => {
                    crate::open_orca();
                    continue;
                }
                Action::Refresh => AppCommand::Refresh,
                Action::Open => AppCommand::Open(Page::Overview.as_str().into()),
                Action::Settings => AppCommand::Open(Page::Settings.as_str().into()),
                Action::Quit => AppCommand::Quit,
                Action::Mute(choice) => {
                    let until = choice.until(chrono::Local::now());
                    match crate::ui::settings::write_settings(&self.paths, |s, _| s.mute_until = until) {
                        Ok(()) => self.settings.mute_until = until,
                        Err(e) => log::warn!("couldn't save the mute: {e}"),
                    }
                    AppCommand::SettingsChanged
                }
                Action::Desk(word) => AppCommand::SetDesk(word.into()),
            };
            if !self.handle(cmd) {
                return false;
            }
            // Show pending actions right away.
            self.menu_at = 0;
        }

        // Commands from windows.
        for c in ipc::take_commands(&self.paths) {
            log::debug!("window command: {}", c.encode());
            if !self.handle(c) {
                return false;
            }
        }

        if now - self.settings_at >= 5 {
            self.settings_at = now;
            if let Ok(s) = Settings::load(&self.paths) {
                let file = (s.keep_awake, s.keep_awake_until);
                let ours = (self.settings.keep_awake, self.settings.keep_awake_until);
                self.settings = s;
                (self.settings.keep_awake, self.settings.keep_awake_until) =
                    keep_awake_after_reload(file, self.keep_awake_file, ours);
                self.keep_awake_file = file;
            }
        }
        self.sync_keep_awake(now);

        // Status out: tray + file.
        let snap = self.snapshot(now);
        let key = icon_key(&snap);

        let fallback = self.shown_items.is_empty();

        if fallback && self.shown_icon != Some(key) {
            if let Some(t) = &self.tray {
                set_icon(t, key);
            }
            self.shown_icon = Some(key);
        }

        self.sync_menu_bar(&snap, now);
        if self.refresh_pressed.is_some_and(|at| refresh_settled(&snap, at, now)) {
            self.refresh_pressed = None;
            self.menu_at = 0;
        }
        // The menu's "updated N s ago" ticks every couple of seconds; the
        // file is rewritten on change, or every few seconds as a heartbeat.
        if now - self.menu_at >= MENU_REFRESH_SECS || self.last_written.as_ref().is_none_or(|w| !w.same_content(&snap))
        {
            self.menu_at = now;
            if let Some(items) = &self.items {
                items.update(&snap, &self.settings, self.refresh_pressed.is_some(), now);

                for ((_, menu), entry) in self.extra_items.iter().zip(self.shown_items.iter().rev().skip(1)) {
                    let mut h = header::Header::new(
                        &snap,
                        refresh_state(&snap, self.refresh_pressed.is_some(), now),
                        now,
                        self.settings.menu_used,
                    );
                    h.mute(&self.settings, now);
                    h.focus_on(Some(entry.page));
                    menu.borrow_mut().update(&h);
                }
            }
            if let Some(t) = &self.tray {
                let text = tooltip(&snap);
                if self.shown_tooltip.as_ref() != Some(&text) && t.set_tooltip(Some(&text)).is_ok() {
                    self.shown_tooltip = Some(text);
                }
            }
        }
        let changed = self.last_written.as_ref().is_none_or(|w| !w.same_content(&snap));
        if changed || now - self.last_written_at >= STATUS_REFRESH_SECS {
            if let Err(e) = ipc::write_status(&self.paths, &snap) {
                log::warn!("status file: {e}");
            }
            self.last_written = Some(snap);
            self.last_written_at = now;
        }

        // Reap the window; with no tray, the window is the app. A child that
        // exits because another process already has the window open (it hands
        // that one the page) doesn't end the app: it ends when no window is open.
        if self.window.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
            self.window = None;
        }
        self.use_tray || self.window.is_some() || ipc::window_open_elsewhere(&self.paths)
    }

    // Each status item owns a panel focused on its account.
    // AppKit inserts new items on the left. Reuse them as numbers change.

    fn sync_menu_bar(&mut self, snap: &StatusSnapshot, now: i64) {
        let Some(first) = &self.tray else { return };
        let entries = menubar::items(&self.settings, snap, now);
        if entries == self.shown_items {
            return;
        }
        let extras = entries.len().saturating_sub(1);
        self.extra_items.truncate(extras);
        while self.extra_items.len() < extras {
            let id = format!("mini-display-{}", self.extra_items.len() + 1);
            match TrayIconBuilder::new().with_id(id).build() {
                Ok(extra) => {
                    let header = std::cell::RefCell::new(mac_menu::MenuHeader::install(&extra));
                    self.extra_items.push((extra, header));
                }
                Err(e) => {
                    log::warn!("Could not add menu item: {e}");
                    return;
                }
            }
        }
        if entries.is_empty() {
            set_icon(first, icon_key(snap));
            self.shown_icon = Some(icon_key(snap));
            mac_menu::dim_reading(first, false);
            self.shown_tooltip = None;
        }
        for (i, (tray, item)) in
            std::iter::once(first).chain(self.extra_items.iter().map(|v| &v.0)).zip(entries.iter().rev()).enumerate()
        {
            let old = self.shown_items.iter().rev().nth(i);
            if old.is_none_or(|p| !item.same_template(p)) {
                mac_menu::provider(tray, item.provider, &item.title, &item.name, item.waiting);
            }
            if old.is_none_or(|p| p.stale != item.stale) {
                mac_menu::dim_reading(tray, item.stale);
            }
            if i != 0 && old.is_none_or(|p| p.name != item.name) {
                let _ = tray.set_tooltip(Some(&item.name));
            }
        }
        self.menu_at = 0;
        self.shown_items = entries;
    }

    fn create_tray(&mut self) {
        let first = icon_for(FIRST_ICON).expect("icon");

        let builder = TrayIconBuilder::new().with_icon_templated(first);

        let built = builder.with_id("mini-display").with_tooltip("Mini Display").build();
        match built {
            Ok(t) => {
                self.items = Some(Items::new(&t));
                set_icon(&t, FIRST_ICON);
                self.tray = Some(t);
                self.shown_icon = Some(FIRST_ICON);
            }
            Err(e) => {
                log::error!("tray icon unavailable ({e}); showing the window instead");
                self.use_tray = false;
                self.open(Page::Overview);
            }
        }
    }

    fn shutdown(mut self) {
        // The watchdog must not bring back an app that is slow to quit.
        QUIT.store(true, Ordering::SeqCst);
        // First: nothing below may keep the computer awake a moment longer.
        self.keep_awake.shutdown();
        if let Some(d) = self.daemon.take() {
            d.shutdown();
        }
        if let Some(mut c) = self.window.take() {
            let _ = c.kill();
        }
        if let Some(snap) = &self.last_written {
            if let Err(e) = ipc::save_readings(&self.paths, snap) {
                log::warn!("Saving usage readings: {e}");
            }
        }
        let _ = std::fs::remove_file(ipc::status_file(&self.paths));
        drop(self.tray.take());
    }
}

fn install_signal_handler() {
    let _ = std::thread::Builder::new().name("mini-display-signals".into()).spawn(|| {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
        rt.block_on(async {
            {
                use tokio::signal::unix::{signal, SignalKind};
                if let Ok(mut term) = signal(SignalKind::terminate()) {
                    tokio::select! {
                        _ = tokio::signal::ctrl_c() => {}
                        _ = term.recv() => {}
                    }
                } else {
                    let _ = tokio::signal::ctrl_c().await;
                }
            }
        });
        QUIT.store(true, Ordering::SeqCst);
    });
}

/// Run the tray app until Quit (or the window closes, with no tray).
pub fn run(paths: Paths) -> i32 {
    let lock = match ipc::acquire_instance_lock(&paths) {
        Ok(Some(f)) => Some(f),
        Ok(None) => {
            // Already running: show its window instead of starting a second
            // daemon. (A headless `--daemon` holder ignores this.)
            log::info!("Mini Display is already running; opening its window");
            let _ = ipc::send_command(&paths, &AppCommand::Open(Page::Overview.as_str().into()));
            return 0;
        }
        Err(e) => {
            // Can't tell; run rather than refuse to start.
            log::warn!("instance lock unavailable ({e}); continuing");
            None
        }
    };
    run_locked(paths, lock)
}

fn run_locked(paths: Paths, _lock: Option<ipc::ProcessLock>) -> i32 {
    // Start AppKit on the main thread before the first background display
    // or Bluetooth query can initialize it.
    let mtm = objc2::MainThreadMarker::new().expect("menu bar on main thread");
    let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
    crate::notifications::install_delegate();
    app.setActivationPolicy(objc2_app_kit::NSApplicationActivationPolicy::Accessory);
    log::info!("=== Mini Display {} ===", crate::version());
    // Commands left by windows while no tray process ran (a "quit" among
    // them would end this run on its first tick).
    let stale = ipc::take_commands(&paths);
    if !stale.is_empty() {
        log::debug!("dropped {} command(s) from a previous run", stale.len());
    }
    // Chat titles, project names and usage are nobody else's business.
    if let Err(e) = std::fs::create_dir_all(&paths.state_dir)
        .and_then(|()| std::fs::set_permissions(&paths.state_dir, std::os::unix::fs::PermissionsExt::from_mode(0o700)))
    {
        log::warn!("couldn't make the state folder private: {e}");
    }
    install_signal_handler();
    let use_tray = tray_supported();
    if !use_tray {
        log::warn!("Menu bar disabled. Opening the window.");
    }
    let settings = Settings::load(&paths).unwrap_or_else(|_| Settings::from_config(&Default::default(), &paths, None));
    // The window applies the owner's theme in its own process. Leave the
    // status items under the menu bar's native per-display appearance.
    let last_written = ipc::previous_readings(&paths);
    let mut app = TrayApp {
        // A timed choice typed into the config holds from the thread's first
        // tick, like any other: a tick with nothing to hold would first undo
        // what a crashed run left, which on macOS sleeps a Mac whose lid is
        // shut. The first `sync_keep_awake` saves its deadline.
        keep_awake: crate::keep_awake::Handle::spawn(
            &paths,
            settings.keep_awake.wish(settings.keep_awake.deadline(settings.keep_awake_until, unix_now())),
        ),
        keep_awake_file: (settings.keep_awake, settings.keep_awake_until),
        daemon: Some(daemon::spawn(paths.clone())),
        paths,
        items: None,
        tray: None,
        use_tray,
        shown_icon: None,

        extra_items: Vec::new(),

        shown_items: Vec::new(),
        shown_tooltip: None,
        last_written,
        last_written_at: 0,
        menu_at: 0,
        refresh_pressed: None,
        window: None,
        settings,
        settings_at: unix_now(),
    };
    if !app.settings.copilot && app.settings.accounts().next().is_none() {
        app.open(Page::Accounts);
    } else if !use_tray {
        app.open(Page::Overview);
    }
    if let Some(d) = &app.daemon {
        watchdog::start(d.status.clone());
    }
    let app = std::rc::Rc::new(std::cell::RefCell::new(Some(app)));
    let tick_app = app.clone();
    event_loop::run(
        Box::new(move || tick_app.borrow_mut().as_mut().is_some_and(TrayApp::tick)),
        Box::new(move || {
            if let Some(a) = app.borrow_mut().take() {
                a.shutdown();
            }
        }),
    );
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_leaves_out_a_session_with_no_limit() {
        let snap = StatusSnapshot { session_pct: Some(5), week_pct: Some(40), ..Default::default() };
        assert!(tooltip(&snap).ends_with(" · Session 5% · Weekly 40%"));
        let ultra = StatusSnapshot { session_pct: None, no_session_limit: true, ..snap.clone() };
        assert!(tooltip(&ultra).ends_with(" · Weekly 40%"));
        assert!(!tooltip(&ultra).contains("Session"));
        let codex = StatusSnapshot { provider: mini_display_core::usage::Provider::Codex, ..ultra.clone() };
        assert!(tooltip(&codex).ends_with(" · Codex 40%"));
        let codex_5h = StatusSnapshot { provider: mini_display_core::usage::Provider::Codex, ..snap.clone() };
        assert!(tooltip(&codex_5h).ends_with(" · Codex 5% · Weekly 40%"));
    }

    #[test]
    fn a_keep_awake_choice_that_couldnt_be_saved_stands_until_the_file_changes() {
        let (claude, off) = ((KeepAwake::Claude, None), (KeepAwake::Off, None));
        let timed = (KeepAwake::Hours3, Some(1_790_000_000));
        // Saved: the file and ours agree.
        assert_eq!(keep_awake_after_reload(timed, off, timed), timed);
        // It ended and "off" couldn't be saved: the file still says
        // `claude`, as it did before, and that starts nothing.
        assert_eq!(keep_awake_after_reload(claude, claude, off), off);
        // A click that couldn't be saved stands for this run.
        assert_eq!(keep_awake_after_reload(off, off, timed), timed);
        // A hand edit wins.
        assert_eq!(keep_awake_after_reload(claude, off, timed), claude);
        assert_eq!(keep_awake_after_reload(off, claude, claude), off);
    }
}
