//! The app window: one GPUI process (`mini-display --window [page]`) with a
//! sidebar of pages and the first-run setup wizard. It exits when the window
//! closes; see [`crate::ipc`] for how it talks to the tray process.

pub mod app;
pub mod flasher;
mod interaction;
pub mod overview;
pub mod settings;
pub mod text_field;
pub mod theme;
pub mod widgets;

use std::borrow::Cow;
use std::time::Duration;

use gpui::{
    div, prelude::*, px, size, App, AssetSource, Bounds, SharedString, TitlebarOptions, Window, WindowBounds,
    WindowOptions,
};
use mini_display_core::{unix_now, Paths};

use crate::ipc::{self, AppCommand, StatusSnapshot};
use crate::Page;
use theme::{Theme, FONT_BODY};

/// The three faces the firmware fonts are generated from.
/// How often the window re-reads the tray process's status.
pub const REFRESH: Duration = Duration::from_millis(500);

/// The window's size, and the smallest it can be made.
const SIZE: (f32, f32) = (1020., 720.);
const MIN_SIZE: (f32, f32) = (720., 540.);
/// The sidebar's width (its right hairline drawn inside it).
pub const SIDEBAR_W: f32 = 212.;
/// The page column's side padding.
pub const PAGE_PAD_X: f32 = 34.;

pub(crate) fn mark() -> gpui::Img {
    static MARK: std::sync::OnceLock<std::sync::Arc<gpui::Image>> = std::sync::OnceLock::new();
    gpui::img(
        MARK.get_or_init(|| {
            std::sync::Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Png,
                include_bytes!("../../../../../assets/logo/mini-display.png").to_vec(),
            ))
        })
        .clone(),
    )
}

/// Images bundled into the binary, served by path. Board art goes through
/// `img()` (GPUI's resvg path, full colour); the Lucide icons through
/// `svg()`, which draws them as a mask in the text colour.
pub struct Assets;

macro_rules! bundled {
    ($($dir:literal: [$($name:literal),* $(,)?]),* $(,)?) => {
        &[$($((
            concat!($dir, "/", $name, ".svg"),
            include_bytes!(concat!("../../assets/", $dir, "/", $name, ".svg")),
        ),)*)*]
    };
}

const ASSETS: &[(&str, &[u8])] = bundled![
    "icons": [
        "eye",
        "eye-off",
        "wifi",
        "usb",
        "bluetooth",
        "lock",
        "clock",
        "gauge",
        "tablet",
        "zap",
        "users",
        "settings",
        "refresh-cw",
        "power",
        "x",
        "chevron-left",
        "chevron-right",
        "chevron-down",
        "chevron-up",
        "check",
        "play",
        "volume-2",
        "volume-x",
        "clawd",
        "menubar",
        "sun",
        "bell",
        "claude",
        "codex",
        "copilot",
        "circle-dot",
    ],
];

impl Assets {
    /// The bytes of a bundled asset.
    pub fn get(path: &str) -> Option<&'static [u8]> {
        ASSETS.iter().find(|(p, _)| *p == path).map(|(_, b)| *b)
    }
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(Assets::get(path).map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(ASSETS.iter().filter(|(p, _)| p.starts_with(path)).map(|(p, _)| SharedString::from(*p)).collect())
    }
}

/// A child view asks the window to show another page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Navigate(pub Page);

/// Open the app window on `page` and run until it closes. If the window is
/// already open (another process holds the window lock), hand it the page
/// and return.
pub fn run(page: Option<Page>, paths: Paths) -> i32 {
    let lock = match ipc::acquire_window_lock(&paths) {
        Ok(Some(f)) => Some(f),
        Ok(None) => {
            log::info!("the Mini Display window is already open; bringing it to the front");
            let _ = ipc::send_window_command(&paths, page.unwrap_or(Page::Overview));
            return 0;
        }
        Err(e) => {
            log::warn!("window lock unavailable ({e}); continuing");
            None
        }
    };
    // Requests aimed at a window that has since closed.
    let _ = ipc::take_window_commands(&paths);
    let page = match page {
        Some(p) => p,
        None => Page::Overview,
    };
    open(move |window, cx| app::AppView::new(paths.clone(), page, window, cx));
    drop(lock);
    0
}

fn keyboard_navigation(cx: &mut App) {
    cx.observe_keystrokes(|event, w, cx| {
        if event.keystroke.key == "tab" && event.action.is_none() {
            interaction::input(true, w);
            if event.keystroke.modifiers.shift {
                w.focus_prev(cx)
            } else {
                w.focus_next(cx)
            }
        }
    })
    .detach();
}

/// Run GPUI with the bundled fonts and images, open the app window with the
/// root `build` makes, and return when it closes.
pub fn open(build: impl FnOnce(&mut Window, &mut gpui::Context<app::AppView>) -> app::AppView + 'static) {
    open_with_size(None, None, build)
}

/// [`open`] with the window `width` and `height` px instead of the default,
/// never under the minimum (the demo's `--width` and `--height`, for
/// screenshots of a whole page or a narrow window).
pub fn open_with_size(
    width: Option<f32>,
    height: Option<f32>,
    build: impl FnOnce(&mut Window, &mut gpui::Context<app::AppView>) -> app::AppView + 'static,
) {
    let width = width.unwrap_or(SIZE.0).max(MIN_SIZE.0);
    let height = height.unwrap_or(SIZE.1).max(MIN_SIZE.1);
    gpui_platform::application().with_assets(Assets).run(move |cx: &mut App| {
        // macOS keeps apps alive with no windows; this one is the window.
        keyboard_navigation(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(width), px(height)), cx))),
            titlebar: Some(TitlebarOptions {
                title: Some("Mini Display".into()),
                appears_transparent: true,
                traffic_light_position: Some(gpui::point(px(16.), px(14.))),
            }),
            app_id: Some("com.minidisplay.app".into()),
            is_resizable: true,
            window_min_size: Some(size(px(MIN_SIZE.0), px(MIN_SIZE.1))),
            ..Default::default()
        };
        let window = cx.open_window(options, move |w, cx| cx.new(|cx| build(w, cx)));
        cx.spawn(async move |cx| {
            let opened = window.await;
            cx.update(|cx| match opened {
                Ok(_) => cx.activate(true),
                Err(e) => {
                    log::error!("couldn't open the window: {e}");
                    cx.quit();
                }
            });
        })
        .detach();
    });
}

pub(super) fn chrome(t: &Theme, body: impl IntoElement) -> impl IntoElement {
    div()
        .id("frame")
        .capture_any_mouse_down(|_, w, _| interaction::input(false, w))
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .bg(t.surface)
        .text_color(t.text)
        .font_family(FONT_BODY)
        .text_size(px(14.))
        .child(body)
}

/// Read the latest status (None when the tray process isn't running).
pub fn live_status(paths: &Paths) -> Option<StatusSnapshot> {
    ipc::read_status(paths).filter(|s| s.alive(unix_now()))
}

/// Ask the tray process to do something (nothing happens when it isn't
/// running; the pages say so where it matters).
pub fn command(paths: &Paths, cmd: AppCommand) {
    if live_status(paths).is_none() {
        log::info!("{}: Mini Display isn't running", cmd.encode());
        return;
    }
    if let Err(e) = ipc::send_command(paths, &cmd) {
        log::warn!("command {}: {e}", cmd.encode());
    }
}

/// Run blocking work off the UI thread, then hand the result to the view.
pub fn run_blocking<V: 'static, R: Send + 'static>(
    cx: &mut gpui::Context<V>,
    work: impl FnOnce() -> R + Send + 'static,
    done: impl FnOnce(&mut V, R, &mut gpui::Context<V>) + 'static,
) {
    let task = cx.background_executor().spawn(async move { work() });
    cx.spawn(async move |this, cx| {
        let r = task.await;
        let _ = this.update(cx, |v, cx| {
            done(v, r, cx);
            cx.notify();
        });
    })
    .detach();
}
