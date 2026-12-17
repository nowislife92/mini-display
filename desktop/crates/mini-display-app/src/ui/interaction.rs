//! Shared interaction states. Motion belongs to a stable element ID, so the
//! tray heartbeat can redraw the page without restarting an animation.
use super::theme::Theme;
use gpui::{div, prelude::*, px, rgb, App, Div, Element, FocusHandle, Rgba, SharedString, Stateful, Window};
use std::{cell::Cell, time::Instant};

unsafe extern "C" {
    fn md_reduce_motion() -> bool;
    fn md_keyboard_focus_color() -> u32;
}

pub(super) fn reduce_motion() -> bool {
    // The native bridge checks for the main thread before querying AppKit.
    unsafe { md_reduce_motion() }
}

fn focus_color() -> Rgba {
    if objc2::MainThreadMarker::new().is_some() {
        // NSColor.keyboardFocusIndicatorColor resolved in sRGB by AppKit.
        gpui::rgba(unsafe { md_keyboard_focus_color() })
    } else {
        // GPUI's test windows run on worker threads without an AppKit display.
        gpui::rgba(0)
    }
}

thread_local! {
    static KEYBOARD: Cell<bool> = const { Cell::new(false) };
    static REVEAL: Cell<bool> = const { Cell::new(false) };
}
pub(super) fn keyboard_mode() -> bool {
    KEYBOARD.get()
}
pub(super) fn input(keyboard: bool, window: &mut Window) {
    REVEAL.set(keyboard);
    if KEYBOARD.replace(keyboard) != keyboard {
        window.refresh();
    }
}

// Keep the visual outline outside the control. It must never affect the
// measured size of a row, switch, field, or segment.
pub(super) fn ring(focus: &FocusHandle, radius: f32) -> impl IntoElement {
    let focus = focus.clone();
    gpui::canvas(
        move |bounds, w, _| {
            let active = keyboard_mode() && focus.is_focused(w);
            if active && REVEAL.replace(false) {
                w.request_autoscroll(bounds.dilate(px(7.)))
            }
            active
        },
        move |bounds, active, w, _| {
            if active {
                w.paint_quad(gpui::quad(
                    bounds.dilate(px(4.)),
                    px(radius + 4.),
                    gpui::transparent_black(),
                    px(2.),
                    focus_color(),
                    gpui::BorderStyle::Solid,
                ));
            }
        },
    )
    .absolute()
    .inset_0()
}

pub(super) fn reveal(scroll: &gpui::ScrollHandle, window: &mut Window) {
    let Some(rect) = window.take_autoscroll() else { return };
    let area = scroll.bounds();
    if rect.right() < area.left() {
        return;
    }
    let delta = if rect.top() < area.top() {
        area.top() - rect.top()
    } else if rect.bottom() > area.bottom() {
        area.bottom() - rect.bottom()
    } else {
        return;
    };
    let mut offset = scroll.offset();
    offset.y += delta;
    scroll.set_offset(offset);
    window.request_animation_frame();
}

const SWITCH: f32 = 180.;
const SEGMENT: f32 = 200.;

#[derive(Clone, Copy)]
struct Transition {
    from: f32,
    to: f32,
    start: Instant,
    ms: f32,
}
impl Transition {
    fn at(x: f32) -> Self {
        Self { from: x, to: x, start: Instant::now(), ms: 0. }
    }
    fn value(self, now: Instant) -> f32 {
        let x = now.saturating_duration_since(self.start).as_secs_f32() * 1000.;
        if x >= self.ms {
            return self.to;
        }
        self.from + (self.to - self.from) * ease(x / self.ms)
    }
    fn target(&mut self, to: f32, ms: f32, now: Instant) {
        if self.to != to {
            *self = Self { from: self.value(now), to, start: now, ms }
        }
    }
    fn move_to(&mut self, to: f32, ms: f32, reduced: bool, now: Instant) {
        if reduced {
            *self = Self::at(to);
        } else {
            self.target(to, ms, now);
        }
    }
    fn slide(&mut self, to: f32, ms: f32, reduced: bool, w: &Window) -> f32 {
        self.move_to(to, ms, reduced, Instant::now());
        let v = self.value(Instant::now());
        if v != self.to {
            w.request_animation_frame();
        }
        v
    }
}
// Invert x for cubic-bezier(.2,.8,.2,1).
fn ease(x: f32) -> f32 {
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..12 {
        let t = (lo + hi) / 2.;
        if 0.6 * t * (1. - t) + t * t * t < x {
            lo = t
        } else {
            hi = t
        }
    }
    let t = (lo + hi) / 2.;
    2.4 * t * (1. - t) * (1. - t) + 3. * t * t * (1. - t) + t * t * t
}
fn mix(a: Rgba, b: Rgba, k: f32) -> Rgba {
    let f = |x, y| x + (y - x) * k;
    Rgba { r: f(a.r, b.r), g: f(a.g, b.g), b: f(a.b, b.b), a: f(a.a, b.a) }
}
fn brighten(a: Rgba, f: f32) -> Rgba {
    Rgba { r: (a.r * f).min(1.), g: (a.g * f).min(1.), b: (a.b * f).min(1.), ..a }
}
fn selected(dark: bool) -> Rgba {
    Rgba { a: if dark { 0.09 } else { 0.075 }, ..rgb(if dark { 0xffffff } else { 0 }) }
}

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Item,
    Selected,
    Button(Rgba),
    Row,
    Card,
    Toggle(bool),
    Segment,
    Icon,
}
struct Motion {
    focus: FocusHandle,
    slide: Transition,
}
#[derive(IntoElement)]
pub(super) struct Control {
    body: Stateful<Div>,
    t: Theme,
    kind: Kind,
}
pub(super) trait Respond {
    fn respond(self, t: &Theme, kind: Kind) -> Control;
}
impl Respond for Stateful<Div> {
    fn respond(self, t: &Theme, kind: Kind) -> Control {
        Control { body: self, t: *t, kind }
    }
}
impl RenderOnce for Control {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { body, t, kind } = self;
        let id = Element::id(&body).expect("stateful control");
        let on = if matches!(kind, Kind::Toggle(true)) { 1. } else { 0. };
        let state = w.with_id(id, |w| {
            w.use_keyed_state("control-motion", cx, |_, cx| Motion {
                focus: cx.focus_handle().tab_stop(true),
                slide: Transition::at(on),
            })
        });
        let slide = if matches!(kind, Kind::Toggle(_)) {
            state.update(cx, |s, _| s.slide.slide(on, SWITCH, reduce_motion(), w))
        } else {
            0.
        };
        let bg = match kind {
            Kind::Button(base) => base,
            Kind::Card => t.panel,
            Kind::Selected => selected(t.dark),
            Kind::Toggle(_) => mix(t.line2, rgb(0xd97757), slide),
            _ => gpui::rgba(0),
        };
        let pressed = match kind {
            Kind::Button(_) | Kind::Card | Kind::Toggle(_) => brighten(bg, 0.9),
            _ => gpui::rgba(0x0000001a),
        };
        let focus = state.read(cx).focus.clone();
        #[cfg(test)]
        let body = body.when(KEYBOARD.get() && focus.is_focused(w), |d| {
            d.child(div().absolute().inset_0().debug_selector(|| "keyboard-target".into()))
        });
        body.track_focus(&focus)
            .bg(bg)
            .when(matches!(kind, Kind::Icon), |d| {
                d.hover(move |s| {
                    s.bg(if t.dark { gpui::rgba(0xffffff0e) } else { gpui::rgba(0x0000000b) }).text_color(t.text)
                })
            })
            .active(move |s| s.bg(pressed))
            .when(matches!(kind, Kind::Toggle(_)), |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(2. + 16. * slide))
                        .top(px(2.))
                        .w(px(18.))
                        .h(px(18.))
                        .rounded_full()
                        .bg(rgb(0xffffff)),
                )
            })
            .when(matches!(kind, Kind::Row), |d| d.child(super::widgets::icon("chevron-right", 14., t.mark)))
            .when(KEYBOARD.get(), |d| {
                d.child(ring(
                    &focus,
                    match kind {
                        Kind::Toggle(_) => 11.,
                        Kind::Card => 10.,
                        _ => 7.,
                    },
                ))
            })
    }
}

#[derive(IntoElement)]
pub(super) struct Thumb {
    pub id: SharedString,
    pub pos: f32,
    pub width: f32,
    pub color: Rgba,
    pub labels: Vec<Div>,
}
impl RenderOnce for Thumb {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let slide = w.use_keyed_state(self.id, cx, |_, _| Transition::at(self.pos));
        let pos = slide.update(cx, |s, _| s.slide(self.pos, SEGMENT, reduce_motion(), w));
        div()
            .absolute()
            .left(px(2. + self.width * pos))
            .top(px(2.))
            .w(px(self.width))
            .h(px(24.))
            .rounded(px(6.))
            .bg(self.color)
            // Only the part of a label under the moving fill uses inverse ink.
            // The labels stay aligned with the stationary text underneath.
            .overflow_hidden()
            .children(self.labels.into_iter().enumerate().filter_map(|(i, label)| {
                let offset = i as f32 - pos;
                (offset.abs() < 1.).then(|| label.absolute().left(px(self.width * offset)).top(px(0.)))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slide_reverses_from_the_presented_position() {
        let mut v = Transition::at(0.);
        let start = Instant::now();
        v.target(1., SWITCH, start);
        let t = start + std::time::Duration::from_millis(60);
        let shown = v.value(t);
        assert!(shown > 0. && shown < 1.);
        v.target(0., SWITCH, t);
        assert!((v.value(t) - shown).abs() < 0.002);
        assert_eq!(v.value(t + std::time::Duration::from_millis(180)), 0.);
    }
    #[test]
    fn reduced_motion_never_interpolates() {
        let mut v = Transition::at(0.);
        let now = Instant::now();
        v.target(1., SWITCH, now);
        v.move_to(1., SWITCH, true, now);
        assert_eq!(v.value(now), 1.);
    }
}
