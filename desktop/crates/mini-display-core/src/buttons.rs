//! What the device's buttons do: the config values (`button_primary`,
//! `button_secondary`, `button_pwr`) and the payload codes `k1` /
//! `k2` / `k3` (`firmware/src/button_action.h`).

/// HID modifier bits, the keyboard report's modifier byte (left-hand keys).
pub const MOD_CTRL: u8 = 0x01;
/// See [`MOD_CTRL`].
pub const MOD_SHIFT: u8 = 0x02;
/// See [`MOD_CTRL`].
pub const MOD_ALT: u8 = 0x04;
/// The GUI key (Command).
pub const MOD_GUI: u8 = 0x08;

const KEY_FLAG: u32 = 0x1_0000;
const CONSUMER_FLAG: u32 = 0x2_0000;
const HOLD_BIT: u32 = 0x1000;

/// A physical button the app can remap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// BOOT on most boards (`k1`).
    Primary,
    /// The second button, where fitted (`k2`).
    Secondary,
    /// A PWR short press (`k3`); its hold to pair is fixed.
    Pwr,
}

impl Button {
    /// Every button, in payload order.
    pub const ALL: [Button; 3] = [Button::Primary, Button::Secondary, Button::Pwr];

    /// Its index in [`crate::Settings::buttons`].
    pub fn index(self) -> usize {
        self as usize
    }

    /// The config key.
    pub fn config_key(self) -> &'static str {
        match self {
            Button::Primary => "button_primary",
            Button::Secondary => "button_secondary",
            Button::Pwr => "button_pwr",
        }
    }

    /// What it does out of the box.
    pub fn default_action(self) -> ButtonAction {
        match self {
            Button::Primary => ButtonAction::Space,
            Button::Secondary => ButtonAction::ShiftTab,
            Button::Pwr => ButtonAction::Brightness,
        }
    }
}

/// A media key: a HID Consumer Control usage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKey {
    /// Play/Pause.
    PlayPause,
    /// Previous track.
    Previous,
    /// Next track.
    Next,
    /// Volume down (repeats while the button is held).
    VolumeDown,
    /// Volume up (repeats while the button is held).
    VolumeUp,
    /// Mute.
    Mute,
}

impl MediaKey {
    #[cfg(test)]
    const ALL: [MediaKey; 6] = [
        MediaKey::PlayPause,
        MediaKey::Previous,
        MediaKey::Next,
        MediaKey::VolumeDown,
        MediaKey::VolumeUp,
        MediaKey::Mute,
    ];

    /// The HID Consumer usage.
    pub fn usage(self) -> u16 {
        match self {
            MediaKey::PlayPause => 0xCD,
            MediaKey::Previous => 0xB6,
            MediaKey::Next => 0xB5,
            MediaKey::VolumeDown => 0xEA,
            MediaKey::VolumeUp => 0xE9,
            MediaKey::Mute => 0xE2,
        }
    }

    /// The config spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            MediaKey::PlayPause => "play-pause",
            MediaKey::Previous => "previous-track",
            MediaKey::Next => "next-track",
            MediaKey::VolumeDown => "volume-down",
            MediaKey::VolumeUp => "volume-up",
            MediaKey::Mute => "mute",
        }
    }

    fn parse(v: &str) -> Option<Self> {
        Some(match v {
            "play-pause" | "play" | "pause" => MediaKey::PlayPause,
            "previous-track" | "previous" | "prev" => MediaKey::Previous,
            "next-track" | "next" => MediaKey::Next,
            "volume-down" | "vol-down" => MediaKey::VolumeDown,
            "volume-up" | "vol-up" => MediaKey::VolumeUp,
            "mute" => MediaKey::Mute,
            _ => return None,
        })
    }
}

/// A keyboard shortcut: one key and any of Ctrl, Shift, Alt and GUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyChord {
    /// [`MOD_CTRL`] | [`MOD_SHIFT`] | [`MOD_ALT`] | [`MOD_GUI`].
    pub mods: u8,
    /// The HID keyboard usage (one of [`KEYS`]).
    pub usage: u8,
    /// Keep the keys down while the button is held (push to talk); else tap.
    pub hold: bool,
}

/// One key the board can type.
struct Key {
    usage: u8,
    /// Config spelling (and GPUI's name for it where it has one).
    name: &'static str,
    /// Other spellings: GPUI's symbol for punctuation, short forms.
    aliases: &'static [&'static str],
}

const fn key(usage: u8, name: &'static str, aliases: &'static [&'static str]) -> Key {
    Key { usage, name, aliases }
}

/// Key names accepted in older presets, indexed by HID usage.
static KEYS: &[Key] = &[
    key(0x04, "a", &[]),
    key(0x05, "b", &[]),
    key(0x06, "c", &[]),
    key(0x07, "d", &[]),
    key(0x08, "e", &[]),
    key(0x09, "f", &[]),
    key(0x0A, "g", &[]),
    key(0x0B, "h", &[]),
    key(0x0C, "i", &[]),
    key(0x0D, "j", &[]),
    key(0x0E, "k", &[]),
    key(0x0F, "l", &[]),
    key(0x10, "m", &[]),
    key(0x11, "n", &[]),
    key(0x12, "o", &[]),
    key(0x13, "p", &[]),
    key(0x14, "q", &[]),
    key(0x15, "r", &[]),
    key(0x16, "s", &[]),
    key(0x17, "t", &[]),
    key(0x18, "u", &[]),
    key(0x19, "v", &[]),
    key(0x1A, "w", &[]),
    key(0x1B, "x", &[]),
    key(0x1C, "y", &[]),
    key(0x1D, "z", &[]),
    key(0x1E, "1", &[]),
    key(0x1F, "2", &[]),
    key(0x20, "3", &[]),
    key(0x21, "4", &[]),
    key(0x22, "5", &[]),
    key(0x23, "6", &[]),
    key(0x24, "7", &[]),
    key(0x25, "8", &[]),
    key(0x26, "9", &[]),
    key(0x27, "0", &[]),
    key(0x28, "enter", &["return"]),
    key(0x29, "escape", &["esc"]),
    key(0x2A, "backspace", &[]),
    key(0x2B, "tab", &[]),
    key(0x2C, "space", &[]),
    key(0x2D, "minus", &["-"]),
    key(0x2E, "equal", &["="]),
    key(0x2F, "bracketleft", &["["]),
    key(0x30, "bracketright", &["]"]),
    key(0x31, "backslash", &["\\"]),
    key(0x33, "semicolon", &[";"]),
    key(0x34, "quote", &["'"]),
    key(0x35, "grave", &["`"]),
    key(0x36, "comma", &[","]),
    key(0x37, "period", &["."]),
    key(0x38, "slash", &["/"]),
    key(0x3A, "f1", &[]),
    key(0x3B, "f2", &[]),
    key(0x3C, "f3", &[]),
    key(0x3D, "f4", &[]),
    key(0x3E, "f5", &[]),
    key(0x3F, "f6", &[]),
    key(0x40, "f7", &[]),
    key(0x41, "f8", &[]),
    key(0x42, "f9", &[]),
    key(0x43, "f10", &[]),
    key(0x44, "f11", &[]),
    key(0x45, "f12", &[]),
    key(0x49, "insert", &["ins"]),
    key(0x4A, "home", &[]),
    key(0x4B, "pageup", &["pgup"]),
    key(0x4C, "delete", &["del"]),
    key(0x4D, "end", &[]),
    key(0x4E, "pagedown", &["pgdn"]),
    key(0x4F, "right", &[]),
    key(0x50, "left", &[]),
    key(0x51, "down", &[]),
    key(0x52, "up", &[]),
    key(0x65, "menu", &[]),
    key(0x68, "f13", &[]),
    key(0x69, "f14", &[]),
    key(0x6A, "f15", &[]),
    key(0x6B, "f16", &[]),
    key(0x6C, "f17", &[]),
    key(0x6D, "f18", &[]),
    key(0x6E, "f19", &[]),
    key(0x6F, "f20", &[]),
    key(0x70, "f21", &[]),
    key(0x71, "f22", &[]),
    key(0x72, "f23", &[]),
    key(0x73, "f24", &[]),
];

fn key_by_name(name: &str) -> Option<&'static Key> {
    KEYS.iter().find(|k| k.name == name || k.aliases.contains(&name))
}

fn key_by_usage(usage: u8) -> Option<&'static Key> {
    KEYS.iter().find(|k| k.usage == usage)
}

impl KeyChord {
    /// The config spelling without the hold/tap suffix: `ctrl+shift+m`.
    fn combo(self) -> String {
        let mut parts: Vec<&str> = [(MOD_CTRL, "ctrl"), (MOD_SHIFT, "shift"), (MOD_ALT, "alt"), (MOD_GUI, "super")]
            .iter()
            .filter(|(b, _)| self.mods & b != 0)
            .map(|(_, n)| *n)
            .collect();
        parts.push(key_by_usage(self.usage).map_or("?", |k| k.name));
        parts.join("+")
    }

    fn parse(combo: &str, hold: bool) -> Option<Self> {
        let parts: Vec<&str> = combo.split('+').collect();
        let (key, mods) = parts.split_last()?;
        let mut bits = 0;
        for m in mods {
            bits |= match *m {
                "ctrl" | "control" => MOD_CTRL,
                "shift" => MOD_SHIFT,
                "alt" | "option" | "opt" => MOD_ALT,
                "super" | "cmd" | "command" | "win" | "gui" | "meta" | "logo" => MOD_GUI,
                _ => return None,
            };
        }
        Some(KeyChord { mods: bits, usage: key_by_name(key)?.usage, hold })
    }
}

/// What a device button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonAction {
    /// Nothing (a press still wakes the screen and dismisses an alert).
    None,
    /// Space, held while the button is: Claude Code's voice push to talk.
    Space,
    /// Shift+Tab: Claude Code's mode toggle.
    ShiftTab,
    /// Tab.
    Tab,
    /// Enter.
    Enter,
    /// Escape.
    Escape,
    /// Cycle the screen brightness.
    Brightness,
    /// Ask the app to show the next account on the device (the board sends
    /// `{"next":true}`; `Engine::next_device_account`).
    NextAccount,
    /// Board v2: switch Desk Status to the next state (the board sends
    /// `{"desk":"cycle"}`; the app POSTs it).
    DeskCycle,
    /// Board v2: hide the waiting chats on screen, else turn the night
    /// clock on or off.
    HideOrNight,
    /// A media key.
    Media(MediaKey),
    /// A recorded keyboard shortcut.
    Chord(KeyChord),
}

impl ButtonAction {
    /// The single keys the Device page offers, in its order.
    pub const KEYS: [ButtonAction; 5] =
        [ButtonAction::Space, ButtonAction::ShiftTab, ButtonAction::Tab, ButtonAction::Enter, ButtonAction::Escape];

    /// Parse a config value; anything unknown is `default`. A shortcut is
    /// modifiers and a key joined by `+`, then `hold` (keys stay down while
    /// the button is held) or `tap` (the default; written only where the bare
    /// form would read as a preset, `space tap`).
    pub fn parse(v: &str, default: ButtonAction) -> Self {
        let v = v.trim().to_ascii_lowercase();
        let mut words = v.split_whitespace();
        let (Some(combo), suffix, None) = (words.next(), words.next(), words.next()) else { return default };
        let hold = match suffix {
            None => {
                if let Some(a) = Self::preset(combo) {
                    return a;
                }
                false
            }
            Some("hold") => true,
            Some("tap") => false,
            Some(_) => return default,
        };
        KeyChord::parse(combo, hold).map_or(default, ButtonAction::Chord)
    }

    fn preset(v: &str) -> Option<Self> {
        Some(match v {
            "none" | "off" | "nothing" => ButtonAction::None,
            "space" => ButtonAction::Space,
            "shift-tab" | "shift+tab" => ButtonAction::ShiftTab,
            "tab" => ButtonAction::Tab,
            "enter" => ButtonAction::Enter,
            "escape" | "esc" => ButtonAction::Escape,
            "brightness" => ButtonAction::Brightness,
            "next-account" => ButtonAction::NextAccount,
            "desk-status" => ButtonAction::DeskCycle,
            "hide-or-night" => ButtonAction::HideOrNight,
            _ => ButtonAction::Media(MediaKey::parse(v)?),
        })
    }

    /// The config-file spelling.
    pub fn as_str(self) -> String {
        match self {
            ButtonAction::None => "none".into(),
            ButtonAction::Space => "space".into(),
            ButtonAction::ShiftTab => "shift-tab".into(),
            ButtonAction::Tab => "tab".into(),
            ButtonAction::Enter => "enter".into(),
            ButtonAction::Escape => "escape".into(),
            ButtonAction::Brightness => "brightness".into(),
            ButtonAction::NextAccount => "next-account".into(),
            ButtonAction::DeskCycle => "desk-status".into(),
            ButtonAction::HideOrNight => "hide-or-night".into(),
            ButtonAction::Media(m) => m.as_str().into(),
            ButtonAction::Chord(c) => {
                let combo = c.combo();
                if c.hold {
                    format!("{combo} hold")
                } else if Self::preset(&combo).is_some() {
                    format!("{combo} tap")
                } else {
                    combo
                }
            }
        }
    }

    /// The payload's `k1` / `k2` / `k3` value (`firmware/src/button_action.h`):
    /// a preset 0–9; a shortcut `0x10000 | hold << 12 | mods << 8 | usage`;
    /// a media key `0x20000 | usage`.
    pub fn code(self) -> u32 {
        match self {
            ButtonAction::None => 0,
            ButtonAction::Space => 1,
            ButtonAction::ShiftTab => 2,
            ButtonAction::Tab => 3,
            ButtonAction::Enter => 4,
            ButtonAction::Escape => 5,
            ButtonAction::Brightness => 6,
            ButtonAction::NextAccount => 7,
            ButtonAction::DeskCycle => 8,
            ButtonAction::HideOrNight => 9,
            ButtonAction::Media(m) => CONSUMER_FLAG | u32::from(m.usage()),
            ButtonAction::Chord(c) => {
                KEY_FLAG | if c.hold { HOLD_BIT } else { 0 } | u32::from(c.mods & 0x0F) << 8 | u32::from(c.usage)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(mods: u8, usage: u8, hold: bool) -> ButtonAction {
        ButtonAction::Chord(KeyChord { mods, usage, hold })
    }

    #[test]
    fn codes_match_the_firmware() {
        let presets = [
            ButtonAction::None,
            ButtonAction::Space,
            ButtonAction::ShiftTab,
            ButtonAction::Tab,
            ButtonAction::Enter,
            ButtonAction::Escape,
            ButtonAction::Brightness,
            ButtonAction::NextAccount,
            ButtonAction::DeskCycle,
            ButtonAction::HideOrNight,
        ];
        assert_eq!(presets.map(ButtonAction::code), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9], "never renumbered");
        for p in presets {
            assert_eq!(ButtonAction::parse(&p.as_str(), ButtonAction::Space), p, "{} round-trips", p.as_str());
        }
        // The values test_button_action and test_payload decode.
        assert_eq!(chord(MOD_CTRL | MOD_SHIFT, 0x10, false).code(), 0x10310, "Ctrl+Shift+M");
        assert_eq!(chord(MOD_CTRL, 0x2C, true).code(), 0x1112C, "Ctrl+Space, held");
        assert_eq!(chord(MOD_GUI | MOD_ALT, 0x0E, false).code(), 0x10C0E, "Win+Alt+K");
        assert_eq!(ButtonAction::Media(MediaKey::PlayPause).code(), 0x200CD);
        assert_eq!(ButtonAction::Media(MediaKey::VolumeUp).code(), 0x200E9);
        // Every key is inside the keyboard report's usage range (A..F24).
        assert!(KEYS.iter().all(|k| (0x04..=0x73).contains(&k.usage)));
        let mut usages: Vec<u8> = KEYS.iter().map(|k| k.usage).collect();
        usages.sort_unstable();
        usages.dedup();
        assert_eq!(usages.len(), KEYS.len(), "one entry per usage");
    }

    #[test]
    fn config_round_trip() {
        let all = [
            ButtonAction::None,
            ButtonAction::Space,
            ButtonAction::ShiftTab,
            ButtonAction::Tab,
            ButtonAction::Enter,
            ButtonAction::Escape,
            ButtonAction::Brightness,
            ButtonAction::NextAccount,
            chord(MOD_CTRL | MOD_SHIFT, 0x10, false),
            chord(MOD_CTRL, 0x2C, true),
            chord(MOD_GUI | MOD_ALT, 0x0E, false),
            chord(0, 0x2C, false),         // Space tapped: not the held preset
            chord(MOD_SHIFT, 0x2B, false), // Shift+Tab as a shortcut
            chord(0, 0x2B, true),
            chord(0, 0x73, false),
            chord(MOD_CTRL, 0x2D, false),
        ];
        for a in all.into_iter().chain(MediaKey::ALL.map(ButtonAction::Media)) {
            assert_eq!(ButtonAction::parse(&a.as_str(), ButtonAction::None), a, "{}", a.as_str());
        }
        assert_eq!(chord(MOD_CTRL | MOD_SHIFT, 0x10, false).as_str(), "ctrl+shift+m");
        assert_eq!(chord(MOD_CTRL, 0x2C, true).as_str(), "ctrl+space hold");
        assert_eq!(chord(0, 0x2C, false).as_str(), "space tap");
        assert_eq!(chord(MOD_SHIFT, 0x2B, false).as_str(), "shift+tab tap");
        assert_eq!(chord(MOD_CTRL, 0x2D, false).as_str(), "ctrl+minus");
    }

    #[test]
    fn hand_written_values() {
        let d = ButtonAction::Brightness;
        assert_eq!(ButtonAction::parse("Win+Alt+K", d), chord(MOD_GUI | MOD_ALT, 0x0E, false));
        assert_eq!(ButtonAction::parse("cmd+shift+m", d), chord(MOD_GUI | MOD_SHIFT, 0x10, false));
        assert_eq!(ButtonAction::parse("  alt+a  ", d), chord(MOD_ALT, 0x04, false));
        assert_eq!(ButtonAction::parse("ctrl+-", d), chord(MOD_CTRL, 0x2D, false));
        assert_eq!(ButtonAction::parse("ctrl+space HOLD", d), chord(MOD_CTRL, 0x2C, true));
        assert_eq!(ButtonAction::parse("f13", d), chord(0, 0x68, false));
        assert_eq!(ButtonAction::parse("esc", d), ButtonAction::Escape);
        assert_eq!(ButtonAction::parse("next", d), ButtonAction::Media(MediaKey::Next));
        for bad in ["", "bogus", "ctrl+", "ctrl+shift", "hyper+a", "a hold tap", "a sometimes", "ctrl+f25", "+"] {
            assert_eq!(ButtonAction::parse(bad, d), d, "{bad:?}");
        }
    }
}
