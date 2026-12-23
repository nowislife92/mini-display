//! The handful of controls the window needs, drawn with the design tokens:
//! buttons, pills, toggles, segmented choices, a stepped slider, setting
//! rows, icons and Clawd.

use std::rc::Rc;

use gpui::{
    anchored, deferred, div, point, prelude::*, px, rgb, size, svg, AnyElement, AnyView, App, AvailableSpace, Bounds,
    ClickEvent, Corner, ElementId, FocusHandle, GlobalElementId, Hsla, InspectorElementId, KeyDownEvent, LayoutId,
    Pixels, Rgba, ShapedLine, SharedString, Size, Style, Svg, TextAlign, Window,
};

use super::interaction::{Kind, Respond, Thumb};
use super::theme::{Theme, FONT_BODY, R_ITEM, R_M, R_PILL, R_S};

/// Button look.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Accent fill: the one action that moves things forward. At most one
    /// per view.
    Primary,
    /// Removes a saved choice.
    Destructive,
    /// Hairline outline.
    Normal,
    /// Hairline outline, compact (row actions).
    Small,
}

/// A rounded button. Disabled buttons are flat and grey whatever their
/// kind, so a disabled primary never reads as a dimmed-but-clickable one.
pub fn button(
    t: &Theme,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    button_with(t, id, None, label, kind, enabled, on_click)
}

/// A menu trigger with room for the current choice and a disclosure arrow.
pub fn menu_button(
    t: &Theme,
    id: impl Into<ElementId>,
    width: f32,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    button_with(t, id, Some(width), label, kind, enabled, on_click)
}

/// The open menu of a [`menu_button`], drawn over the page: a clear layer
/// over the window that closes it on any click (so that click doesn't also
/// land on what is under it), and the panel of `rows`, which closes on
/// Escape too (it tracks `focus`: focus it when the menu opens). The panel
/// hangs from where these elements are laid out by its `corner`: put them
/// right after the button, in a column that lines them up with the button's
/// left edge (`Corner::TopLeft`) or right edge (`Corner::TopRight`, with
/// `items_end`).
pub fn popover_menu(
    t: &Theme,
    id: &str,
    focus: &FocusHandle,
    viewport: Size<Pixels>,
    corner: Corner,
    rows: impl IntoIterator<Item = AnyElement>,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> [AnyElement; 2] {
    let close = Rc::new(on_close);
    let on_down = close.clone();
    let backdrop_id = SharedString::from(format!("{id}-backdrop"));
    let backdrop_selector = backdrop_id.to_string();
    let backdrop = deferred(
        anchored().position(point(px(0.), px(0.))).child(
            div()
                .id(backdrop_id)
                .debug_selector(move || backdrop_selector)
                .w(viewport.width)
                .h(viewport.height)
                .occlude()
                .on_any_mouse_down(move |_, window, cx| on_down(window, cx)),
        ),
    )
    .with_priority(1);
    let panel_id = SharedString::from(id.to_owned());
    let panel_selector = id.to_owned();
    let menu = deferred(
        // Laid out after the button, so this is the gap under it.
        anchored().anchor(corner).offset(point(px(0.), px(4.))).snap_to_window_with_margin(px(8.)).child(
            div()
                .id(panel_id)
                .debug_selector(move || panel_selector)
                .track_focus(focus)
                .on_key_down(move |e: &KeyDownEvent, window, cx| {
                    if e.keystroke.key == "escape" {
                        close(window, cx);
                    }
                })
                .occlude()
                .flex()
                .flex_col()
                .min_w(px(168.))
                .p(px(4.))
                .rounded(px(R_M))
                .border_1()
                .border_color(t.line)
                .bg(t.surface)
                .shadow_lg()
                .children(rows),
        ),
    )
    .with_priority(2);
    // The anchored panel is positioned absolutely: this empty box, laid out
    // in flow after the button, is the point it hangs from.
    [backdrop.into_any_element(), div().child(menu).into_any_element()]
}

/// One row of a [`popover_menu`]: `name` on the left, `hint` on the right.
pub fn menu_row(
    t: &Theme,
    id: impl Into<SharedString>,
    name: impl IntoElement,
    hint: impl Into<SharedString>,
    hint_color: impl Into<Hsla>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let id: SharedString = id.into();
    let selector = id.to_string();

    div()
        .id(id)
        .debug_selector(move || selector)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(24.))
        .h(px(34.))
        .px(px(10.))
        .rounded(px(R_S))
        .child(name)
        .child(div().flex_shrink_0().text_size(px(12.5)).text_color(hint_color).child(hint.into()))
        .on_click(on_click)
        .respond(t, Kind::Item)
}

/// [`button`], or with `menu` a [`menu_button`] with that width.
fn button_with(
    t: &Theme,
    id: impl Into<ElementId>,
    menu: Option<f32>,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (bg, fg) = match kind {
        _ if !enabled => (t.selected, t.dim),
        ButtonKind::Primary => (t.accent, t.accent_ink),
        ButtonKind::Destructive => (t.selected, t.bad),
        _ => (t.selected, t.text),
    };
    let (pad_x, h, size) = (if menu.is_some() { 10. } else { 13. }, 28., 12.5);
    let id: ElementId = id.into();
    let selector = id.to_string();
    let el = div()
        .id(id)
        .debug_selector(|| selector)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .h(px(h))
        .px(px(pad_x))
        .rounded(px(7.))
        .bg(bg)
        .text_color(fg)
        .text_size(px(size))
        .font_weight(gpui::FontWeight(550.))
        .whitespace_nowrap()
        // A menu button's label (a choice, which can be long) truncates
        // when its row is short of room; other buttons keep their size.
        .map(|el| match menu {
            Some(width) => el.w(px(width)).justify_between().child(one_line(div().min_w_0(), label)),
            None => el.child(label.into()),
        })
        .when(menu.is_some(), |el| el.child(icon("chevron-down", 15., fg).flex_shrink_0().ml(px(6.)).mr(px(-4.))));
    if enabled {
        el.on_click(on_click).respond(t, Kind::Button(bg)).into_any_element()
    } else {
        el.into_any_element()
    }
}

/// A bundled monochrome icon (`assets/icons/<name>.svg`, Lucide) at `size`
/// px in `color`. GPUI paints an `svg()` only in its own text colour (it
/// doesn't inherit one), so hover changes go through `group_hover`.
pub fn icon(name: &str, size: f32, color: impl Into<Hsla>) -> Svg {
    svg().path(SharedString::from(format!("icons/{name}.svg"))).flex_shrink_0().size(px(size)).text_color(color)
}

/// A hover tooltip: one short line.
struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, window: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let t = Theme::for_appearance(window.appearance());
        div()
            .debug_selector(|| "tooltip".into())
            .px(px(8.))
            .py(px(4.))
            .rounded(px(R_S))
            .bg(t.panel)
            .border_1()
            .border_color(t.line)
            .font_family(FONT_BODY)
            .text_size(px(12.5))
            .text_color(t.text)
            .child(self.0.clone())
    }
}

/// A tooltip builder for `.tooltip(…)`: names an icon-only control.
pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

/// `icon_button`'s side.
pub const ICON_BUTTON: f32 = 28.;

/// A square icon-only button (page actions) named by `label` in its
/// tooltip.
pub fn icon_button(
    t: &Theme,
    id: &'static str,
    name: &str,
    label: &'static str,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let text = t.text;
    let glyph = icon(name, 15., t.dim).size_full().when(enabled, |g| g.group_hover(id, move |s| s.text_color(text)));
    let el = div()
        .id(id)
        .group(id)
        .debug_selector(move || id.to_owned())
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(ICON_BUTTON))
        .rounded(px(R_ITEM))
        .tooltip(tooltip(label))
        .child(div().size(px(15.)).child(glyph));
    if enabled {
        el.on_click(on_click).respond(t, Kind::Icon).into_any_element()
    } else {
        el.opacity(0.4).into_any_element()
    }
}

/// A message box: a tone-coloured dot, body text in the normal colour so it
/// stays readable, optional actions underneath. Problems (warn, bad) tint
/// the box too; everything else stays neutral.
pub fn notice(t: &Theme, tone: Tone, text: impl Into<SharedString>) -> gpui::Div {
    let c = tone_color(t, tone);
    let loud = matches!(tone, Tone::Warn | Tone::Bad);
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .px(px(14.))
        .py(px(12.))
        .rounded(px(R_M))
        .bg(if loud { tint(c, 0.08) } else { t.panel.into() })
        .border_1()
        .border_color(if loud { tint(c, 0.45) } else { t.line.into() })
        .child(div().flex().items_start().gap(px(10.)).child(div().mt(px(6.)).child(dot(t, tone))).child(
            div().flex_1().min_w_0().text_size(px(13.)).line_height(px(19.)).text_color(t.text).child(text.into()),
        ))
}

/// Small uppercase-free caption above a block (diffs, logs).
pub fn caption(t: &Theme, text: impl Into<SharedString>) -> impl IntoElement {
    div().text_size(px(12.)).text_color(t.dim).child(text.into())
}

/// A rounded progress bar, `frac` 0..1.
pub fn bar(t: &Theme, frac: f32, color: Rgba) -> impl IntoElement {
    div()
        .h(px(8.))
        .w_full()
        .rounded(px(R_PILL))
        .bg(t.track)
        .child(div().h_full().w(gpui::relative(frac.clamp(0., 1.))).rounded(px(R_PILL)).bg(color))
}

/// Semantic tone for pills and dots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Neutral.
    Plain,
    /// Clawd / in progress.
    Accent,
    /// Good.
    Ok,
    /// Needs a look.
    Warn,
    /// Broken.
    Bad,
}

/// Colour for a tone.
pub fn tone_color(t: &Theme, tone: Tone) -> Rgba {
    match tone {
        Tone::Plain => t.dim,
        Tone::Accent => t.accent,
        Tone::Ok => t.ok,
        Tone::Warn => t.warn,
        Tone::Bad => t.bad,
    }
}

fn tint(c: Rgba, alpha: f32) -> Hsla {
    let mut h: Hsla = c.into();
    h.a = alpha;
    h
}

/// `el` holding one line of `text`, which ends in an ellipsis when `el` is
/// short of room.
///
/// Not GPUI's own `text_ellipsis()`: gpui 0.2.2 cuts the text while it
/// measures it and, doing so, shrinks the text's style runs to the cut
/// length for every later measure of that frame
/// (`update_runs_after_truncation`). Layout measures at 0 px before the
/// final width, which cuts the text to "…" (3 bytes), so the final measure
/// shapes only the text's first 3 bytes: "Most recent" drew as "Mos"
/// however wide its box was. (gpui 0.3.0 cuts from a copy.) An
/// [`Ellipsis`] asks layout for its whole width and cuts itself only when
/// it paints, at the width it was given.
pub fn one_line<E: Styled + ParentElement>(el: E, text: impl Into<SharedString>) -> E {
    el.overflow_hidden().child(Ellipsis(text.into()))
}

/// A line of text that its row may shrink, cut to its width with an
/// ellipsis when it paints (see [`one_line`]). It follows the inherited
/// text style, `text_align` included.
struct Ellipsis(SharedString);

/// How far past its box an [`Ellipsis`] may run and still be drawn whole:
/// one pixel of rounding, as at 1x the box can come out a pixel short of
/// the width it asked for.
const ELLIPSIS_SLACK: f32 = 1.;

impl IntoElement for Ellipsis {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Ellipsis {
    /// The whole text's shaped width.
    type RequestLayoutState = Pixels;
    type PrepaintState = Option<ShapedLine>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, Pixels) {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = style.line_height_in_pixels(window.rem_size());
        let run = style.to_run(self.0.len());
        let whole = window.text_system().shape_line(self.0.clone(), font_size, &[run], None).width;
        // The whole text's width, rounded up as GPUI's own text is, even as
        // its min-content: a block parent sizes to that (a min-content of
        // nothing left the Update page's menu button no room at all). Its
        // parent's `overflow_hidden` still lets a flex row shrink it.
        let wide = whole.ceil();
        let measure = move |known: Size<Option<Pixels>>, space: Size<AvailableSpace>, _: &mut Window, _: &mut App| {
            let width = match space.width {
                AvailableSpace::Definite(room) => wide.min(room),
                AvailableSpace::MinContent | AvailableSpace::MaxContent => wide,
            };
            size(known.width.unwrap_or(width), known.height.unwrap_or(line_height))
        };
        (window.request_measured_layout(Style::default(), measure), whole)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        whole: &mut Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<ShapedLine> {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        // Fresh runs every time: cutting the text cuts them too.
        let mut runs = vec![style.to_run(self.0.len())];
        // Cut only text that doesn't fit as shaped: `truncate_line` adds up
        // each character's width, kerning left out, and would cut some
        // text that fits.
        let text = if *whole <= bounds.size.width + px(ELLIPSIS_SLACK) {
            self.0.clone()
        } else {
            cx.text_system().line_wrapper(style.font(), font_size).truncate_line(
                self.0.clone(),
                bounds.size.width,
                "…",
                &mut runs,
            )
        };
        // The runs cover the text they shape: runs shorter than their text
        // are how gpui 0.2.2's own ellipsis drew "Mos".
        debug_assert_eq!(runs.iter().map(|r| r.len).sum::<usize>(), text.len(), "runs of {text:?}");
        #[cfg(test)]
        DRAWN.with(|d| d.borrow_mut().insert(self.0.to_string(), text.to_string()));
        Some(window.text_system().shape_line(text, font_size, &runs, None))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Pixels,
        line: &mut Option<ShapedLine>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(line) = line.take() else { return };
        let style = window.text_style();
        let x = match style.text_align {
            TextAlign::Left => bounds.left(),
            TextAlign::Center => bounds.left() + (bounds.size.width - line.width) / 2.,
            TextAlign::Right => bounds.right() - line.width,
        };
        let line_height = style.line_height_in_pixels(window.rem_size());
        if let Err(e) = line.paint(point(x, bounds.top()), line_height, window, cx) {
            log::warn!("couldn't draw {:?}: {e}", self.0);
        }
    }
}

#[cfg(test)]
thread_local! {
    /// What each [`Ellipsis`] drew last, by its whole text.
    static DRAWN: std::cell::RefCell<std::collections::HashMap<String, String>> = Default::default();
}

/// What the [`one_line`] holding `text` drew last (tests).
#[cfg(test)]
pub(crate) fn drawn(text: &str) -> Option<String> {
    DRAWN.with(|d| d.borrow().get(text).cloned())
}

/// Forget what every [`one_line`] drew, so the next [`drawn`] reads a new
/// frame (tests).
#[cfg(test)]
pub(crate) fn forget_drawn() {
    DRAWN.with(|d| d.borrow_mut().clear());
}

/// A round status dot.
pub fn dot(t: &Theme, tone: Tone) -> impl IntoElement {
    div().flex_shrink_0().size(px(8.)).rounded(px(R_PILL)).bg(tone_color(t, tone))
}

/// An on/off switch.
pub fn toggle(
    t: &Theme,
    id: impl Into<ElementId>,
    on: bool,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let id: ElementId = id.into();
    let selector = id.to_string();
    let el =
        div().id(id).debug_selector(|| selector).relative().flex_shrink_0().w(px(38.)).h(px(22.)).rounded(px(R_PILL));
    if enabled {
        el.on_click(on_click).respond(t, Kind::Toggle(on)).into_any_element()
    } else {
        el.opacity(0.4)
            .bg(if on { rgb(0xd97757) } else { t.line2 })
            .child(
                div()
                    .absolute()
                    .left(px(if on { 18. } else { 2. }))
                    .top(px(2.))
                    .size(px(18.))
                    .rounded_full()
                    .bg(rgb(0xffffff)),
            )
            .into_any_element()
    }
}

/// A row of mutually exclusive choices (stands in for a select).
pub fn segmented<V: Clone + PartialEq + 'static>(
    t: &Theme,
    id: &str,
    options: &[(V, &str)],
    selected: &V,
    enabled: bool,
    on_select: impl Fn(V, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    segmented_options(t, id, options, selected, move |_| enabled, on_select)
}

/// A segmented control with individually unavailable choices.
pub(super) fn segmented_options<V: Clone + PartialEq + 'static>(
    t: &Theme,
    id: &str,
    options: &[(V, &str)],
    selected: &V,
    enabled: impl Fn(&V) -> bool,
    on_select: impl Fn(V, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_select = std::rc::Rc::new(on_select);
    let mut row = div().relative().flex().flex_shrink_0().h(px(28.)).p(px(2.)).rounded(px(R_ITEM)).bg(t.selected);
    let width = options.iter().map(|(_, s)| s.chars().count()).max().unwrap_or(0) as f32;
    let width = (width * 6.5 + 26.).max(72.);
    let segment = |label: &str, on: bool, ink| {
        div()
            .w(px(width))
            .h(px(24.))
            .flex()
            .justify_center()
            .items_center()
            .rounded(px(R_S))
            .text_size(px(12.5))
            .when(on, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
            .whitespace_nowrap()
            .text_color(ink)
            .child(SharedString::from(label.to_string()))
    };
    for (i, (value, label)) in options.iter().enumerate() {
        let on = value == selected;
        let v = value.clone();
        let cb = on_select.clone();
        let seg = segment(label, on, t.dim)
            .id(SharedString::from(format!("{id}-{i}")))
            .debug_selector(|| format!("{id}-{i}"));
        row = if enabled(value) {
            row.child(
                seg.on_click(move |_, w, cx| {
                    if !on {
                        cb(v.clone(), w, cx)
                    }
                })
                .respond(t, Kind::Segment),
            )
        } else {
            row.child(seg.opacity(0.6))
        };
    }
    if let Some(index) = options.iter().position(|(value, _)| value == selected) {
        row = row.child(Thumb {
            id: format!("segment-thumb-{id}").into(),
            pos: index as f32,
            width,
            color: if enabled(selected) { t.accent } else { t.dim },
            labels: options.iter().map(|(value, label)| segment(label, value == selected, t.accent_ink)).collect(),
        });
    }
    row
}

/// Secondary paragraph text.
pub fn para(t: &Theme, text: impl Into<SharedString>) -> impl IntoElement {
    div().text_size(px(13.5)).line_height(px(20.)).text_color(t.dim).child(text.into())
}

/// A panel card.
pub fn card(t: &Theme) -> gpui::Div {
    div().flex().flex_col().p(px(16.)).gap(px(10.)).rounded(px(R_M)).bg(t.panel)
}

/// The group owns its separators. Insert one before each row after the
/// first, even when rows are conditional or come from a variable-length list.
pub(super) struct Rows {
    body: gpui::Div,
    line: Rgba,
    width: Pixels,
    inset: Pixels,
    empty: bool,
}

impl Rows {
    pub(super) fn new(body: gpui::Div, t: &Theme, inset: f32) -> Self {
        Self { body, line: t.line, width: t.hairline, inset: px(inset), empty: true }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.empty
    }
}

impl ParentElement for Rows {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        for row in elements {
            if !self.empty {
                let rule = div().flex_none().mx(self.inset).h(self.width).bg(self.line);
                self.body.extend([rule.into_any_element()]);
            }
            self.empty = false;
            self.body.extend([row]);
        }
    }
}

impl IntoElement for Rows {
    type Element = gpui::Div;

    fn into_element(self) -> Self::Element {
        self.body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // `one_line` cuts a text only when it's wider than its box as shaped.
    // GPUI's cutter adds up each character's width, kerning left out, and
    // cuts once that sum (floored) passes the box; with real fonts the sum
    // can run past a box the text fits in. The test text system has no
    // kerning, so a box half a pixel short of the text stands in: the
    // cutter alone would cut there, `one_line` draws it whole, and a box a
    // pixel and a half short is cut.
    #[gpui::test]
    fn a_line_is_cut_only_when_it_does_not_fit(cx: &mut gpui::TestAppContext) {
        // Every character is 0.6 em in the test text system: 6 px at 10 px,
        // so this is 60 px.
        const TEXT: &str = "0123456789";
        struct Line(f32);
        impl Render for Line {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                one_line(div().text_size(px(10.)).w(px(self.0)), TEXT)
            }
        }
        for (width, whole) in [(80., true), (60., true), (59.5, true), (58.5, false)] {
            forget_drawn();
            let (_view, cx) = cx.add_window_view(move |_, _| Line(width));
            cx.run_until_parked();
            let shown = drawn(TEXT).unwrap_or_else(|| panic!("not drawn in {width} px"));
            if whole {
                assert_eq!(shown, TEXT, "in {width} px");
            } else {
                assert!(shown.ends_with('…') && shown.len() < TEXT.len() + '…'.len_utf8(), "in {width} px: {shown:?}");
            }
        }
    }
}
