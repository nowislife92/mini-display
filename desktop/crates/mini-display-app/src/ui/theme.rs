//! Mini Display appearance tokens for the GPUI window and tray.

use gpui::{px, rgb, Pixels, Rgba, Window, WindowAppearance};
use mini_display_core::{config::ColorToken, themes};

/// Display face.
pub const FONT_DISPLAY: &str = ".SystemUIFont";
/// Body face.
pub const FONT_BODY: &str = ".SystemUIFont";
/// Data face.
pub const FONT_MONO: &str = "SF Mono";

/// Radius for inputs.
pub const R_S: f32 = 6.0;
/// Radius for buttons and list rows (sidebar items).
pub const R_ITEM: f32 = 8.0;
/// Radius for panels (the device's zone radius).
pub const R_M: f32 = 12.0;
/// Pill radius.
pub const R_PILL: f32 = 999.0;

/// At least one backing pixel, including on non-Retina displays.
fn hairline(scale: f32) -> Pixels {
    px((1. / scale.max(1.)).max(0.5))
}

/// Resolved colour and stroke tokens.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    /// Sidebar, title bar and inset wells (logs, diffs).
    pub bg: Rgba,
    /// The page background.
    pub surface: Rgba,
    /// Cards.
    pub panel: Rgba,
    /// Row hover.
    pub hover: Rgba,
    /// Selected row, quiet button fill.
    pub selected: Rgba,
    /// Strong separator, unselected switches and historical bars.
    pub line2: Rgba,
    /// Brand colour, distinct from the high contrast selected control.
    pub brand: Rgba,
    /// The waiting count sits on the orange brand fill in either appearance.
    pub count_ink: Rgba,
    /// Primary bar fill.
    pub fill: Rgba,
    /// Hairlines.
    pub line: Rgba,
    pub(crate) hairline: Pixels,
    /// The board’s primary ink for usage values and pace ticks.
    pub meter_ink: Rgba,
    /// Higher-contrast spent bar on Mac surfaces. The AMOLED uses a darker track.
    pub limit_track: Rgba,
    /// Unfilled portion of an account meter.
    pub meter_track: Rgba,
    /// Bar and switch tracks.
    pub track: Rgba,
    /// Body text.
    pub text: Rgba,
    /// Secondary text, icons.
    pub dim: Rgba,
    /// Decorative marks only. Use dim for captions, help and disabled labels.
    pub mark: Rgba,
    /// `--accent`: THEME_ACCENT, Clawd and primary actions.
    pub accent: Rgba,
    /// `--accent-ink`: text on accent.
    pub accent_ink: Rgba,
    /// `--ok`: THEME_GREEN.
    pub ok: Rgba,
    /// Projected exhaustion. Text colours also need to clear the selected card and press fill.
    pub warn: Rgba,
    /// `--bad`: THEME_RED family.
    pub bad: Rgba,
    /// `--focus`.
    pub focus: Rgba,
    /// Dark appearance.
    pub dark: bool,
    /// Mirror the bar, tick and percentage together on each Mac page.
    pub show_used: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MeterState {
    Missing,
    Normal,
    RunningOut,
    Limit,
}

impl MeterState {
    pub(crate) fn for_row(a: &crate::ipc::AccountRowSnap) -> Self {
        Self::for_sample(a.pct, a.runs_out.as_deref(), a.stale)
    }

    /// The board warns on a forecast before reset at any balance. Stale
    /// readings keep their last balance but cannot predict a depletion.
    pub(crate) fn for_sample(pct: Option<u32>, forecast: Option<&str>, stale: bool) -> Self {
        match pct {
            None => Self::Missing,
            Some(100..) => Self::Limit,
            Some(_) if !stale && forecast.is_some_and(|s| s.to_ascii_lowercase().contains("out in ")) => {
                Self::RunningOut
            }
            Some(_) => Self::Normal,
        }
    }
}

/// Mirror both fill and pace together, as in ui_v2.cpp. An exhausted track is solid
/// limit red. Only a live range has a meaningful pace marker.
pub(crate) fn meter_parts(pct: Option<u32>, expected: Option<u32>, show_used: bool) -> (f64, Option<f64>) {
    let fraction = |n: u32| f64::from(if show_used { n.min(100) } else { 100u32.saturating_sub(n) }) / 100.;
    match pct {
        None => (0., None),
        Some(100..) => (1., None),
        Some(n) => (fraction(n), expected.map(fraction)),
    }
}

pub(crate) struct MeterColors {
    pub number: Rgba,
    pub caption: Rgba,
    pub fill: Rgba,
}

impl Theme {
    /// Usage ink and bars follow the board in either appearance. The menu
    /// bar itself continues to use the system template colours.
    pub(crate) fn usage(&self, state: MeterState) -> MeterColors {
        use MeterState::*;
        MeterColors {
            number: match state {
                Missing => self.dim,
                RunningOut => self.warn,
                Limit => self.bad,
                Normal => self.meter_ink,
            },
            caption: match state {
                RunningOut => self.warn,
                Limit => self.bad,
                _ => self.dim,
            },
            fill: if state == Limit { self.limit_track } else { self.brand },
        }
    }

    /// The dark tokens.
    pub fn dark() -> Self {
        let palette = &themes::default_preset().colors;
        Theme {
            meter_ink: rgb(palette.get(ColorToken::Text)),
            meter_track: rgb(0x38383d),
            show_used: false,
            limit_track: rgb(0x7a3428),
            bg: rgb(0x1c1c1f),
            surface: rgb(0x17171a),
            panel: rgb(0x212125),
            hover: rgb(0x28282b),
            selected: rgb(0x2b2b2f),
            hairline: hairline(1.),
            line: rgb(0x2c2c31),
            line2: rgb(0x3a3a3f),
            brand: rgb(palette.get(ColorToken::Accent)),
            count_ink: rgb(0x111111),
            fill: rgb(0xececee),
            track: rgb(0x333338),
            text: rgb(0xf2f2f3),
            dim: rgb(0xa8a8ae),
            mark: rgb(0x6e6e75),
            accent: rgb(0xf2f2f3),
            accent_ink: rgb(0x111111),
            ok: rgb(0x8fc26f),
            warn: rgb(palette.get(ColorToken::Amber)),
            bad: rgb(0xf88978),
            focus: rgb(0xececee),
            dark: true,
        }
    }

    /// The light tokens.
    pub fn light() -> Self {
        let palette = &themes::light().colors;
        Theme {
            meter_ink: rgb(palette.get(ColorToken::Text)),
            meter_track: rgb(0xe2e2e6),
            show_used: false,
            limit_track: rgb(0xe4a193),
            bg: rgb(0xededf0),
            surface: rgb(0xf5f5f7),
            panel: rgb(0xffffff),
            hover: rgb(0xf6f6f7),
            selected: rgb(0xececef),
            hairline: hairline(1.),
            line: rgb(0xe6e6ea),
            line2: rgb(0xd9d9de),
            brand: rgb(palette.get(ColorToken::Accent)),
            count_ink: rgb(0x111111),
            fill: rgb(0x141416),
            track: rgb(0xe5e5e9),
            text: rgb(0x141416),
            dim: rgb(0x58585e),
            mark: rgb(0xa0a0a6),
            accent: rgb(0x141416),
            accent_ink: rgb(0xffffff),
            ok: rgb(0x32641b),
            warn: rgb(0x824c00),
            bad: rgb(0x9e3321),
            focus: rgb(0x141416),
            dark: false,
        }
    }

    /// The backing scale can change independently of the appearance.
    pub(crate) fn for_window(window: &Window) -> Self {
        Self { hairline: hairline(window.scale_factor()), ..Self::for_appearance(window.appearance()) }
    }

    /// Follow the window's appearance.
    pub fn for_appearance(a: WindowAppearance) -> Self {
        match CHOICE.load(std::sync::atomic::Ordering::Relaxed) {
            1 => return Theme::light(),
            2 => return Theme::dark(),
            _ => {}
        }
        match a {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Theme::light(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Theme::dark(),
        }
    }
}

static CHOICE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(u8::MAX);
pub(crate) fn select(choice: u8) {
    if CHOICE.swap(choice, std::sync::atomic::Ordering::Relaxed) == choice {
        return;
    }

    // AppKit calls GPUI's appearance observer synchronously. Settings reloads
    // hold GPUI's mutable App borrow, so apply the native chrome next turn.
    // The page itself already reads CHOICE when painting its first frame.
    if objc2::MainThreadMarker::new().is_none() {
        return;
    }
    dispatch2::DispatchQueue::main().exec_async(move || {
        use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication};
        if CHOICE.load(std::sync::atomic::Ordering::Relaxed) != choice {
            return;
        }
        let mtm = objc2::MainThreadMarker::new().expect("main queue");
        let appearance = match choice {
            1 => NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua }),
            2 => NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }),
            _ => None,
        };
        NSApplication::sharedApplication(mtm).setAppearance(appearance.as_deref());
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn hairlines_follow_the_backing_scale() {
        assert_eq!(super::hairline(1.), gpui::px(1.));
        assert_eq!(super::hairline(2.), gpui::px(0.5));
        assert!(super::hairline(1.5) * 1.5 >= gpui::px(1.));
    }

    use super::*;
    use crate::ipc::AccountRowSnap;

    fn assert_readable(ink: Rgba, background: Rgba) {
        fn luminance(c: Rgba) -> f32 {
            let linear = |v: f32| {
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
        }
        assert_eq!(ink.a, 1.);
        let (a, b) = (luminance(ink), luminance(background));
        let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
        assert!(ratio >= 4.5, "{ink:?} on {background:?} reads at {ratio:.2}:1");
    }

    #[test]
    fn mac_labels_remain_readable_on_cards_controls_and_menu_rows() {
        for t in [Theme::dark(), Theme::light()] {
            // Include the lightest dark hover and darkest light press on a selected row.
            let edge = rgb(if t.dark { 0x3b3b3f } else { 0xd3d3d6 });
            for bg in [t.bg, t.surface, t.panel, t.hover, t.selected, edge] {
                for ink in [t.text, t.dim, t.meter_ink, t.ok, t.warn, t.bad] {
                    assert_readable(ink, bg);
                }
            }
            assert_readable(t.text, t.meter_track); // plan chip on the clicked account
            assert_readable(t.count_ink, t.brand);
            assert_readable(t.accent_ink, t.accent);
            assert_readable(t.accent_ink, t.dim); // pending Desk Status and disabled segments
        }
    }

    #[test]
    fn board_text_clears_the_dark_and_light_surfaces() {
        for preset in [themes::default_preset(), themes::light()] {
            let color = |token| rgb(preset.colors.get(token));
            for ink in [ColorToken::Text, ColorToken::Dim, ColorToken::Amber, ColorToken::Red] {
                for bg in [ColorToken::Bg, ColorToken::Panel] {
                    assert_readable(color(ink), color(bg));
                }
            }
        }
    }

    #[test]
    fn displayed_number_matches_board_forecasts_even_at_low_usage() {
        use mini_display_core::runs_out::{label, RunsOut};
        for theme in [Theme::dark(), Theme::light()] {
            for (used, forecast) in [
                (28, RunsOut::In(94 * 3600)),
                (74, RunsOut::In(30)),
                (75, RunsOut::In(600)),
                (99, RunsOut::OnPace),
                (100, RunsOut::LimitReached),
            ] {
                let expected = match forecast.board_minutes() {
                    Some(0) => theme.bad,
                    Some(_) => theme.warn,
                    None => theme.meter_ink,
                };
                let row = AccountRowSnap { pct: Some(used), runs_out: Some(label(forecast)), ..Default::default() };
                assert_eq!(theme.usage(MeterState::for_row(&row)).number, expected, "{used}% used, {forecast:?}");
            }
        }
    }

    #[test]
    fn meter_colors_follow_the_board_without_using_percent_as_a_warning() {
        for (theme, accent, amber, red, spent) in [
            (Theme::dark(), 0xd97757, 0xe0a458, 0xf88978, 0x7a3428),
            (Theme::light(), 0xc8603f, 0x824c00, 0x9e3321, 0xe4a193),
        ] {
            let mut row = AccountRowSnap { pct: Some(98), ..Default::default() };
            let normal = theme.usage(MeterState::for_row(&row));
            assert_eq!(normal.number, rgb(if theme.dark { 0xeeece7 } else { 0x141413 }));
            assert_eq!(normal.fill, rgb(accent));
            row.runs_out = Some("8% over pace · out in 2h".into());
            let warn = theme.usage(MeterState::for_row(&row));
            assert_eq!((warn.number, warn.caption, warn.fill), (rgb(amber), rgb(amber), rgb(accent)));
            for used in [23, 79, 80] {
                row.pct = Some(used);
                let forecast = theme.usage(MeterState::for_row(&row));
                assert_eq!(forecast.number, rgb(amber));
                assert_eq!(forecast.caption, rgb(amber));
            }
            row.pct = Some(100);
            let limit = theme.usage(MeterState::for_row(&row));
            assert_eq!((limit.number, limit.caption, limit.fill), (rgb(red), rgb(red), rgb(spent)));
            row.stale = true;
            assert_eq!(theme.usage(MeterState::for_row(&row)).fill, rgb(spent));
            row.pct = Some(98);
            assert_eq!(theme.usage(MeterState::for_row(&row)).caption, theme.dim);
            assert_eq!(theme.usage(MeterState::for_row(&row)).number, normal.number);
            row.pct = None;
            assert_eq!(MeterState::for_row(&row), MeterState::Missing);
        }
    }
}
