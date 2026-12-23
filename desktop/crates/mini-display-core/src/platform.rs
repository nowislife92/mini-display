//! Clock and appearance preferences on the Mac.
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

fn uses_am_pm(force_24: bool, force_12: bool, template: &str) -> bool {
    !force_24 && (force_12 || template.contains('a'))
}

/// The core tests also run on a Linux machine, which has no such setting.
#[cfg(not(target_os = "macos"))]
pub fn prefers_12h() -> bool {
    uses_am_pm(false, false, "")
}

/// Ask the user's Mac, even when launchd gives us a POSIX environment.
#[cfg(target_os = "macos")]
pub fn prefers_12h() -> bool {
    use objc2_foundation::{NSDateFormatter, NSLocale, NSString, NSUserDefaults};
    let prefs = NSUserDefaults::standardUserDefaults();
    let locale = NSLocale::autoupdatingCurrentLocale();
    let template = NSDateFormatter::dateFormatFromTemplate_options_locale(&NSString::from_str("j"), 0, Some(&locale));
    uses_am_pm(
        prefs.boolForKey(&NSString::from_str("AppleICUForce24HourTime")),
        prefs.boolForKey(&NSString::from_str("AppleICUForce12HourTime")),
        &template.map(|x| x.to_string()).unwrap_or_default(),
    )
}

/// The local UTC offset in seconds right now.
pub fn utc_offset_secs() -> i64 {
    i64::from(chrono::Local::now().offset().local_minus_utc())
}

/// The OS's light or dark mode. Unknown counts as dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Appearance {
    /// Dark mode, or not known.
    #[default]
    Dark,
    /// Light mode.
    Light,
}

impl Appearance {
    fn to_u8(self) -> u8 {
        match self {
            Appearance::Dark => 0,
            Appearance::Light => 1,
        }
    }

    /// `None` for [`UNKNOWN`].
    fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Appearance::Dark),
            1 => Some(Appearance::Light),
            _ => None,
        }
    }
}

/// The watch's state before its first answer.
const UNKNOWN: u8 = u8::MAX;

/// Read the current macOS color scheme.
pub fn system_appearance() -> Option<Appearance> {
    {
        poll_read()
    }
}

const APPEARANCE_EVERY: Duration = Duration::from_secs(10);
/// After a failed read, how long before asking again.
const APPEARANCE_RETRY: Duration = Duration::from_secs(60);

/// The OS's appearance, kept current by a background thread so reading it
/// never blocks (the daemon's runtime and the window's UI thread both ask).
pub struct AppearanceWatch {
    state: Arc<AtomicU8>,
}

impl AppearanceWatch {
    /// Start watching. The first answer arrives within one read.
    pub fn spawn() -> Self {
        let state = Arc::new(AtomicU8::new(UNKNOWN));
        let shared = Arc::downgrade(&state);
        let started = std::thread::Builder::new().name("appearance".into()).spawn(move || {
            watch_loop(&shared, poll_read, std::thread::sleep);
        });
        if let Err(e) = started {
            log::warn!("appearance: no watch thread ({e}); the System theme stays dark");
        }
        AppearanceWatch { state }
    }

    /// The appearance as last read; Dark before the first answer.
    pub fn get(&self) -> Appearance {
        self.known().unwrap_or_default()
    }

    /// The appearance as last read, `None` until the OS has answered once.
    pub fn known(&self) -> Option<Appearance> {
        Appearance::from_u8(self.state.load(Ordering::Relaxed))
    }
}

/// Store `a` if the watch is still there.
fn store(state: &Weak<AtomicU8>, a: Appearance) {
    if let Some(s) = state.upgrade() {
        s.store(a.to_u8(), Ordering::Relaxed);
    }
}

/// Poll until the watch is gone: [`APPEARANCE_EVERY`] after an answer,
/// [`APPEARANCE_RETRY`] after a miss (the last answer stays).
fn watch_loop(state: &Weak<AtomicU8>, mut read: impl FnMut() -> Option<Appearance>, mut sleep: impl FnMut(Duration)) {
    loop {
        let got = read();
        if state.strong_count() == 0 {
            return;
        }
        if let Some(a) = got {
            store(state, a);
        }
        sleep(if got.is_some() { APPEARANCE_EVERY } else { APPEARANCE_RETRY });
    }
}

fn poll_read() -> Option<Appearance> {
    // The key exists ("Dark") only in dark mode; `defaults` fails when it's
    // absent, which is light mode.
    let out = Command::new("defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let dark = out.status.success() && String::from_utf8_lossy(&out.stdout).trim().eq_ignore_ascii_case("dark");
    Some(if dark { Appearance::Dark } else { Appearance::Light })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_hour_template_and_explicit_overrides() {
        assert!(uses_am_pm(false, false, "h a"));
        assert!(uses_am_pm(false, false, "a h"));
        assert!(!uses_am_pm(false, false, "HH"));
        assert!(!uses_am_pm(true, false, "h a"));
        assert!(uses_am_pm(false, true, "HH"));
    }

    #[test]
    fn the_watch_keeps_the_last_answer_and_stops_when_dropped() {
        use std::cell::RefCell;
        let state = Arc::new(AtomicU8::new(UNKNOWN));
        let weak = Arc::downgrade(&state);
        let answers = RefCell::new(vec![None, Some(Appearance::Light), None, Some(Appearance::Dark)].into_iter());
        let seen = RefCell::new(Vec::new());
        let slept = RefCell::new(Vec::new());
        let holder = RefCell::new(Some(state));
        let get = || Appearance::from_u8(holder.borrow().as_ref().unwrap().load(Ordering::Relaxed));
        assert_eq!(get(), None, "unknown before any answer");
        watch_loop(
            &weak,
            || match answers.borrow_mut().next() {
                Some(a) => a,
                None => {
                    holder.borrow_mut().take(); // the watch is dropped
                    None
                }
            },
            |d| {
                slept.borrow_mut().push(d);
                seen.borrow_mut().push(get());
            },
        );
        use Appearance::{Dark, Light};
        assert_eq!(*seen.borrow(), [None, Some(Light), Some(Light), Some(Dark)], "a miss keeps the last answer");
        let (every, retry) = (APPEARANCE_EVERY, APPEARANCE_RETRY);
        assert_eq!(*slept.borrow(), [retry, every, retry, every]);
    }
}
