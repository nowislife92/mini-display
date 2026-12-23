//! Live state shared by the menu panel and window.
/// What the tray icon shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrayState {
    /// Fresh data reaching the device.
    Connected,
    /// No fresh data for `DATA_FRESH_MS` (90 s) or the polls are failing.
    Stale,
    /// Looking for the device (or Bluetooth is off).
    Searching,
    /// The `claude` CLI is logged out.
    AuthError,
    /// A session is waiting for the user: full-colour Clawd, no dot.
    Attention,
}

impl TrayState {
    /// Short label for the status line.
    pub fn label(self) -> &'static str {
        match self {
            TrayState::Connected => "Connected",
            TrayState::Stale => "Usage out of date",
            TrayState::Searching => "Board is off or out of reach",
            TrayState::AuthError => "Signed out",
            TrayState::Attention => "Claude needs you",
        }
    }
}
