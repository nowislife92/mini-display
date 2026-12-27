//! The app's library half: the daemon runtime, the tray process, and the
//! GPUI windows, shared by the headless `--daemon` mode and the desktop app.
//!
//! Process layout: `mini-display` (no arguments) is the tray process. It runs
//! the daemon and the tray icon and lives for the whole session. The app
//! window is one separate `mini-display --window [page]` process running GPUI,
//! which exits when the window closes; the tray switches it between pages
//! instead of opening more windows (see [`ipc`] for why and how they talk).

#![warn(missing_docs)]

mod background;
pub mod board_software;
pub mod board_v2_run;
mod cable;
pub mod chime;
mod copilot;
pub mod daemon;
pub mod diff;
mod display_light;
pub mod errors;
pub mod hooks;
pub mod ipc;
pub mod keep_awake;
pub mod logger;
mod metrics;
pub mod mute;
mod notifications;
pub mod panel_state;
pub mod preview;
pub mod project_icon;
pub mod tray;
pub mod ui;
pub mod usb_install;
pub mod wifi_update;

/// The app's version: `CLAWDMETER_VERSION` at build time (CI sets it from
/// the release tag; a leading `v` is dropped), else the crate version.
pub fn version() -> &'static str {
    const RAW: &str = match option_env!("CLAWDMETER_VERSION") {
        Some(v) => v,
        None => env!("CARGO_PKG_VERSION"),
    };
    let v = RAW.trim();
    let v = v.strip_prefix('v').unwrap_or(v);
    if v.is_empty() {
        env!("CARGO_PKG_VERSION")
    } else {
        v
    }
}

/// The pages of the app window. The window is one process and one window;
/// the tray (or a second launch) switches it to a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    /// Pending chats from Orca.
    Waiting,
    /// Link state, live meters, refresh and mute.
    Overview,
    /// The board: firmware, display and sound options, forget.
    Device,
    /// The flasher.
    Flash,
    /// Claude Code config folders.
    Accounts,
    /// One profile. A process-independent digest keeps paths out of command lines.
    Detail(u64),
    /// Screen, brightness and weather.
    Display,
    /// Clawd, buttons and knocks.
    Controls,
    /// Event delivery, sounds and quiet hours.
    Notifications,
    /// Status items and their labels.
    MenuBar,
    /// Desk status service and Orca chats.
    Desk,
    /// Start at login, polling, files, quit.
    Settings,
}

impl Page {
    /// Main pages in sidebar order.
    pub const SIDEBAR: [Page; 10] = [
        Page::Waiting,
        Page::Overview,
        Page::Accounts,
        Page::Device,
        Page::Display,
        Page::Controls,
        Page::Notifications,
        Page::MenuBar,
        Page::Desk,
        Page::Settings,
    ];

    /// Parse a page name. Older window and tab names still work:
    /// `status` is the overview, `alerts` notifications, `flasher` the
    /// flash page, `background` the settings page.
    pub fn parse(s: &str) -> Option<Self> {
        if let Some(id) = s.strip_prefix("account-") {
            return Some(Self::Detail(id.parse().ok()?));
        }
        Some(match s.to_ascii_lowercase().as_str() {
            "waiting" => Page::Waiting,
            "usage" | "overview" | "status" => Page::Overview,
            "board" | "device" | "setup" | "update" => Page::Device,
            "flash" | "flasher" => Page::Flash,
            "accounts" | "hooks" => Page::Accounts,
            "display" => Page::Display,
            "controls" | "clawd" => Page::Controls,
            "notifications" | "alerts" => Page::Notifications,
            "menubar" | "menu-bar" => Page::MenuBar,
            "desk" | "orca" => Page::Desk,
            "general" => Page::Settings,
            "settings" | "background" => Page::Settings,
            _ => return None,
        })
    }

    /// Detail navigation remains stable when rows move or are renamed.
    pub fn detail(folder: &str) -> Self {
        let hash = mini_display_flash::sha256_hex(folder.as_bytes());
        Self::Detail(u64::from_str_radix(&hash[..16], 16).unwrap())
    }
    /// A window command carries only a profile key.
    pub fn command(self) -> String {
        match self {
            Self::Detail(id) => format!("account-{id}"),
            _ => self.as_str().into(),
        }
    }
    /// The page's name (what [`Page::parse`] reads back).
    pub fn as_str(self) -> &'static str {
        match self {
            Page::Waiting => "waiting",
            Page::Overview => "overview",
            Page::Device => "device",
            Page::Flash => "flash",
            Page::Accounts | Page::Detail(_) => "accounts",
            Page::Display => "display",
            Page::Controls => "controls",
            Page::Notifications => "notifications",
            Page::MenuBar => "menubar",
            Page::Desk => "desk",
            Page::Settings => "settings",
        }
    }

    /// The sidebar label.
    pub fn label(self) -> &'static str {
        match self {
            Page::Waiting => "Waiting",
            Page::Overview => "Usage",
            Page::Device => "Board",
            Page::Flash => "Reinstall over USB",
            Page::Accounts | Page::Detail(_) => "Accounts",
            Page::Display => "Display",
            Page::Controls => "Clawd & buttons",
            Page::Notifications => "Notifications",
            Page::MenuBar => "Menu bar",
            Page::Desk => "Desk & Orca",
            Page::Settings => "General",
        }
    }
}

/// Shorten a path under the home dir to `~/…` for display.
pub fn tilde(path: &str, home: &std::path::Path) -> String {
    let home = home.to_string_lossy();
    match path.strip_prefix(home.as_ref()) {
        Some("") => "~".to_owned(),
        Some(rest) if rest.starts_with('/') || rest.starts_with('\\') => format!("~{rest}"),
        _ => path.to_owned(),
    }
}

/// Time since a successful usage reading, shared by the panel and Usage.
pub fn ago(secs: i64) -> String {
    match secs {
        ..=59 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..172_800 => format!("{} h ago", secs / 3600),
        _ => format!("{} d ago", secs / 86_400),
    }
}

/// Use the same whole minutes and units as the board's account tiles.
pub fn countdown(secs: i64) -> String {
    match mini_display_core::payload::minutes_left(secs) {
        m if m < 60 => format!("{m}m"),
        m if m < 1440 => format!("{}h {}m", m / 60, m % 60),
        m => format!("{}d {}h", m / 1440, (m % 1440) / 60),
    }
}

pub(crate) fn open_orca() {
    std::thread::spawn(|| {
        let _ = std::process::Command::new("/usr/bin/open").args(["-a", "Orca"]).status();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilde_and_ago() {
        let home = std::path::Path::new("/home/u");
        assert_eq!(tilde("/home/u/.claude", home), "~/.claude");
        assert_eq!(tilde("/home/u", home), "~");
        assert_eq!(tilde("/home/uu/.claude", home), "/home/uu/.claude");
        assert_eq!(ago(12), "just now");
        assert_eq!(ago(59), "just now");
        assert_eq!(ago(60), "1 min ago");
        assert_eq!(ago(3599), "59 min ago");
        assert_eq!(ago(3600), "1 h ago");
        assert_eq!(ago(48 * 3600 - 1), "47 h ago");
        assert_eq!(ago(48 * 3600), "2 d ago");
        assert_eq!(ago(200), "3 min ago");
        assert_eq!(ago(7300), "2 h ago");
        for p in Page::SIDEBAR {
            assert_eq!(Page::parse(p.as_str()), Some(p));
        }
        assert_eq!(Page::parse("background"), Some(Page::Settings));
        assert_eq!(Page::parse("alerts"), Some(Page::Notifications));
        assert_eq!(Page::parse("flasher"), Some(Page::Flash));
        assert_eq!(Page::parse("status"), Some(Page::Overview));
        assert_eq!(Page::parse("nowhere"), None);
    }
}
