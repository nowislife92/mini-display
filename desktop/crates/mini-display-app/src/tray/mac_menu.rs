//! One anchored status panel for each account, with a shared body and footer style.
//! Click targets carry stable account identities across reorder and relaunch.
use mini_display_core::usage::Provider;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Mutex;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{
    define_class, msg_send, sel, AnyThread, DefinedClass, DowncastTarget, MainThreadMarker, MainThreadOnly, Message,
};
use objc2_app_kit::{
    NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSBox, NSBoxType, NSButton,
    NSCellImagePosition, NSColor, NSFont, NSFontWeightRegular, NSFontWeightSemibold, NSImage, NSImageView,
    NSLineBreakMode, NSTextAlignment, NSTextField, NSTitlePosition, NSView,
};
use objc2_foundation::{NSArray, NSData, NSPoint, NSRect, NSSize, NSString};

use super::header::Header;
use crate::ui::overview::RefreshState;
use crate::ui::theme::Theme;

/// The panel's width; the menu grows to fit it.
const W: f64 = 330.0;
/// What a click in the panel asks the tray to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// One of the displayed profiles.
    Profile(crate::Page),
    /// Open the waiting chat in Orca.
    Orca,
    /// The reload button: check usage now.
    Refresh,
    /// Open Mini Display on Usage.
    Open,
    /// The gear: the window on the Settings page.
    Settings,
    /// The power icon: quit.
    Quit,
    /// The speaker: mute, or sounds back on.
    Mute(crate::mute::Choice),
    /// A Desk Status button: `here`, `phone` or `away`.
    Desk(&'static str),
}

/// Clicks not yet taken by the tray.
static ACTIONS: Mutex<Vec<Action>> = Mutex::new(Vec::new());
/// Drain clicks once per tray tick.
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
const HIT: f64 = 28.0;

#[derive(Default)]
struct Contents {
    // Snapshots are cheap. Attaching a new tree of AppKit controls to a
    // hidden window registers appearance dependencies even when never shown.
    latest: RefCell<Option<Header>>,
    drawn_dark: Cell<Option<bool>>,
    muted: Cell<bool>,
    artwork: RefCell<HashMap<Vec<u8>, Retained<NSImage>>>,
}

define_class!(
    /// A flipped view (y grows down, like the layout below), and its buttons'
    /// target. The panel tracks each button in its flipped coordinates. Buttons that
    /// open the window or quit close the menu first; the rest keep it open,
    /// to show what changed.
    #[unsafe(super(NSView))]
    #[name = "MiniDisplayMenuHeader"]
    #[ivars = Contents]
    struct HeaderView;

    impl HeaderView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(preparePanel:footer:))]
        fn prepare_panel(&self, panel: &AnyObject, foot: &HeaderView) {
            self.prepare(panel, foot);
        }

        #[unsafe(method(refresh:))]
        fn refresh(&self, _sender: Option<&AnyObject>) {
            // SAFETY: the panel owns this footer view on the main thread.
            unsafe { md_panel_spin(self) };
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

        #[unsafe(method(mute:))]
        fn mute(&self, sender: &NSButton) {
            use crate::mute::Choice;
            let choice = if self.ivars().muted.get() {
                Some(Choice::Off)
            } else {
                // SAFETY: the menu runs on the main thread and returns when it closes.
                Choice::from_menu(unsafe { md_panel_mute_menu(sender) })
            };
            if let Some(choice) = choice {
                self.ask(Action::Mute(choice), false);
            }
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

        #[unsafe(method(profile:))]
        fn profile(&self,sender:&NSButton){
            self.ask(Action::Profile(crate::Page::Detail(sender.tag() as u64)),true);
        }
        #[unsafe(method(orca:))]
        fn orca(&self,_sender:Option<&AnyObject>){self.ask(Action::Orca,true);}
    }
);

impl HeaderView {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        // SAFETY: NSView's designated initializer, on a fresh allocation of a
        // subclass with its Rust state already initialized.
        let this = Self::alloc(mtm).set_ivars(Contents::default());
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    fn prepare(&self, panel: &AnyObject, foot: &HeaderView) {
        let state = self.ivars();
        let dark = is_dark(self);
        if state.drawn_dark.get() != Some(dark) {
            if let Some(header) = state.latest.borrow().as_ref() {
                MenuHeader::draw(panel, self, foot, header, dark);
                state.drawn_dark.set(Some(dark));
            }
        }
    }

    /// Queue `action` for the tray, closing the menu first when it opens
    /// the window or quits.
    fn ask(&self, action: Action, close: bool) {
        ACTIONS.lock().unwrap_or_else(|e| e.into_inner()).push(action);
        super::event_loop::wake();
        if close {
            // SAFETY: The sender is alive throughout this action, on the AppKit thread.
            unsafe { md_panel_close(self) };
        }
    }
}

unsafe extern "C" {
    fn md_panel_create(button: *const AnyObject, body: *const HeaderView, foot: *const HeaderView) -> *mut AnyObject;
    fn md_panel_curve(
        view: *const HeaderView,
        frame: NSRect,
        points: *const NSPoint,
        count: usize,
        projection: *const NSPoint,
        dark: bool,
    );
    fn md_panel_layout(panel: *const AnyObject, spinning: bool);
    fn md_panel_desk(panel: *const AnyObject, selection: *const HeaderView, frame: NSRect);
    /// The picked row, or -1.
    fn md_panel_mute_menu(button: *const NSButton) -> i32;
    fn md_panel_spin(origin: *const HeaderView);
    fn md_panel_close(origin: *const HeaderView);
    fn md_panel_detach(panel: *const AnyObject);
}

/// Owned by the same main-thread tray instance as its anchor.
pub struct MenuHeader {
    panel: Retained<AnyObject>,
    view: Retained<HeaderView>,
    foot_view: Retained<HeaderView>,
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

// AppKit on macOS 27 keeps per-attachment key-value dependencies on the
// window. Reuse attached controls by kind and preserve their paint order.
// Normally only values change, so setSubviews: isn't called at all.
struct DrawPass<'a> {
    parent: &'a HeaderView,
    available: RefCell<Vec<Retained<NSView>>>,
    ordered: RefCell<Vec<Retained<NSView>>>,
}

impl<'a> DrawPass<'a> {
    fn new(parent: &'a HeaderView) -> Self {
        let mut available: Vec<_> = parent.subviews().iter().collect();
        available.reverse();
        Self { parent, available: RefCell::new(available), ordered: RefCell::default() }
    }

    fn reuse<T: DowncastTarget>(&self, make: impl FnOnce() -> Retained<T>) -> Retained<T> {
        let mut pool = self.available.borrow_mut();
        if let Some(i) = pool.iter().rposition(|v| v.downcast_ref::<T>().is_some()) {
            return pool.remove(i).downcast().expect("matched native control");
        }
        drop(pool);
        make()
    }

    fn add(&self, child: &NSView) {
        if child.isHidden() {
            child.setHidden(false);
        }
        self.ordered.borrow_mut().push(child.retain());
    }

    fn finish(&self) {
        // A waiting chat can vanish and return often. Park unused slots
        // without detaching them, clearing their text, art and actions.
        // Capacity tracks the largest simultaneous layout, never the number
        // of updates. Hidden slots follow the visible controls in paint order.
        let mut next = self.ordered.borrow_mut();
        for spare in self.available.borrow_mut().drain(..).rev() {
            if !spare.isHidden() {
                spare.setHidden(true);
                if let Some(label) = spare.downcast_ref::<NSTextField>() {
                    label.setStringValue(&NSString::from_str(""));
                } else if let Some(art) = spare.downcast_ref::<NSImageView>() {
                    art.setImage(None);
                } else if let Some(button) = spare.downcast_ref::<NSButton>() {
                    button.setEnabled(false);
                    button.setToolTip(None);
                    // SAFETY: no selector will be sent while the slot is unused.
                    unsafe { button.setAction(None) };
                }
            }
            next.push(spare);
        }
        let old = self.parent.subviews();
        if old.len() != next.len() || old.iter().zip(next.iter()).any(|(a, b)| !std::ptr::eq(&*a, &**b)) {
            self.parent.setSubviews(&NSArray::from_retained_slice(&next));
        }
    }

    fn image(&self, frame: NSRect) -> Retained<NSImageView> {
        let v = self.reuse(|| NSImageView::initWithFrame(NSImageView::alloc(self.parent.mtm()), frame));
        v.setFrame(frame);
        v.setContentTintColor(None);
        v
    }
}

fn label(parent: &DrawPass, font: &NSFont, color: &NSColor) -> Retained<NSTextField> {
    let l = parent.reuse(|| NSTextField::labelWithString(&NSString::from_str(""), parent.parent.mtm()));
    l.setAlignment(NSTextAlignment::Left);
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
fn bar(parent: &DrawPass, radius: f64, color: &NSColor) -> Retained<NSBox> {
    let b = parent.reuse(|| NSBox::initWithFrame(NSBox::alloc(parent.parent.mtm()), rect(0.0, 0.0, 1.0, 1.0)));
    b.setBoxType(NSBoxType::Custom);
    b.setTitlePosition(NSTitlePosition::NoTitle);
    b.setBorderWidth(0.0);
    b.setCornerRadius(radius);
    b.setFillColor(color);
    b
}

/// An invisible button over a drawn control: it takes the clicks and draws
/// nothing (the views under it are the look).
fn hit(pass: &DrawPass, action: objc2::runtime::Sel) -> Retained<NSButton> {
    // SAFETY: the parent outlives its controls and implements each selector.
    let b = pass.reuse(|| unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(""),
            Some(pass.parent),
            Some(action),
            pass.parent.mtm(),
        )
    });
    // A chat may now occupy an account's slot, or vice versa.
    if b.action() != Some(action) {
        // SAFETY: all of the selectors above are implemented by HeaderView.
        unsafe { b.setAction(Some(action)) };
        b.setEnabled(true);
    }
    b.setBordered(false);
    b.setTransparent(true);
    b
}

fn srgb(rgb: u32) -> Retained<NSColor> {
    let c = |shift: u32| f64::from((rgb >> shift) & 0xff) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(c(16), c(8), c(0), 1.0)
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

/// Fixed artwork only. Account names, percentages and project icons never
/// enter this cache. Keep the images on the AppKit thread.
#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum Asset {
    PanelMark,
    PanelIcon(&'static str),
    StatusMark { connected: bool },
    StatusProvider(Provider),
}

impl Asset {
    fn image(self) -> Option<Retained<NSImage>> {
        thread_local! {
            static IMAGES: RefCell<HashMap<Asset, Retained<NSImage>>> = RefCell::default();
        }
        IMAGES.with(|images| {
            if let Some(img) = images.borrow().get(&self) {
                return Some(img.clone());
            }
            let image = self.load()?;
            images.borrow_mut().insert(self, image.clone());
            Some(image)
        })
    }

    fn load(self) -> Option<Retained<NSImage>> {
        let trimmed_image = |pixels: &[u8], width| {
            let (data, w, h) = trimmed(pixels, width)?;
            image_from_rgba(&data, w, h, NSSize::new(w as f64 / 2., h as f64 / 2.))
        };
        match self {
            Self::PanelMark => {
                let pixels = mark_rgba(true, "23 21 56 56");
                let image = image_from_rgba(&pixels, GLYPH_PX as usize, GLYPH_PX as usize, NSSize::new(18., 18.))?;
                image.setTemplate(true);
                Some(image)
            }
            Self::PanelIcon(name) => {
                let size = if matches!(name, "claude" | "codex" | "copilot") { 14. } else { ICON };
                template_image(name, size, NSSize::new(size, size), (0., 0.))
            }
            Self::StatusMark { connected } => trimmed_image(&glyph_rgba(connected), GLYPH_PX as usize),
            Self::StatusProvider(provider) => {
                let size = super::menubar::MARK_SIZE.into();
                let name = provider.icon();
                let pix = render_mark(name, size, NSSize::new(size, size), (0., 0.))?;
                trimmed_image(pix.data(), pix.width() as usize)
            }
        }
    }
}

fn template_image(name: &str, size: f64, frame: NSSize, origin: (f32, f32)) -> Option<Retained<NSImage>> {
    let pixmap = render_mark(name, size, frame, origin)?;
    // Templates use only coverage, leaving appearance and selection to AppKit.
    let rgba: Vec<u8> = pixmap.data().as_chunks::<4>().0.iter().flat_map(|p| [0, 0, 0, p[3]]).collect();
    let image = image_from_rgba(&rgba, pixmap.width() as usize, pixmap.height() as usize, frame)?;
    image.setTemplate(true);
    Some(image)
}

fn render_mark(name: &str, size: f64, frame: NSSize, origin: (f32, f32)) -> Option<resvg::tiny_skia::Pixmap> {
    use resvg::{tiny_skia, usvg};
    let svg = crate::ui::Assets::get(&format!("icons/{name}.svg"))?;
    let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new((frame.width * 2.) as u32, (frame.height * 2.) as u32)?;
    let scale = size as f32 * 2. / tree.size().width();
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(origin.0 * 2., origin.1 * 2.);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some(pixmap)
}

/// The view's appearance is a dark one.
fn is_dark(view: &NSView) -> bool {
    // SAFETY: AppKit's appearance name constants, read on the main thread.
    let (aqua, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    let names = NSArray::from_slice(&[aqua, dark]);
    view.effectiveAppearance().bestMatchFromAppearancesWithNames(&names).is_some_and(|n| &*n == dark)
}

impl Drop for MenuHeader {
    fn drop(&mut self) {
        // SAFETY: Drop removes event monitors while the panel still owns its views.
        unsafe { md_panel_detach(&*self.panel) };
    }
}

/// The Mini Display mark when no accounts are selected or available.
pub fn glyph_rgba(connected: bool) -> Vec<u8> {
    mark_rgba(connected, "14 14 72 72")
}
fn mark_rgba(connected: bool, bounds: &str) -> Vec<u8> {
    const PX: u32 = GLYPH_PX;
    let outline = if connected { "1" } else { "0.4" };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{PX}" height="{PX}" viewBox="{bounds}"><defs><mask id="m"><rect width="100" height="100" fill="white"/><circle cx="69" cy="31" r="13.5" fill="black"/></mask></defs><rect x="28" y="28" width="44" height="44" rx="11" fill="none" stroke="black" stroke-width="7" opacity="{outline}" mask="url(#m)"/><circle cx="69" cy="31" r="8.5" fill="black"/></svg>"#
    );
    template(svg.as_bytes())
}
fn template(svg: &[u8]) -> Vec<u8> {
    use resvg::{tiny_skia, usvg};
    const PX: u32 = GLYPH_PX;
    let mut rgba = vec![0u8; (PX * PX * 4) as usize];
    let Ok(tree) = usvg::Tree::from_data(svg, &usvg::Options::default()) else { return rgba };
    let Some(mut pixmap) = tiny_skia::Pixmap::new(PX, PX) else { return rgba };
    let scale = PX as f32 / tree.size().width();
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    // A template only uses the alpha (tiny-skia's colour is premultiplied).
    for (out, p) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(pixmap.data().as_chunks::<4>().0) {
        *out = [0, 0, 0, p[3]];
    }
    rgba
}

/// The glyph's side in pixels ([`glyph_rgba`]).
pub const GLYPH_PX: u32 = 36;

impl MenuHeader {
    /// Anchor a single native window below this status item.
    pub fn install(tray: &tray_icon::TrayIcon) -> Self {
        let mtm = MainThreadMarker::new().expect("the status panel is built on the main thread");
        let button = tray.ns_status_item().and_then(|item| item.button(mtm)).expect("status item button");
        let view = HeaderView::new(mtm, rect(0., 0., W, 100.));
        let foot_view = HeaderView::new(mtm, rect(0., 0., W, 86.));
        // SAFETY: AppKit objects stay on this thread. The bridge returns a
        // retained NSPanel that owns both views and references its anchor weakly.
        let panel =
            unsafe { Retained::from_raw(md_panel_create(Retained::as_ptr(&button).cast(), &*view, &*foot_view)) }
                .expect("status panel");
        Self { panel, view, foot_view }
    }

    /// Each NSStatusItem owns its own panel. There is no shared current
    /// selection that could change between opening and clicking a row.
    pub fn update(&mut self, h: &Header) {
        let state = self.view.ivars();
        if state.latest.borrow().as_ref() != Some(h) {
            state.latest.replace(Some(h.clone()));
            state.drawn_dark.set(None);
        }
        // SAFETY: md_panel_create returns an MDStatusPanel owned by this header.
        let visible: bool = unsafe { msg_send![&*self.panel, isVisible] };
        if visible {
            // AppKit calls preparePanel:footer: on release with the latest state.
            let tracking: bool = unsafe { msg_send![&*self.panel, trackingButton] };
            if tracking {
                return;
            }
            self.view.prepare(&self.panel, &self.foot_view);
        }
    }

    fn draw(panel: &AnyObject, body: &HeaderView, footer: &HeaderView, h: &Header, dark: bool) {
        let t = if dark { Theme::dark() } else { Theme::light() };
        let mtm = MainThreadMarker::from(body);
        let view = &DrawPass::new(body);
        let foot = &DrawPass::new(footer);
        // The native menu material can show saturated windows through
        // unselected rows. Paint both sections before adding controls.
        let base = srgb(if dark { 0x1e1e21 } else { 0xfafafb });
        let backing = bar(view, 0., &base);
        view.add(&backing);
        let footer_backing = bar(foot, 0., &base);
        footer_backing.setFrame(footer.bounds());
        foot.add(&footer_backing);
        let rect_in = |parent: &DrawPass, frame: NSRect, radius: f64, color: gpui::Rgba| {
            let b = bar(parent, radius, &rgba_color(color));
            b.setFrame(frame);
            parent.add(&b);
        };
        let text =
            |parent: &DrawPass, frame: NSRect, s: &str, sz: f64, strong: bool, color: gpui::Rgba, right: bool| {
                // SAFETY: read the AppKit font constants on its main thread.
                let weight = unsafe {
                    if strong {
                        NSFontWeightSemibold
                    } else {
                        NSFontWeightRegular
                    }
                };
                let l = label(parent, &NSFont::systemFontOfSize_weight(sz, weight), &rgba_color(color));
                l.setStringValue(&NSString::from_str(s));
                l.setFrame(frame);
                if right {
                    l.setAlignment(NSTextAlignment::Right);
                }
                parent.add(&l);
            };
        let action = |parent: &DrawPass, frame: NSRect, sel: objc2::runtime::Sel, description: &str| {
            let b = hit(parent, sel);
            b.setFrame(frame);
            b.setToolTip(Some(&NSString::from_str(description)));
            parent.add(&b);
            b
        };
        let mark = view.image(rect(14., 14., 18., 18.));
        mark.setImage(Asset::PanelMark.image().as_deref());
        mark.setContentTintColor(Some(&rgba_color(t.text)));
        view.add(&mark);
        text(view, rect(39., 14., 145., 20.), "Mini Display", 14., true, t.text, false);
        let state = if h.connected {
            if h.usb {
                "Board on USB"
            } else if h.lan {
                "Board on Wi-Fi"
            } else {
                "Board on Bluetooth"
            }
        } else {
            "Board disconnected"
        };
        let state_l = label(view, &NSFont::systemFontOfSize(12.), &rgba_color(t.dim));
        state_l.setStringValue(&NSString::from_str(state));
        let width = fit_width(&state_l).min(145.);
        state_l.setFrame(rect(W - 14. - width, 15., width, 18.));
        view.add(&state_l);
        rect_in(view, rect(W - 26. - width, 19., 7., 7.), 3.5, t.dim);
        let mut y = 46.;
        if !h.chats.is_empty() {
            text(view, rect(14., y, 210., 17.), "WAITING FOR YOU", 10.5, true, t.dim, false);
            text(view, rect(W - 59., y, 45., 17.), &h.chats.len().to_string(), 11., true, t.dim, true);
            y += 20.;
        }
        let mut artwork = body.ivars().artwork.borrow_mut();
        artwork.retain(|png, _| h.chats.iter().any(|c| c.icon.as_deref() == Some(png.as_slice())));
        for (i, c) in h.chats.iter().enumerate() {
            rect_in(view, rect(13., y + 24., 6., 6.), 3., t.brand);
            let bounds = rect(26., y + 14., 26., 26.);
            if let Some(image) = c.icon.as_deref().and_then(|png| {
                if let Some(img) = artwork.get(png) {
                    return Some(img.clone());
                }
                let img = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png))?;
                artwork.insert(png.to_vec(), img.clone());
                Some(img)
            }) {
                let art = view.image(bounds);
                art.setImage(Some(&image));
                view.add(&art);
            } else {
                rect_in(view, bounds, 7., t.selected);
                text(view, rect(30., y + 19., 22., 17.), &c.initials, 11., true, t.dim, false);
            }
            text(view, rect(60., y + 7., W - 76., 17.), &c.meta, 11.5, false, t.dim, false);
            let age = label(view, &NSFont::systemFontOfSize(11.5), &rgba_color(t.dim));
            age.setStringValue(&NSString::from_str(&c.age));
            let width = fit_width(&age).min(80.);
            age.setFrame(rect(W - 14. - width, y + 26., width, 18.));
            view.add(&age);
            text(view, rect(60., y + 25., W - 82. - width, 20.), &c.title, 13., true, t.text, false);
            let chat = action(view, rect(5., y, W - 10., 55.), sel!(orca:), "Open in Orca");
            chat.setTag(-1 - i as isize);
            y += 55.;
        }
        if !h.chats.is_empty() {
            y += 8.;
        }
        for r in h.display_rows() {
            let selected = h.focus == Some(r.page);
            let metered = r.metered;
            let (x, height, top) = (
                14.,
                if !metered {
                    if r.metrics.caption.is_empty() {
                        42.
                    } else {
                        60.
                    }
                } else if selected {
                    180.
                } else {
                    75.
                },
                10.,
            );
            if selected {
                rect_in(view, rect(5., y, W - 10., height), 10., gpui::rgb(if dark { 0x2f2f34 } else { 0xefeff2 }));
            }
            let colors = t.usage(r.metrics.state);
            let ink = if r.stale { t.dim } else { colors.number };
            let mark = view.image(rect(x, y + top + 1., 15., 15.));
            mark.setImage(Asset::PanelIcon(r.provider.icon()).image().as_deref());
            mark.setContentTintColor(Some(&rgba_color(t.text)));
            view.add(&mark);
            let name = label(
                view,
                &NSFont::systemFontOfSize_weight(13.5, unsafe { NSFontWeightSemibold }),
                &rgba_color(t.text),
            );
            name.setStringValue(&NSString::from_str(&r.label));
            let name_y = y + top;
            let chip = r.plan.as_ref().map(|plan| {
                let l = label(
                    view,
                    &NSFont::systemFontOfSize_weight(10.5, unsafe { NSFontWeightSemibold }),
                    &rgba_color(if selected { t.text } else { t.dim }),
                );
                l.setStringValue(&NSString::from_str(plan));
                let w = fit_width(&l).min(68.) + 8.;
                (l, w)
            });
            let chip_space = chip.as_ref().map_or(0., |(_, w)| w + 6.);
            let title_w = fit_width(&name).min(191. - chip_space - if r.in_use { 44. } else { 0. });
            name.setFrame(rect(x + 20., name_y, title_w, 19.));
            view.add(&name);
            let mut after = x + 20. + title_w + 6.;
            if let Some((chip, w)) = chip {
                rect_in(view, rect(after, name_y, w, 17.), 5., if selected { t.meter_track } else { t.selected });
                chip.setFrame(rect(after + 4., name_y + 1., w - 8., 16.));
                view.add(&chip);
                after += w + 6.;
            }
            if r.in_use {
                text(view, rect(after, name_y + 1., 42., 18.), "in use", 11.5, false, t.dim, false)
            }
            let (number, unit) = r.value.split_once(' ').unwrap_or((&r.value, ""));
            let extra = match unit {
                "used" => 31.,
                "left" => 23.,
                _ => 0.,
            };
            text(view, rect(W - x - extra - 79., y + top, 79., 27.), number, 15., true, ink, true);
            if extra > 0. {
                text(view, rect(W - x - extra, y + top + 1., extra, 17.), unit, 11.5, false, t.dim, true);
            }
            if !metered {
                if !r.metrics.caption.is_empty() {
                    text(view, rect(x, y + 31., W - 2. * x, 18.), &r.metrics.caption, 11.5, false, t.dim, false);
                }
            } else {
                let bar_y = y + 36.;
                let width = W - 2. * x;
                let track = gpui::rgb(if dark { 0x38383d } else { 0xe2e2e6 });
                rect_in(view, rect(x, bar_y, width, 6.), 3., track);
                if r.frac > 0. {
                    rect_in(view, rect(x, bar_y, width * r.frac, 6.), 3., colors.fill);
                }
                if let Some(fable) = r.metrics.fable {
                    let w = width * fable;
                    if w > 0. {
                        let purple = gpui::rgb(crate::metrics::FABLE_INK);
                        rect_in(view, rect(x, bar_y, w, 6.), 3., purple);
                        if fable < r.frac && w > 3. {
                            rect_in(view, rect(x + w - 3., bar_y, 3., 6.), 0., purple);
                        }
                    }
                    rect_in(view, rect(x + width * 0.5, bar_y - 1., 1., 8.), 0., t.mark);
                }
                if let Some(at) = r.tick {
                    rect_in(view, rect((x + (width - 2.) * at).round(), bar_y - 2., 2., 10.), 1., t.meter_ink);
                }
                let bottom = bar_y + 12.;
                let caption = if selected { &r.metrics.brief } else { &r.metrics.caption };
                let forecast_color = if r.stale { t.dim } else { t.usage(r.metrics.caption_state).caption };
                let reset = label(view, &NSFont::systemFontOfSize(11.5), &rgba_color(t.dim));
                reset.setStringValue(&NSString::from_str(&r.reset));
                let reset_w = fit_width(&reset).min(119.);
                reset.setFrame(rect(x, bottom, reset_w, 18.));
                view.add(&reset);
                text(
                    view,
                    rect(x + reset_w + 3., bottom, width - reset_w - 3., 18.),
                    caption,
                    11.5,
                    false,
                    forecast_color,
                    true,
                );
                if selected {
                    let m = &r.metrics;
                    let line = &m.curve;
                    let plot = view.reuse(|| HeaderView::new(mtm, rect(0., 0., width, 46.)));
                    plot.setFrame(rect(x, bottom + 24., width, 46.));
                    view.add(&plot);
                    // SAFETY: NSPoint is a pair of doubles on macOS. The view copies
                    // both arrays before returning and AppKit retains it on this thread.
                    unsafe {
                        md_panel_curve(
                            &*plot,
                            plot.bounds(),
                            line.points.as_ptr().cast(),
                            line.points.len(),
                            line.projection.as_ref().map_or(std::ptr::null(), |p| p.as_ptr().cast()),
                            dark,
                        )
                    };
                    let value_ink = if r.stale { t.dim } else { colors.number };
                    let cell_w = (width - 12.) / 3.;
                    for (i, (title, value, color)) in
                        [("Pace", &m.pace, value_ink), ("Runs out", &m.out, value_ink), ("Burn rate", &m.rate, t.text)]
                            .into_iter()
                            .enumerate()
                    {
                        let left = x + i as f64 * (cell_w + 6.);
                        let top = bottom + 78.;
                        rect_in(
                            view,
                            rect(left, top, cell_w, 43.),
                            7.,
                            gpui::rgb(if dark { 0x1e1e21 } else { 0xfafafb }),
                        );
                        text(view, rect(left + 6., top + 4., cell_w - 12., 15.), title, 10.5, false, t.dim, false);
                        text(view, rect(left + 6., top + 19., cell_w - 10., 19.), value, 13., true, color, false);
                    }
                }
            }
            let b = action(view, rect(5., y, W - 10., height), sel!(profile:), &format!("Open {}", r.label));
            if let crate::Page::Detail(id) = r.page {
                b.setTag(id as isize);
            }
            y += height + 8.;
        }
        if h.rows.is_empty() {
            text(view, rect(16., y, 306., 22.), "Waiting for usage", 13., false, t.dim, false);
            y += 32.;
        }
        rect_in(foot, rect(14., 8., 172., 28.), 8., t.selected);
        let choices = [("Here", sel!(deskHere:)), ("Phone", sel!(deskPhone:)), ("Away", sel!(deskAway:))];
        let width = 168. / choices.len() as f64;
        let chosen =
            choices.iter().position(|(word, _)| h.desk.current.as_deref() == Some(word.to_ascii_lowercase().as_str()));
        let labels = |parent: &DrawPass, left: f64, top: f64, ink| {
            for (i, (word, _)) in choices.iter().enumerate() {
                let l = label(parent, &NSFont::systemFontOfSize(12.5), &rgba_color(ink));
                l.setStringValue(&NSString::from_str(word));
                l.setAlignment(NSTextAlignment::Center);
                l.setFrame(rect(left + i as f64 * width, top, width, 18.));
                parent.add(&l);
            }
        };
        labels(foot, 16., 14., t.dim);
        // Move a single mask over the fill and its text so the two never separate.
        let selection = chosen.map(|_| {
            let layer = foot.reuse(|| HeaderView::new(mtm, rect(16., 10., 168., 24.)));
            let pass = DrawPass::new(&layer);
            rect_in(&pass, layer.bounds(), 0., if h.desk.pending { t.dim } else { t.accent });
            labels(&pass, 0., 4., t.accent_ink);
            pass.finish();
            foot.add(&layer);
            layer
        });
        // SAFETY: the footer retains the overlay and all views are on the main thread.
        unsafe {
            md_panel_desk(
                panel,
                selection.as_deref().map_or(std::ptr::null(), std::ptr::from_ref),
                rect(chosen.unwrap_or_default() as f64 * width, 0., width, 24.),
            )
        };
        for (i, (_, sel)) in choices.into_iter().enumerate() {
            action(foot, rect(16. + i as f64 * width, 8., width, 28.), sel, h.desk.note)
                .setEnabled(h.desk.current.is_some() && chosen != Some(i) && !h.desk.pending);
        }
        let refresh = h.refresh_tip();
        let mute = h.mute_tip();
        footer.ivars().muted.set(h.muted.is_some());
        for (i, (icon, desc, selector)) in [
            (if h.muted.is_some() { "volume-x" } else { "volume-2" }, mute.as_str(), sel!(mute:)),
            ("refresh-cw", refresh.as_str(), sel!(refresh:)),
            ("settings", "Settings ⌘,", sel!(settings:)),
            ("power", "Quit ⌘Q", sel!(quit:)),
        ]
        .into_iter()
        .enumerate()
        {
            let b = hit(foot, selector);
            b.setTransparent(false);
            b.setImagePosition(NSCellImagePosition::ImageOnly);
            let description = NSString::from_str(desc);
            b.setToolTip(Some(&description));
            // The description belongs to this button, not the shared icon.
            // SAFETY: NSButton implements NSAccessibility on the main thread.
            unsafe {
                let _: () = msg_send![&*b, setAccessibilityLabel: &*description];
            }
            b.setImage(Asset::PanelIcon(icon).image().as_deref());
            b.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
            b.setFrame(rect(W - 138. + i as f64 * 32., 8., HIT, HIT));
            foot.add(&b);
        }
        text(foot, rect(14., 51., 130., 20.), "Open Mini Display", 12.5, true, t.text, false);
        text(foot, rect(132., 51., W - 146., 20.), &h.usage_age, 12.5, false, t.dim, true);
        action(foot, rect(5., 44., W - 10., 28.), sel!(open:), "Open Mini Display");
        let height = y - 6.;
        backing.setFrame(rect(0., 0., W, height));
        body.setFrameSize(NSSize::new(W, height));
        // SAFETY: see install. The panel owns both freshly updated views.
        view.finish();
        foot.finish();
        unsafe { md_panel_layout(panel, h.refresh == RefreshState::Checking) };
    }
}

/// Keep the native template appearance and the click target active.
pub fn dim_reading(icon: &tray_icon::TrayIcon, stale: bool) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if let Some(button) = icon.ns_status_item().and_then(|item| item.button(mtm)) {
        button.setAlphaValue(if stale { 0.88 } else { 1. });
    }
}

// Remove the transparent inset in the source SVG. Status items get only
// their actual ink and AppKit controls the padding outside the whole group.
fn trimmed(rgba: &[u8], w: usize) -> Option<(Vec<u8>, usize, usize)> {
    let (mut l, mut r, mut t, mut b) = (w, 0, usize::MAX, 0);
    for (i, _) in rgba.as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| p[3] != 0) {
        let (x, y) = (i % w, i / w);
        l = l.min(x);
        r = r.max(x + 1);
        t = t.min(y);
        b = b.max(y + 1);
    }
    if l >= r {
        return None;
    }
    let pixels = rgba.chunks_exact(w * 4).take(b).skip(t).flat_map(|line| line[4 * l..4 * r].iter().copied()).collect();
    Some((pixels, r - l, b - t))
}

fn status_image(icon: &tray_icon::TrayIcon, asset: Asset, title: &str, name: &str, waiting: bool) {
    unsafe extern "C" {
        fn md_status_image(
            item: *const AnyObject,
            mark: *const NSImage,
            title: *const NSString,
            name: *const NSString,
            waiting: bool,
            font_size: f64,
        );
    }
    let Some(item) = icon.ns_status_item() else { return };
    let Some(image) = asset.image() else { return };
    // SAFETY: the tray owns the item on the main thread. The bridge
    // retains the template and all drawing inputs before returning.
    unsafe {
        md_status_image(
            Retained::as_ptr(&item).cast(),
            &*image,
            &*NSString::from_str(title),
            &*NSString::from_str(name),
            waiting,
            super::menubar::NUMBER_SIZE.into(),
        )
    };
}

/// The plain mark occupies the same slot whether or not a chat waits.
pub fn status_mark(icon: &tray_icon::TrayIcon, connected: bool, waiting: bool) {
    status_image(icon, Asset::StatusMark { connected }, "", "Mini Display", waiting);
}

/// Preserve native template tint for both the provider and its value.
pub fn provider(icon: &tray_icon::TrayIcon, provider: Provider, title: &str, label: &str, waiting: bool) {
    status_image(icon, Asset::StatusProvider(provider), title, label, waiting);
}

#[test]
fn provider_marks_have_twelve_points_of_ink_and_fit_their_frame() {
    let frame = NSSize::new(15., 15.);
    for name in ["claude", "codex", "copilot"] {
        let size = super::menubar::MARK_SIZE.into();
        let mark = render_mark(name, size, frame, (0., 0.)).unwrap();
        let padded = render_mark(name, size, NSSize::new(frame.width + 4., frame.height + 4.), (0., 0.)).unwrap();
        let ink = |p: &resvg::tiny_skia::Pixmap| p.pixels().iter().map(|v| u32::from(v.alpha())).sum::<u32>();
        assert_eq!(ink(&mark), ink(&padded), "{name} clipped at its trailing edge");
        let height =
            mark.pixels().chunks_exact(mark.width() as usize).filter(|row| row.iter().any(|v| v.alpha() >= 64)).count();
        let (ink, w, h) = trimmed(mark.data(), mark.width() as usize).unwrap();
        assert!(ink.chunks_exact(w * 4).any(|row| row[3] > 0));
        assert!(ink.chunks_exact(w * 4).any(|row| row[w * 4 - 1] > 0));
        assert!(h >= height);
        assert!((22..=26).contains(&height), "{name} is {height} pixels tall at 2x");
    }
}
