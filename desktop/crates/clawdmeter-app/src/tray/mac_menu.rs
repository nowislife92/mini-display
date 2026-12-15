//! The macOS tray menu's panel, drawn in AppKit: the link and the chats
//! waiting (with the Overview's reload button in its corner), the Desk
//! Status switcher, up to two waiting chats with Hide, and a compact row per
//! account as the board draws them; then a footer: Open Clawdmeter on the
//! left; on the right, an update icon (while the app or the board is behind
//! the latest release, `tray::update_offer`), the chime on this computer
//! (the Overview's switch), Settings, and Quit as icons, Quit at the far end
//! and red only under the pointer. The panel is the macOS menu, bar the
//! native items muda put in (a "Show on device" submenu with two or more
//! accounts, and the "Keep awake with the lid closed" submenu), which sit
//! between its body and its footer; Linux and Windows keep the native list.
//!
//! muda has no API for an item with a view, so the panel goes into muda's
//! NSMenu (`ContextMenu::ns_menu`) directly as two items: the body at index
//! 0 and the footer at the end, the native items between them. Clicks queue
//! [`Action`]s the tray's tick takes ([`take_actions`]).
//!
//! Text uses the system label colours, so it follows light and dark mode and
//! the menu's vibrancy by itself; the bars and the Desk Status buttons are
//! the Overview's colours.

use std::cell::Cell;
use std::sync::Mutex;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSBox, NSBoxType,
    NSButton, NSCellImagePosition, NSColor, NSControlSize, NSEvent, NSFont, NSFontWeightMedium, NSFontWeightRegular,
    NSFontWeightSemibold, NSImage, NSLineBreakMode, NSMenu, NSMenuItem, NSProgressIndicator, NSProgressIndicatorStyle,
    NSTextAlignment, NSTextField, NSTitlePosition, NSTrackingArea, NSTrackingAreaOptions, NSView,
};
use objc2_foundation::{NSArray, NSData, NSPoint, NSRect, NSSize, NSString};

use super::header::{Header, ACCOUNT_ROWS, CHAT_ROWS};
use crate::ui::overview::{desk_colors, RefreshState, BAR_FILL, PACE_TICK};
use crate::ui::theme::Theme;
use crate::ui::widgets::Tone;

/// The panel's width; the menu grows to fit it.
const W: f64 = 320.0;
/// Left and right inset.
const PAD: f64 = 14.0;
/// The section headings' height, and the gap under one.
const HEAD_H: f64 = 13.0;
const HEAD_GAP: f64 = 5.0;
/// A Desk Status button's size, and the track's inset around the three.
const SEG_W: f64 = 58.0;
const SEG_H: f64 = 22.0;
const SEG_INSET: f64 = 2.0;
/// A chat card's height and the gap between two.
const CARD_H: f64 = 44.0;
const CARD_GAP: f64 = 6.0;
/// The chat badge's square.
const BADGE: f64 = 22.0;
/// An account row's height, its name column, its bar's height and the
/// value column on the right.
const ROW_H: f64 = 22.0;
const NAME_W: f64 = 84.0;
const BAR_H: f64 = 5.0;
const VALUE_W: f64 = 42.0;
/// The board's orange, for the chats waiting and the cards' edges.
const WAITING: u32 = 0xD97757;

/// What a click in the panel asks the tray to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// The reload button: check usage now.
    Refresh,
    /// Open Clawdmeter (or "View all N"): the window on the Overview.
    Open,
    /// The gear: the window on the Settings page.
    Settings,
    /// The update icon: the window on the Update page (the app) or the Flash
    /// page (the firmware), whichever the tray offers.
    Update,
    /// The speaker: switch the chime on this computer (`desktop_chime`), as
    /// the Overview's switch does.
    Chime,
    /// The power icon: quit.
    Quit,
    /// A Desk Status button: `here`, `phone` or `away`.
    Desk(&'static str),
    /// A chat's Hide: its episode.
    HideChat(String),
}

/// Clicks not yet taken by the tray.
static ACTIONS: Mutex<Vec<Action>> = Mutex::new(Vec::new());
/// The episodes of the chat rows shown, by row (what a Hide's tag names).
static SHOWN_CHATS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The panel's clicks since the last call, oldest first; a click repeated
/// within one tick counts once (two on the speaker would cancel out).
pub fn take_actions() -> Vec<Action> {
    let taken = std::mem::take(&mut *ACTIONS.lock().unwrap_or_else(|e| e.into_inner()));
    let mut out: Vec<Action> = Vec::with_capacity(taken.len());
    for a in taken {
        if !out.contains(&a) {
            out.push(a);
        }
    }
    out
}

/// The reload glyph's size, points.
const ICON: f64 = 16.0;
/// The reload button's square, larger than the glyph so it's easy to hit.
const HIT: f64 = 24.0;
/// How far in from the right edge the glyph sits: further than the content
/// column (`PAD`), clear of the menu's rounded corner.
const ICON_INSET: f64 = 20.0;
/// The glyph's square, centred on the title line.
const GLYPH: NSRect = NSRect::new(NSPoint::new(W - ICON_INSET - ICON, 10.5), NSSize::new(ICON, ICON));
/// The speaker's tooltips: what a click does, in the Overview switch's words.
const CHIME_OFF_TIP: &str = "Stop the chime on this computer";
const CHIME_ON_TIP: &str = "Play a chime on this computer when Claude needs you";
/// The footer: its row's height and padding.
const FOOT_ROW: f64 = 26.0;
const FOOT_PAD: f64 = 7.0;
/// The gap under the body's last row.
const BODY_END: f64 = 10.0;

define_class!(
    /// A flipped view (y grows down, like the layout below), and its buttons'
    /// target. A click on the panel itself does nothing (nothing on it
    /// highlights like an item, so nothing should act like one). Buttons that
    /// open the window or quit close the menu first; the rest keep it open,
    /// to show what changed.
    #[unsafe(super(NSView))]
    #[name = "ClawdmeterMenuHeader"]
    struct HeaderView;

    impl HeaderView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(refresh:))]
        fn refresh(&self, _sender: Option<&AnyObject>) {
            self.ask(Action::Refresh, false);
        }

        #[unsafe(method(open:))]
        fn open(&self, _sender: Option<&AnyObject>) {
            self.ask(Action::Open, true);
        }

        #[unsafe(method(settings:))]
        fn settings(&self, _sender: Option<&AnyObject>) {
            self.ask(Action::Settings, true);
        }

        #[unsafe(method(update:))]
        fn update(&self, _sender: Option<&AnyObject>) {
            self.ask(Action::Update, true);
        }

        #[unsafe(method(chime:))]
        fn chime(&self, _sender: Option<&AnyObject>) {
            self.ask(Action::Chime, false);
        }

        #[unsafe(method(quit:))]
        fn quit(&self, _sender: Option<&AnyObject>) {
            self.ask(Action::Quit, true);
        }

        #[unsafe(method(deskHere:))]
        fn desk_here(&self, _sender: Option<&AnyObject>) {
            self.ask(Action::Desk("here"), false);
        }

        #[unsafe(method(deskPhone:))]
        fn desk_phone(&self, _sender: Option<&AnyObject>) {
            self.ask(Action::Desk("phone"), false);
        }

        #[unsafe(method(deskAway:))]
        fn desk_away(&self, _sender: Option<&AnyObject>) {
            self.ask(Action::Desk("away"), false);
        }

        #[unsafe(method(hide:))]
        fn hide(&self, sender: Option<&AnyObject>) {
            let Some(sender) = sender else { return };
            // SAFETY: only the panel's Hide buttons (NSControls) send `hide:`.
            let tag: isize = unsafe { msg_send![sender, tag] };
            let episode = SHOWN_CHATS.lock().unwrap_or_else(|e| e.into_inner()).get(tag as usize).cloned();
            if let Some(episode) = episode {
                self.ask(Action::HideChat(episode), false);
            }
        }
    }
);

#[derive(Default)]
struct HoverIvars {
    /// Red under the pointer (Quit).
    danger: Cell<bool>,
    /// The pointer entered it and hasn't left. AppKit sends no
    /// `mouseExited:` when the menu closes under the pointer (a click that
    /// opens the window), so [`HoverButton::tint`] also checks where the
    /// pointer really is, and moving between windows or hiding clears it.
    inside: Cell<bool>,
}

define_class!(
    /// An icon button that brightens under the pointer (red, for Quit), so
    /// the footer's icons answer the mouse the way menu items do.
    #[unsafe(super(NSButton))]
    #[name = "ClawdmeterMenuButton"]
    #[ivars = HoverIvars]
    struct HoverButton;

    impl HoverButton {
        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.ivars().inside.set(true);
            self.tint();
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().inside.set(false);
            self.tint();
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn view_did_move_to_window(&self) {
            // SAFETY: NSView's own implementation, called as an override should.
            let _: () = unsafe { msg_send![super(self), viewDidMoveToWindow] };
            self.ivars().inside.set(false);
            self.tint();
        }

        #[unsafe(method(viewDidHide))]
        fn view_did_hide(&self) {
            // SAFETY: NSView's own implementation, called as an override should.
            let _: () = unsafe { msg_send![super(self), viewDidHide] };
            self.ivars().inside.set(false);
            self.tint();
        }
    }
);

impl HoverButton {
    /// An image-only, borderless button sending `action` to `target`.
    fn new(
        mtm: MainThreadMarker,
        icon: &str,
        label: &str,
        target: &AnyObject,
        action: objc2::runtime::Sel,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(HoverIvars::default());
        // SAFETY: NSButton's designated initializer on a fresh allocation.
        let b: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, HIT, HIT)] };
        if let Some(image) = icon_image(icon) {
            image.setAccessibilityDescription(Some(&NSString::from_str(label)));
            b.setImage(Some(&image));
        }
        b.setBordered(false);
        b.setImagePosition(NSCellImagePosition::ImageOnly);
        b.setToolTip(Some(&NSString::from_str(label)));
        // SAFETY: the target is the panel view, which holds the button (a
        // control doesn't retain its target), and `action` is its method.
        unsafe {
            b.setTarget(Some(target));
            b.setAction(Some(action));
        }
        let options = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect;
        let owner: &AnyObject = &b;
        // SAFETY: the area is owned by the button it's added to, and
        // InVisibleRect makes it follow the button's frame.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                NSRect::ZERO,
                options,
                Some(owner),
                None,
            )
        };
        b.addTrackingArea(&area);
        b.tint();
        b
    }

    /// The pointer is over the button right now (it's in a window).
    fn pointer_inside(&self) -> bool {
        let Some(window) = self.window() else { return false };
        let at = self.convertPoint_fromView(window.convertPointFromScreen(NSEvent::mouseLocation()), None);
        let b = self.bounds();
        at.x >= b.origin.x
            && at.y >= b.origin.y
            && at.x <= b.origin.x + b.size.width
            && at.y <= b.origin.y + b.size.height
    }

    /// Dim when disabled, bright under the pointer (red for Quit), quiet
    /// otherwise.
    fn tint(&self) {
        let c = if !self.isEnabled() {
            NSColor::tertiaryLabelColor()
        } else if self.ivars().inside.get() && self.pointer_inside() {
            if self.ivars().danger.get() {
                NSColor::systemRedColor()
            } else {
                NSColor::labelColor()
            }
        } else {
            NSColor::secondaryLabelColor()
        };
        self.setContentTintColor(Some(&c));
    }

    /// Show `image` (made once: rasterising an SVG is too much to redo on
    /// every update) and say what a click does.
    fn show(&self, image: Option<&NSImage>, label: &str) {
        self.setImage(image);
        self.setToolTip(Some(&NSString::from_str(label)));
    }
}

impl HeaderView {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        // SAFETY: NSView's designated initializer, on a fresh allocation of a
        // subclass with no ivars.
        unsafe { msg_send![Self::alloc(mtm), initWithFrame: frame] }
    }

    /// Queue `action` for the tray, closing the menu first when it opens
    /// the window or quits.
    fn ask(&self, action: Action, close: bool) {
        ACTIONS.lock().unwrap_or_else(|e| e.into_inner()).push(action);
        if close {
            // SAFETY: a plain getter; the item outlives this event.
            if let Some(menu) = self.enclosingMenuItem().and_then(|i| unsafe { i.menu() }) {
                menu.cancelTracking();
            }
        }
    }
}

/// A Desk Status button: its lit background, its word, and the click.
struct Segment {
    word: &'static str,
    back: Retained<NSBox>,
    text: Retained<NSTextField>,
    hit: Retained<NSButton>,
}

/// One chat card.
struct ChatViews {
    card: Retained<NSBox>,
    badge: Retained<NSBox>,
    initials: Retained<NSTextField>,
    meta: Retained<NSTextField>,
    title: Retained<NSTextField>,
    hide_text: Retained<NSTextField>,
    hide: Retained<NSButton>,
}

/// One account row.
struct RowViews {
    name: Retained<NSTextField>,
    dot: Retained<NSBox>,
    track: Retained<NSBox>,
    fill: Retained<NSBox>,
    tick: Retained<NSBox>,
    value: Retained<NSTextField>,
}

/// The panel's two items (body and footer) and the views it updates.
pub struct MenuHeader {
    item: Retained<NSMenuItem>,
    view: Retained<HeaderView>,
    /// The footer's item, last in the menu, and its view (its buttons'
    /// target is the body view).
    foot_item: Retained<NSMenuItem>,
    foot_view: Retained<HeaderView>,
    status_dot: Retained<NSBox>,
    title: Retained<NSTextField>,
    waiting: Retained<NSTextField>,
    detail: Retained<NSTextField>,
    age: Retained<NSTextField>,
    reload: Retained<HoverButton>,
    spinner: Retained<NSProgressIndicator>,
    desk_head: Retained<NSTextField>,
    desk_track: Retained<NSBox>,
    segments: [Segment; 3],
    desk_note: Retained<NSTextField>,
    chats_line: Retained<NSBox>,
    chats_head: Retained<NSTextField>,
    chats: [ChatViews; CHAT_ROWS],
    view_all_text: Retained<NSTextField>,
    view_all: Retained<NSButton>,
    usage_line: Retained<NSBox>,
    usage_head: Retained<NSTextField>,
    rows: [RowViews; ACCOUNT_ROWS],
    no_rows: Retained<NSTextField>,
    line: Retained<NSBox>,
    open: Retained<NSButton>,
    update: Retained<HoverButton>,
    /// The orange dot on the update icon.
    update_dot: Retained<NSBox>,
    chime: Retained<HoverButton>,
    /// The speaker's two faces: chime on, chime off.
    chime_icons: [Option<Retained<NSImage>>; 2],
    settings: Retained<HoverButton>,
    quit: Retained<HoverButton>,
    /// What the views show now (updates that change nothing are skipped).
    shown: Option<(Header, bool)>,
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

fn label(mtm: MainThreadMarker, font: &NSFont, color: &NSColor) -> Retained<NSTextField> {
    let l = NSTextField::labelWithString(&NSString::from_str(""), mtm);
    l.setFont(Some(font));
    l.setTextColor(Some(color));
    l.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    l
}

/// A label's width for its text, padding included, rounded up.
fn fit_width(label: &NSTextField) -> f64 {
    label.sizeToFit();
    label.frame().size.width.ceil()
}

/// A borderless rounded rectangle filled with `color`.
fn bar(mtm: MainThreadMarker, radius: f64, color: &NSColor) -> Retained<NSBox> {
    let b = NSBox::initWithFrame(NSBox::alloc(mtm), rect(0.0, 0.0, 1.0, 1.0));
    b.setBoxType(NSBoxType::Custom);
    b.setTitlePosition(NSTitlePosition::NoTitle);
    b.setBorderWidth(0.0);
    b.setCornerRadius(radius);
    b.setFillColor(color);
    b
}

/// An invisible button over a drawn control: it takes the clicks and draws
/// nothing (the views under it are the look).
fn hit(mtm: MainThreadMarker, target: &AnyObject, action: objc2::runtime::Sel) -> Retained<NSButton> {
    // SAFETY: the target is the panel view, which holds the button (a
    // control doesn't retain its target), and `action` is its method.
    let b =
        unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str(""), Some(target), Some(action), mtm) };
    b.setBordered(false);
    b.setTransparent(true);
    b
}

/// A small caps section heading.
fn heading(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    // SAFETY: AppKit's font weight constant, read on the main thread.
    let medium = unsafe { NSFontWeightMedium };
    let l = label(mtm, &NSFont::systemFontOfSize_weight(10.0, medium), &NSColor::secondaryLabelColor());
    l.setStringValue(&NSString::from_str(text));
    l
}

fn srgb(rgb: u32) -> Retained<NSColor> {
    let c = |shift: u32| f64::from((rgb >> shift) & 0xff) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(c(16), c(8), c(0), 1.0)
}

/// The update dot's amber, the Overview's, for the view's appearance.
fn accent_color(dark: bool) -> Retained<NSColor> {
    let theme = if dark { Theme::dark() } else { Theme::light() };
    rgba_color(crate::ui::overview::bar_fill(&theme, Tone::Accent))
}

fn rgba_color(c: gpui::Rgba) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(c.r.into(), c.g.into(), c.b.into(), c.a.into())
}

/// An NSImage of `size` points from straight RGBA pixels.
fn image_from_rgba(rgba: &[u8], w: usize, h: usize, size: NSSize) -> Option<Retained<NSImage>> {
    let mut png = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
    }
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&png))?;
    image.setSize(size);
    Some(image)
}

/// One of the app's bundled Lucide icons (`assets/icons/<name>.svg`, the
/// ones the window draws) at 2x, as a template image: AppKit tints it for
/// the appearance and the button's state.
fn icon_image(name: &str) -> Option<Retained<NSImage>> {
    icon_image_at(name, ICON)
}

/// [`icon_image`], `size` points square.
fn icon_image_at(name: &str, size: f64) -> Option<Retained<NSImage>> {
    use resvg::{tiny_skia, usvg};
    let svg = crate::ui::Assets::get(&format!("icons/{name}.svg"))?;
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).ok()?;
    let px = (size * 2.0) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(px, px)?;
    let scale = px as f32 / tree.size().width();
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    // A template only uses the alpha; tiny-skia's colour is premultiplied,
    // so keep the alpha alone.
    let rgba: Vec<u8> = pixmap.data().as_chunks::<4>().0.iter().flat_map(|p| [0, 0, 0, p[3]]).collect();
    let image = image_from_rgba(&rgba, px as usize, px as usize, NSSize::new(size, size))?;
    image.setTemplate(true);
    Some(image)
}

/// The view's appearance is a dark one.
fn is_dark(view: &NSView) -> bool {
    // SAFETY: AppKit's appearance name constants, read on the main thread.
    let (aqua, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    let names = NSArray::from_slice(&[aqua, dark]);
    view.effectiveAppearance().bestMatchFromAppearancesWithNames(&names).is_some_and(|n| &*n == dark)
}

/// muda's NSMenu for `menu` (the one the status item opens).
pub fn ns_menu(menu: &tray_icon::menu::Menu) -> Retained<NSMenu> {
    let ptr = tray_icon::menu::ContextMenu::ns_menu(menu).cast::<NSMenu>();
    // SAFETY: muda creates the NSMenu with the Menu and keeps it for the
    // Menu's life; retaining it here only adds a reference.
    unsafe { Retained::retain(ptr) }.expect("muda menus have an NSMenu")
}

/// The menu bar glyph, 18 points at 2x, as straight RGBA for a template
/// image: a plain screen outline, faded while the board is away
/// (`connected` false), and a dot in its top-right corner while a chat waits
/// (the dot never fades). AppKit tints a template for the menu bar.
pub fn glyph_rgba(connected: bool, waiting: bool) -> Vec<u8> {
    use resvg::{tiny_skia, usvg};
    const PX: u32 = 36;
    let outline = if connected { "1" } else { "0.4" };
    let (cut, dot) = if waiting {
        (
            r#"<circle cx="14.25" cy="4.25" r="4" fill="black"/>"#,
            r#"<circle cx="14.25" cy="4.25" r="2.6" fill="black"/>"#,
        )
    } else {
        ("", "")
    };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{PX}" height="{PX}" viewBox="0 0 18 18"><defs><mask id="m"><rect width="18" height="18" fill="white"/>{cut}</mask></defs><rect x="3.25" y="4.25" width="11.5" height="10" rx="2.5" fill="none" stroke="black" stroke-width="1.4" opacity="{outline}" mask="url(#m)"/>{dot}</svg>"#
    );
    let mut rgba = vec![0u8; (PX * PX * 4) as usize];
    let Ok(tree) = usvg::Tree::from_data(svg.as_bytes(), &usvg::Options::default()) else { return rgba };
    let Some(mut pixmap) = tiny_skia::Pixmap::new(PX, PX) else { return rgba };
    resvg::render(&tree, tiny_skia::Transform::identity(), &mut pixmap.as_mut());
    // A template only uses the alpha (tiny-skia's colour is premultiplied).
    for (out, p) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(pixmap.data().as_chunks::<4>().0) {
        *out = [0, 0, 0, p[3]];
    }
    rgba
}

/// The glyph's side in pixels ([`glyph_rgba`]).
pub const GLYPH_PX: u32 = 36;

impl MenuHeader {
    /// Build the panel and put it in muda's `menu`: its body first, its
    /// footer last, any items muda appended between them. Call after
    /// appending them (muda only appends, and counts positions without the
    /// panel), on the main thread.
    pub fn install(menu: &tray_icon::menu::Menu) -> Self {
        let mtm = MainThreadMarker::new().expect("the tray menu is built on the main thread");
        Self::install_in(mtm, &ns_menu(menu))
    }

    fn install_in(mtm: MainThreadMarker, menu: &NSMenu) -> Self {
        let view = HeaderView::new(mtm, rect(0.0, 0.0, W, 100.0));
        let foot_view = HeaderView::new(mtm, rect(0.0, 0.0, W, 1.0 + 2.0 * FOOT_PAD + FOOT_ROW));
        // SAFETY: AppKit's font weight constants, read on the main thread.
        let (regular, medium, semibold) = unsafe { (NSFontWeightRegular, NSFontWeightMedium, NSFontWeightSemibold) };
        let primary = NSColor::labelColor();
        let secondary = NSColor::secondaryLabelColor();
        let small = NSFont::monospacedDigitSystemFontOfSize_weight(11.0, regular);
        let body = NSFont::systemFontOfSize_weight(13.0, regular);
        let target: &AnyObject = &view;

        // The status line.
        let status_dot = bar(mtm, 3.5, &secondary);
        let title = label(mtm, &NSFont::systemFontOfSize_weight(13.0, semibold), &primary);
        let waiting = label(mtm, &body, &srgb(WAITING));
        let detail = label(mtm, &small, &secondary);
        detail.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        let age = label(mtm, &small, &secondary);
        for v in [&*status_dot as &NSView, &title, &waiting, &detail, &age] {
            view.addSubview(v);
        }

        // The reload button and, while a check runs, a spinner in its place.
        let pad = (HIT - ICON) / 2.0;
        let reload = HoverButton::new(mtm, "refresh-cw", "Refresh usage", target, sel!(refresh:));
        reload.setFrame(rect(GLYPH.origin.x - pad, GLYPH.origin.y - pad, HIT, HIT));
        let spinner = NSProgressIndicator::initWithFrame(NSProgressIndicator::alloc(mtm), GLYPH);
        spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        spinner.setControlSize(NSControlSize::Small);
        spinner.setIndeterminate(true);
        spinner.setDisplayedWhenStopped(false);
        view.addSubview(&reload);
        view.addSubview(&spinner);

        // Desk Status: a track with three buttons, and the note.
        let desk_head = heading(mtm, "DESK STATUS");
        let desk_track = bar(mtm, 7.0, &NSColor::quaternaryLabelColor());
        view.addSubview(&desk_head);
        view.addSubview(&desk_track);
        let segment = |word: &'static str, text: &str, action| {
            let s = Segment {
                word,
                back: bar(mtm, 5.0, &srgb(desk_colors(word).0)),
                text: label(mtm, &NSFont::systemFontOfSize_weight(12.0, medium), &secondary),
                hit: hit(mtm, target, action),
            };
            s.text.setStringValue(&NSString::from_str(text));
            s.text.setAlignment(NSTextAlignment::Center);
            view.addSubview(&s.back);
            view.addSubview(&s.text);
            view.addSubview(&s.hit);
            s
        };
        let segments = [
            segment("here", "Here", sel!(deskHere:)),
            segment("phone", "Phone", sel!(deskPhone:)),
            segment("away", "Away", sel!(deskAway:)),
        ];
        let desk_note = label(mtm, &NSFont::systemFontOfSize_weight(10.5, regular), &NSColor::tertiaryLabelColor());
        view.addSubview(&desk_note);

        // Waiting on you: up to two cards, then "View all N".
        let chats_line = bar(mtm, 0.0, &NSColor::separatorColor());
        let chats_head = heading(mtm, "WAITING ON YOU");
        view.addSubview(&chats_line);
        view.addSubview(&chats_head);
        let orange = srgb(WAITING);
        let chats = std::array::from_fn(|i| {
            let c = ChatViews {
                card: bar(mtm, 7.0, &orange.colorWithAlphaComponent(0.10)),
                badge: bar(mtm, 5.0, &NSColor::tertiaryLabelColor()),
                initials: label(mtm, &NSFont::systemFontOfSize_weight(10.0, semibold), &primary),
                meta: label(mtm, &NSFont::systemFontOfSize_weight(10.5, regular), &secondary),
                title: label(mtm, &body, &primary),
                hide_text: label(mtm, &NSFont::systemFontOfSize_weight(11.0, regular), &secondary),
                hide: hit(mtm, target, sel!(hide:)),
            };
            c.card.setBorderWidth(1.0);
            c.card.setBorderColor(&orange.colorWithAlphaComponent(0.45));
            c.initials.setAlignment(NSTextAlignment::Center);
            c.hide_text.setStringValue(&NSString::from_str("Hide"));
            c.hide_text.setAlignment(NSTextAlignment::Right);
            c.hide.setTag(i as isize);
            for v in [&*c.card as &NSView, &c.badge, &c.initials, &c.meta, &c.title, &c.hide_text, &c.hide] {
                view.addSubview(v);
            }
            c
        });
        let view_all_text = label(mtm, &NSFont::systemFontOfSize_weight(11.5, regular), &secondary);
        let view_all = hit(mtm, target, sel!(open:));
        view.addSubview(&view_all_text);
        view.addSubview(&view_all);

        // Usage: a compact row per account.
        let usage_line = bar(mtm, 0.0, &NSColor::separatorColor());
        let usage_head = heading(mtm, "USAGE");
        view.addSubview(&usage_line);
        view.addSubview(&usage_head);
        let rows = std::array::from_fn(|_| {
            let r = RowViews {
                name: label(mtm, &body, &primary),
                dot: bar(mtm, 2.5, &srgb(WAITING)),
                track: bar(mtm, BAR_H / 2.0, &NSColor::quaternaryLabelColor()),
                fill: bar(mtm, BAR_H / 2.0, &srgb(BAR_FILL)),
                tick: bar(mtm, 1.0, &srgb(PACE_TICK)),
                value: label(mtm, &NSFont::monospacedDigitSystemFontOfSize_weight(13.0, regular), &primary),
            };
            r.value.setAlignment(NSTextAlignment::Right);
            // Bottom to top: the track, the fill, the tick over both.
            for v in [&*r.name as &NSView, &r.dot, &r.track, &r.fill, &r.tick, &r.value] {
                view.addSubview(v);
            }
            r
        });
        let no_rows = label(mtm, &small, &secondary);
        no_rows.setStringValue(&NSString::from_str("No accounts yet"));
        view.addSubview(&no_rows);

        // The footer: a line, Open Clawdmeter, and the icons on the right.
        let line = bar(mtm, 0.0, &NSColor::separatorColor());
        // SAFETY: the target is the panel view, which holds the button, and
        // `open:` is its method.
        let open = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str("Open Clawdmeter"),
                Some(target),
                Some(sel!(open:)),
                mtm,
            )
        };
        open.setControlSize(NSControlSize::Regular);
        open.sizeToFit();
        let update = HoverButton::new(mtm, "arrow-down-to-line", "Update", target, sel!(update:));
        let update_dot = bar(mtm, 3.0, &accent_color(true));
        let chime = HoverButton::new(mtm, "volume-2", CHIME_OFF_TIP, target, sel!(chime:));
        let chime_icons = [("volume-2", CHIME_OFF_TIP), ("volume-x", CHIME_ON_TIP)].map(|(icon, label)| {
            let image = icon_image(icon);
            if let Some(i) = &image {
                i.setAccessibilityDescription(Some(&NSString::from_str(label)));
            }
            image
        });
        let settings = HoverButton::new(mtm, "settings", "Settings", target, sel!(settings:));
        let quit = HoverButton::new(mtm, "power", "Quit Clawdmeter", target, sel!(quit:));
        quit.ivars().danger.set(true);
        foot_view.addSubview(&line);
        foot_view.addSubview(&open);
        for b in [&update, &chime, &settings, &quit] {
            foot_view.addSubview(b);
        }
        foot_view.addSubview(&update_dot);

        let item = NSMenuItem::new(mtm);
        item.setView(Some(&view));
        menu.insertItem_atIndex(&item, 0);
        let foot_item = NSMenuItem::new(mtm);
        foot_item.setView(Some(&foot_view));
        menu.addItem(&foot_item);
        MenuHeader {
            item,
            view,
            foot_item,
            foot_view,
            status_dot,
            title,
            waiting,
            detail,
            age,
            reload,
            spinner,
            desk_head,
            desk_track,
            segments,
            desk_note,
            chats_line,
            chats_head,
            chats,
            view_all_text,
            view_all,
            usage_line,
            usage_head,
            rows,
            no_rows,
            line,
            open,
            update,
            update_dot,
            chime,
            chime_icons,
            settings,
            quit,
            shown: None,
        }
    }

    /// Show `h`. Cheap when nothing changed; safe while the menu is open.
    pub fn update(&mut self, h: &Header) {
        let dark = is_dark(&self.view);
        if self.shown.as_ref().is_some_and(|(s, d)| s == h && *d == dark) {
            return;
        }
        *SHOWN_CHATS.lock().unwrap_or_else(|e| e.into_inner()) =
            h.chats.iter().take(CHAT_ROWS).map(|c| c.episode.clone()).collect();
        let mut y = self.layout_status(h);
        y = self.layout_desk(h, y);
        y = self.layout_chats(h, y);
        y = self.layout_rows(h, y);
        let height = y + BODY_END;
        let foot_height = self.layout_footer(h, 0.0, dark);
        for (item, view, h) in [(&self.item, &self.view, height), (&self.foot_item, &self.foot_view, foot_height)] {
            if (view.frame().size.height - h).abs() > 0.5 {
                view.setFrameSize(NSSize::new(W, h));
                // Have an open menu re-measure the item (setting the same
                // view again may be ignored).
                item.setView(None);
                item.setView(Some(view));
            }
        }
        self.shown = Some((h.clone(), dark));
    }

    /// The status line and the board line under it; where the next block
    /// starts.
    fn layout_status(&self, h: &Header) -> f64 {
        let dot = if h.connected { srgb(0x788c5d) } else { NSColor::tertiaryLabelColor() };
        self.status_dot.setFillColor(&dot);
        self.status_dot.setFrame(rect(PAD, 15.0, 7.0, 7.0));
        // The title, then " · N chats waiting" in orange, both left of the
        // reload button; the title gives way first.
        let room = GLYPH.origin.x - (HIT - ICON) / 2.0 - 6.0 - (PAD + 11.0);
        self.title.setStringValue(&NSString::from_str(h.title));
        let waiting = h.waiting_text();
        self.waiting.setStringValue(&NSString::from_str(waiting.as_deref().unwrap_or("")));
        let waiting_w = if waiting.is_some() { fit_width(&self.waiting).min(room / 2.0) } else { 0.0 };
        let title_w = fit_width(&self.title).min(room - waiting_w);
        self.title.setFrame(rect(PAD + 11.0, 10.0, title_w, 17.0));
        self.waiting.setFrame(rect(PAD + 11.0 + title_w - 4.0, 10.0, waiting_w, 17.0));
        self.waiting.setHidden(waiting.is_none());

        let checking = h.refresh == RefreshState::Checking;
        let was_checking = self.shown.as_ref().is_some_and(|(s, _)| s.refresh == RefreshState::Checking);
        self.reload.setHidden(checking);
        self.reload.setEnabled(h.refresh == RefreshState::Ready);
        self.reload.tint();
        self.reload.setToolTip(Some(&NSString::from_str(&h.refresh_tip())));
        // SAFETY: the sender is only reported to observers; none is valid.
        if checking && !was_checking {
            unsafe { self.spinner.startAnimation(None) };
        } else if !checking && was_checking {
            unsafe { self.spinner.stopAnimation(None) };
        }

        // "AMOLED 2.16 · updated 1 min ago": the age keeps its width; a long
        // detail gives up its middle to make room.
        let text_w = W - 2.0 * PAD;
        let age = h.age.as_deref().map(|a| format!("· {a}"));
        self.age.setStringValue(&NSString::from_str(age.as_deref().unwrap_or("")));
        let age_w = if age.is_some() { fit_width(&self.age) } else { 0.0 };
        self.detail.setStringValue(&NSString::from_str(&h.detail));
        let detail_w = fit_width(&self.detail).min(text_w - age_w);
        self.detail.setFrame(rect(PAD, 29.0, detail_w, 14.0));
        self.age.setFrame(rect(PAD + detail_w, 29.0, age_w, 14.0));
        self.age.setHidden(age.is_none());
        52.0
    }

    /// Desk Status from `y`; where the next block starts.
    fn layout_desk(&self, h: &Header, y: f64) -> f64 {
        self.desk_head.setFrame(rect(PAD, y, W - 2.0 * PAD, HEAD_H));
        let top = y + HEAD_H + HEAD_GAP;
        let track_h = SEG_H + 2.0 * SEG_INSET;
        self.desk_track.setFrame(rect(PAD, top, 3.0 * SEG_W + 2.0 * SEG_INSET, track_h));
        let current = h.desk.current.as_deref();
        for (i, s) in self.segments.iter().enumerate() {
            let x = PAD + SEG_INSET + i as f64 * SEG_W;
            let on = current == Some(s.word);
            let (fill, ink) = desk_colors(s.word);
            s.back.setFrame(rect(x, top + SEG_INSET, SEG_W, SEG_H));
            s.back.setFillColor(&srgb(fill).colorWithAlphaComponent(if h.desk.pending { 0.55 } else { 1.0 }));
            s.back.setHidden(!on);
            s.text.setFrame(rect(x, top + SEG_INSET + 4.0, SEG_W, 15.0));
            let color = if on {
                srgb(ink)
            } else if current.is_some() {
                NSColor::secondaryLabelColor()
            } else {
                NSColor::tertiaryLabelColor()
            };
            s.text.setTextColor(Some(&color));
            s.hit.setFrame(rect(x, top + SEG_INSET, SEG_W, SEG_H));
            // The lit one, an unconfirmed press, or no server: nothing to do.
            s.hit.setEnabled(current.is_some() && !on && !h.desk.pending);
        }
        let note_y = top + track_h + 5.0;
        self.desk_note.setStringValue(&NSString::from_str(h.desk.note));
        self.desk_note.setFrame(rect(PAD, note_y, W - 2.0 * PAD, 14.0));
        note_y + 14.0 + 8.0
    }

    /// The waiting chats from `y`, or nothing; where the next block starts.
    fn layout_chats(&self, h: &Header, y: f64) -> f64 {
        let any = !h.chats.is_empty();
        self.chats_line.setHidden(!any);
        self.chats_head.setHidden(!any);
        let mut y = y;
        if any {
            self.chats_line.setFrame(rect(PAD, y, W - 2.0 * PAD, 1.0));
            y += 8.0;
            self.chats_head.setFrame(rect(PAD, y, W - 2.0 * PAD, HEAD_H));
            y += HEAD_H + HEAD_GAP;
        }
        let card_w = W - 2.0 * PAD + 4.0;
        for (i, c) in self.chats.iter().enumerate() {
            let Some(data) = h.chats.get(i) else {
                for v in [&*c.card as &NSView, &c.badge, &c.initials, &c.meta, &c.title, &c.hide_text, &c.hide] {
                    v.setHidden(true);
                }
                continue;
            };
            let x = PAD - 2.0;
            c.card.setFrame(rect(x, y, card_w, CARD_H));
            c.badge.setFrame(rect(x + 7.0, y + (CARD_H - BADGE) / 2.0, BADGE, BADGE));
            c.initials.setStringValue(&NSString::from_str(&data.initials));
            c.initials.setFrame(rect(x + 3.0, y + (CARD_H - 13.0) / 2.0, BADGE + 8.0, 13.0));
            let text_x = x + 7.0 + BADGE + 9.0;
            let hide_w = 40.0;
            let text_w = card_w - (text_x - x) - hide_w - 6.0;
            c.meta.setStringValue(&NSString::from_str(&data.meta));
            c.meta.setFrame(rect(text_x, y + 6.0, text_w, 13.0));
            c.title.setStringValue(&NSString::from_str(&data.title));
            c.title.setFrame(rect(text_x, y + 21.0, text_w, 17.0));
            c.hide_text.setFrame(rect(x + card_w - hide_w - 10.0, y + (CARD_H - 14.0) / 2.0, hide_w, 14.0));
            c.hide.setFrame(rect(x + card_w - hide_w - 14.0, y, hide_w + 14.0, CARD_H));
            for v in [&*c.card as &NSView, &c.badge, &c.initials, &c.meta, &c.title, &c.hide_text, &c.hide] {
                v.setHidden(false);
            }
            y += CARD_H + CARD_GAP;
        }
        match h.view_all() {
            Some(text) => {
                self.view_all_text.setStringValue(&NSString::from_str(&text));
                let w = fit_width(&self.view_all_text);
                self.view_all_text.setFrame(rect(PAD, y + 2.0, w, 15.0));
                self.view_all.setFrame(rect(PAD, y, w, 19.0));
                self.view_all_text.setHidden(false);
                self.view_all.setHidden(false);
                y += 19.0 + 6.0;
            }
            None => {
                self.view_all_text.setHidden(true);
                self.view_all.setHidden(true);
                if any {
                    y += 2.0;
                }
            }
        }
        y
    }

    /// The account rows from `y`; their bottom.
    fn layout_rows(&self, h: &Header, y: f64) -> f64 {
        self.usage_line.setFrame(rect(PAD, y, W - 2.0 * PAD, 1.0));
        let mut y = y + 8.0;
        self.usage_head.setFrame(rect(PAD, y, W - 2.0 * PAD, HEAD_H));
        y += HEAD_H + HEAD_GAP;
        let bar_x = PAD + NAME_W + 8.0;
        let bar_w = W - PAD - VALUE_W - 8.0 - bar_x;
        for (i, r) in self.rows.iter().enumerate() {
            let Some(data) = h.rows.get(i) else {
                for v in [&*r.name as &NSView, &r.dot, &r.track, &r.fill, &r.tick, &r.value] {
                    v.setHidden(true);
                }
                continue;
            };
            let mid = y + ROW_H / 2.0;
            r.name.setStringValue(&NSString::from_str(&data.label));
            let name_w = fit_width(&r.name).min(NAME_W - if data.in_use { 9.0 } else { 0.0 });
            r.name.setFrame(rect(PAD, mid - 8.5, name_w, 17.0));
            r.dot.setFrame(rect(PAD + name_w + 2.0, mid - 2.5, 5.0, 5.0));
            r.dot.setHidden(!data.in_use);
            r.track.setFrame(rect(bar_x, mid - BAR_H / 2.0, bar_w, BAR_H));
            // A sliver under 1 % still reads as "some", as on the board.
            let fill_w = if data.frac > 0.0 { (bar_w * data.frac).max(BAR_H) } else { 0.0 };
            r.fill.setFrame(rect(bar_x, mid - BAR_H / 2.0, fill_w, BAR_H));
            r.fill.setHidden(fill_w == 0.0);
            match data.tick {
                Some(t) => {
                    r.tick.setFrame(rect(bar_x + (bar_w * t - 1.0).clamp(0.0, bar_w - 2.0), mid - 5.5, 2.0, 11.0));
                    r.tick.setHidden(false);
                }
                None => r.tick.setHidden(true),
            }
            r.value.setStringValue(&NSString::from_str(&data.value));
            r.value.setFrame(rect(W - PAD - VALUE_W, mid - 8.5, VALUE_W, 17.0));
            let ink = if data.stale { NSColor::tertiaryLabelColor() } else { NSColor::labelColor() };
            r.value.setTextColor(Some(&ink));
            for v in [&*r.name as &NSView, &r.track, &r.value] {
                v.setHidden(false);
            }
            y += ROW_H;
        }
        self.no_rows.setHidden(!h.rows.is_empty());
        if h.rows.is_empty() {
            self.no_rows.setFrame(rect(PAD, y, W - 2.0 * PAD, 14.0));
            y += 14.0;
        }
        y
    }

    /// Lay out the footer from `top` (its line); its bottom.
    fn layout_footer(&self, h: &Header, top: f64, dark: bool) -> f64 {
        self.line.setFrame(rect(PAD, top, W - 2.0 * PAD, 1.0));
        let row = top + 1.0 + FOOT_PAD;
        let mid = row + FOOT_ROW / 2.0;
        let open = self.open.frame().size;
        // Its bezel fills its frame: its edge lines up with the meters.
        self.open.setFrameOrigin(NSPoint::new(PAD, (mid - open.height / 2.0).round()));
        // Right to left from Quit, whose glyph sits under the reload one.
        let mut glyph_x = W - ICON_INSET - ICON;
        let pad = (HIT - ICON) / 2.0;
        let mut place = |b: &HoverButton, shown: bool| {
            b.setHidden(!shown);
            if shown {
                b.setFrame(rect(glyph_x - pad, mid - HIT / 2.0, HIT, HIT));
                glyph_x -= HIT + 4.0;
            }
        };
        place(&self.quit, true);
        place(&self.settings, true);
        place(&self.chime, true);
        place(&self.update, h.update.is_some());
        // The speaker shows the state; the tooltip says what a click does.
        let [on, off] = &self.chime_icons;
        if h.chime {
            self.chime.show(on.as_deref(), CHIME_OFF_TIP);
        } else {
            self.chime.show(off.as_deref(), CHIME_ON_TIP);
        }
        // A stale highlight (the menu closed under the pointer) clears here.
        for b in [&self.reload, &self.update, &self.chime, &self.settings, &self.quit] {
            b.tint();
        }
        if let Some(v) = &h.update {
            self.update.setToolTip(Some(&NSString::from_str(&v.label())));
            let f = self.update.frame();
            let glyph_right = f.origin.x + pad + ICON;
            self.update_dot.setFrame(rect(glyph_right - 3.0, f.origin.y + pad - 3.0, 6.0, 6.0));
            self.update_dot.setFillColor(&accent_color(dark));
        }
        self.update_dot.setHidden(h.update.is_none());
        row + FOOT_ROW + FOOT_PAD
    }

    /// Render the panel (body over footer, as with no native items between
    /// them) as a PNG on a menu-like background, in light or dark mode (the
    /// `tray_header` example; reviews without opening the menu). It takes
    /// the views out of their menu items, so it consumes the header: never
    /// for the one in the tray.
    pub fn preview_png(mut self, h: &Header, dark: bool) -> Option<Vec<u8>> {
        // SAFETY: AppKit's appearance name constants, read on the main thread.
        let name = unsafe {
            if dark {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            }
        };
        let appearance = NSAppearance::appearanceNamed(name)?;
        self.view.setAppearance(Some(&appearance));
        self.foot_view.setAppearance(Some(&appearance));
        self.shown = None;
        self.update(h);
        let (body, foot) = (self.view.frame().size.height, self.foot_view.frame().size.height);
        let mtm = MainThreadMarker::from(&*self.view);
        let back = bar(mtm, 0.0, &srgb(if dark { 0x2b2b2d } else { 0xececec }));
        back.setContentViewMargins(NSSize::new(0.0, 0.0));
        back.setFrame(rect(0.0, 0.0, W, body + foot));
        back.setAppearance(Some(&appearance));
        let panel = HeaderView::new(mtm, rect(0.0, 0.0, W, body + foot));
        self.item.setView(None);
        self.foot_item.setView(None);
        self.view.setFrameOrigin(NSPoint::new(0.0, 0.0));
        self.foot_view.setFrameOrigin(NSPoint::new(0.0, body));
        panel.addSubview(&self.view);
        panel.addSubview(&self.foot_view);
        back.setContentView(Some(&panel));
        let bounds = back.bounds();
        let rep = back.bitmapImageRepForCachingDisplayInRect(bounds)?;
        back.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
        let props = objc2_foundation::NSDictionary::new();
        // SAFETY: an empty properties dictionary is valid for PNG.
        let data =
            unsafe { rep.representationUsingType_properties(objc2_app_kit::NSBitmapImageFileType::PNG, &props) }?;
        Some(data.to_vec())
    }
}
