use super::*;
use crate::metrics::{Metrics, FABLE_INK};
use crate::ui::interaction::{Kind, Respond};
use crate::ui::theme::MeterState;
use crate::ui::widgets::Rows;
use chrono::{DateTime, Local};
use gpui::{Div, FontWeight};
#[cfg(test)]
use mini_display_core::runs_out::WEEK_SECS;
use mini_display_core::usage::Provider;
use mini_display_core::{cost::Totals, summary::UsageSummary};
fn card(t: &Theme) -> Div {
    div().flex().flex_col().flex_shrink_0().rounded(px(10.)).bg(t.panel).border(t.hairline).border_color(t.line)
}
fn label(t: &Theme, text: impl Into<SharedString>) -> Div {
    div().text_size(px(12.)).text_color(t.dim).whitespace_nowrap().child(text.into())
}
fn row() -> Div {
    div().flex().items_center().px(px(16.)).gap(px(12.))
}
fn money(v: Option<&Totals>) -> String {
    let Some(t) = v else { return "–".into() };
    let Some(cost) = t.usd else {
        return if t.requests + t.incomplete + t.unpriced == 0 && t.tokens == 0 { "$0".into() } else { "–".into() };
    };
    let mut s = if cost < 10. && cost > 0. { format!("{cost:.2}") } else { format!("{cost:.0}") };
    if !s.contains('.') {
        for i in (1..s.len()).rev().skip(2).step_by(3) {
            s.insert(i, ',');
        }
    }
    format!("{}{}", "$", s)
}
fn tokens(v: Option<&Totals>) -> String {
    let Some(t) = v else { return String::new() };
    let x = t.tokens;
    for (q, unit) in [(1_000_000_000, "B"), (1_000_000, "M"), (1000, "K")] {
        if x >= q {
            return format!("{}{unit}", (x as f64 / q as f64 * 10.).round() / 10.);
        }
    }
    x.to_string()
}
fn window_age(end: i64, now: i64) -> Option<usize> {
    let age = (now - end).div_euclid(604800) + 1;
    (0..=2).contains(&age).then_some(age as usize)
}
pub(in crate::ui) fn kind(provider: Provider) -> &'static str {
    provider.name()
}
pub(in crate::ui) fn glyph(t: &Theme, provider: Provider, size: f32) -> gpui::Svg {
    icon(provider.icon(), size, t.text)
}
pub(in crate::ui) fn info(s: &StatusSnapshot, a: &AccountRowSnap) -> String {
    let provider = kind(a.provider);
    let plan = s
        .usage
        .limits
        .get(&a.folder)
        .and_then(|x| x.plan.as_deref())
        .or_else(|| a.copilot.as_ref()?.plan.as_deref())
        .map(str::trim)
        .filter(|p| !p.is_empty() && !p.eq_ignore_ascii_case(provider));
    if a.label.eq_ignore_ascii_case(provider) {
        return plan.unwrap_or_default().to_owned();
    }
    match plan {
        Some(plan) if plan.starts_with(provider) => plan.to_owned(),
        Some(plan) => format!("{provider} · {plan}"),
        None => provider.into(),
    }
}
pub(in crate::ui) fn number(t: &Theme, pct: Option<u32>) -> String {
    pct.map_or_else(|| "–".into(), |p| format!("{}%", if t.show_used { p.min(100) } else { 100u32.saturating_sub(p) }))
}
pub(in crate::ui) fn unit(t: &Theme) -> &'static str {
    if t.show_used {
        "used"
    } else {
        "left"
    }
}
fn status(t: &Theme, a: &AccountRowSnap) -> Rgba {
    if a.stale {
        t.dim
    } else {
        t.usage(MeterState::for_row(a)).caption
    }
}
fn value_color(t: &Theme, a: &AccountRowSnap) -> Rgba {
    if a.stale {
        t.dim
    } else {
        t.usage(MeterState::for_row(a)).number
    }
}
fn reset(a: &AccountRowSnap, now: i64) -> String {
    if let Some(m) = a.monthly() {
        return m.reset_label();
    }
    a.resets_at.filter(|&v| v > now && a.pct.is_some()).map_or_else(
        || "".into(),
        |v| format!("{} in {}", if a.pct >= Some(100) { "Back" } else { "Resets" }, crate::countdown(v - now)),
    )
}
fn forecast(a: &AccountRowSnap, now: i64) -> String {
    if a.stale {
        return a.last_update(now);
    }
    if a.pct.is_none() {
        return "Waiting for usage".into();
    }
    if a.pct >= Some(100) {
        return "Limit reached".into();
    }
    let text = a.runs_out.as_deref().unwrap_or("");
    let mut line = text.to_owned();
    if let Some(first) = line.get_mut(..1) {
        first.make_ascii_uppercase()
    }
    line
}
fn meter(t: &Theme, pct: Option<u32>, tick: Option<u32>, fable: Option<f64>) -> Div {
    let (fill, tick) = crate::ui::theme::meter_parts(pct, tick, t.show_used);
    let color = t.usage(MeterState::for_sample(pct, None, false)).fill;
    div()
        .relative()
        .h(px(6.))
        .flex_shrink_0()
        .rounded(px(3.))
        .bg(t.meter_track)
        .when(fill > 0., |d| d.child(div().h_full().w(relative(fill as f32)).rounded(px(3.)).bg(color)))
        .when_some(fable, |d, width| {
            d.when(width > 0., |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(0.))
                        .top(px(0.))
                        .h_full()
                        .w(relative(width as f32))
                        .rounded(px(3.))
                        .bg(gpui::rgb(FABLE_INK)),
                )
            })
            .child(div().absolute().left(relative(0.5)).top(px(-1.)).w(px(1.)).h(px(8.)).bg(t.mark))
        })
        .when_some(tick, |d, at| {
            d.child(
                div()
                    .absolute()
                    .top(px(-2.))
                    .left(relative(at as f32))
                    .w(px(2.))
                    .h(px(10.))
                    .rounded(px(1.))
                    .bg(t.meter_ink),
            )
        })
}
fn bar(t: &Theme, a: &AccountRowSnap, m: &Metrics) -> Div {
    meter(t, a.pct, m.expected, m.fable)
}
fn big(t: &Theme, a: &AccountRowSnap, caption: &str, narrow: bool, ink: Rgba) -> Div {
    div()
        .flex()
        .items_baseline()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(if narrow { 36. } else { 44. }))
                .line_height(px(46.))
                .font_weight(FontWeight(650.))
                .text_color(ink)
                .child(number(t, a.pct)),
        )
        .when(a.pct.is_some(), |d| {
            // GPUI lines the boxes up by their bottoms, not the letters.
            d.child(label(t, caption.to_owned()).text_size(px(13.)).pb(px(if narrow { 4. } else { 1.5 })))
        })
}
fn history(t: &Theme, s: &StatusSnapshot, a: &AccountRowSnap) -> Div {
    let series = s.usage.sources.iter().find(|item| item.folders.contains(&a.folder));
    let h = 96.;
    let mut chart = div().flex().items_end().gap(px(4.)).h(px(h));
    let days = series.map_or(&[][..], |x| &x.daily[x.daily.len().saturating_sub(7)..]);
    let max = days.iter().map(|d| d.tokens).max().unwrap_or(0);
    if max == 0 {
        chart = chart.items_center().text_color(t.dim).text_size(px(12.)).child("No history yet");
    } else {
        for (idx, amount) in days.iter().enumerate() {
            let v = h * amount.tokens as f32 / max as f32;
            let color = if idx + 1 < days.len() { t.meter_track } else { t.fill };
            chart = chart.child(div().flex_1().rounded(px(2.)).bg(color).h(px(v.max(4.))));
        }
    }
    let day = s.usage.through.map(|end| (end - chrono::Days::new(6)).format("%a").to_string()).unwrap_or_default();
    let heading = if series.is_some_and(|x| x.folders.len() > 1) {
        if a.provider == Provider::Codex {
            "Codex use, last 7 days (shared by accounts on this Mac)"
        } else {
            "Claude use, last 7 days (shared by accounts on this Mac)"
        }
    } else {
        "Use, last 7 days"
    };
    card(t)
        .p(px(18.))
        .min_w_0()
        .min_h(px(188.))
        .gap(px(8.))
        .child(label(t, heading).text_size(px(12.)))
        .child(chart)
        .child(div().flex().justify_between().text_size(px(12.)).text_color(t.dim).child(day).child("Today"))
}
fn provider(t: &Theme, u: &UsageSummary, codex: bool, now: i64) -> Div {
    let windows = u.windows(codex);
    let mut metrics = div().flex().mt(px(10.)).gap(px(8.));
    for (name, tot) in [
        ("Today", u.totals(Some(codex), 1)),
        ("Since reset", windows.iter().find(|w| window_age(w.0, now) == Some(0)).map(|w| w.1.clone())),
        ("Last 30 days", u.totals(Some(codex), 30)),
    ] {
        metrics = metrics.child(
            div().flex().flex_col().flex_1().min_w_0().child(label(t, name)).child(
                div()
                    .flex()
                    .items_baseline()
                    .flex_wrap()
                    .gap(px(4.))
                    .child(div().text_size(px(17.)).font_weight(FontWeight(650.)).child(money(tot.as_ref())))
                    .child(
                        label(t, format!("{} tokens", tokens(tot.as_ref())))
                            .text_size(px(11.5))
                            .text_color(t.dim)
                            .pb(px(2.5)),
                    ),
            ),
        );
    }
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .px(px(18.))
        .py(px(16.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(7.))
                .font_weight(FontWeight(650.))
                .child(glyph(t, if codex { Provider::Codex } else { Provider::Claude }, 14.))
                .child(kind(if codex { Provider::Codex } else { Provider::Claude })),
        )
        .child(metrics)
}
fn spend(t: &Theme, u: &UsageSummary, narrow: bool, now: i64) -> Div {
    let mut chart = [[0f64; 2]; 30];
    let mut priced = [false; 30];
    for source in &u.sources {
        for (i, v) in source.daily.iter().rev().take(30).enumerate() {
            if let Some(amount) = v.usd {
                chart[29 - i][source.codex as usize] += amount;
                priced[29 - i] = true;
            }
        }
    }
    let high = chart.iter().map(|pair| pair[0] + pair[1]).fold(0.01, f64::max);
    let mut plot = div().flex().items_end().gap(px(3.)).h(px(100.));
    for (index, day) in chart.into_iter().enumerate() {
        let at = u
            .through
            .map(|end| (end - chrono::Days::new((29 - index) as u64)).format("%b %-d").to_string())
            .unwrap_or_default();
        let value = if priced[index] { format!("${:.2}", day[0] + day[1]) } else { "No reading".into() };
        let mut col = div()
            .id(("spend-day", index))
            .flex()
            .flex_col()
            .justify_end()
            .h_full()
            .flex_1()
            .rounded(px(2.))
            .overflow_hidden()
            .tooltip(crate::ui::widgets::tooltip(format!("{at} · {value}")));
        for (i, n) in day.iter().enumerate() {
            if *n > 0. {
                col = col.child(
                    div()
                        .h(px((n * 100. / high).max(1.) as f32))
                        .bg(if i == 0 { t.brand } else { gpui::rgb(if t.dark { 0x8f8d88 } else { 0x5f5f66 }) })
                        .when(i == 0, |d| d.opacity(0.85)),
                )
            }
        }
        plot = plot.child(col);
    }
    let date =
        |days| u.through.map(|end| (end - chrono::Days::new(days)).format("%b %-d").to_string()).unwrap_or_default();
    let rows = Rows::new(card(t), t, 18.).child(
        div()
            .px(px(18.))
            .py(px(12.))
            .when(!u.sources.is_empty(), |d| {
                d.child(plot).child(
                    div()
                        .mt(px(6.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_color(t.dim)
                        .text_size(px(11.))
                        .child(date(29))
                        .child(date(22))
                        .child(date(15))
                        .child(date(8))
                        .child("Today"),
                )
            })
            .when(u.sources.is_empty(), |d| d.child(label(t, "Waiting for local usage history").mt(px(12.)))),
    );
    let claude = provider(t, u, false, now);
    let codex = provider(t, u, true, now);
    let rows = if narrow {
        rows.child(claude).child(codex)
    } else {
        rows.child(
            div().flex().child(claude).child(div().flex_none().my(px(16.)).w(t.hairline).bg(t.line)).child(codex),
        )
    };
    rows.into_element()
        .child(
            div().px(px(18.)).pb(px(14.)).child(
                label(t, "“Since reset” follows each provider’s weekly limit. The 7-day total includes today and the six days before it.")
                    .w_full()
                    .whitespace_normal()
                    .text_size(px(12.)),
            ),
        )
}
fn heading(t: &Theme, title: &'static str) -> Div {
    div()
        .mt(px(19.))
        .mb(px(7.))
        .pl(px(2.))
        .text_size(px(13.))
        .font_weight(FontWeight(650.))
        .text_color(t.text)
        .child(title)
}
fn hero(t: &Theme, s: &StatusSnapshot, a: &AccountRowSnap, now: i64, narrow: bool) -> Div {
    let m = Metrics::new(s, a, now, a.period(), t.show_used);
    let plan = s
        .usage
        .limits
        .get(&a.folder)
        .and_then(|d| d.plan.clone())
        .or_else(|| a.copilot.as_ref()?.plan.clone())
        .filter(|v| !v.is_empty());
    let tone = if a.stale { t.dim } else { t.usage(m.state).number };
    let cell = |name: &'static str, value: &str, color: Rgba| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(t.surface)
            .rounded(px(8.))
            .px(px(9.))
            .py(px(7.))
            .child(label(t, name).text_size(px(11.)))
            .child(
                div()
                    .whitespace_nowrap()
                    .text_color(color)
                    .font_weight(FontWeight(650.))
                    .text_size(px(14.))
                    .child(value.to_owned()),
            )
    };
    let head = card(t).p(px(16.)).when(!narrow, |d| d.flex_1()).when(narrow, |d| d.w_full()).min_w_0().child(
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(glyph(t, a.provider, 15.))
            .child(div().min_w_0().truncate().font_weight(FontWeight(650.)).child(a.label.clone()))
            .when_some(plan, |d, plan| {
                d.child(label(t, plan).text_size(px(11.)).rounded(px(5.)).bg(t.selected).px(px(6.)).py(px(1.)))
            })
            .child(div().flex_1())
            .child(icon("chevron-right", 14., t.mark)),
    );
    head.child(div().mt(px(6.)).child(big(t, a, unit(t), narrow, tone)))
        .child(bar(t, a, &m).w_full().mt(px(12.)).debug_selector({
            let codex = a.provider == Provider::Codex;
            move || format!("weekly-meter-{codex}")
        }))
        .child(
            div()
                .mt(px(9.))
                .flex()
                .justify_between()
                .flex_wrap()
                .gap(px(4.))
                .text_size(px(12.5))
                .child(div().text_color(t.dim).child(reset(a, now)))
                .child(
                    div().text_color(if a.stale { t.dim } else { t.usage(m.caption_state).caption }).child(if narrow {
                        m.brief
                    } else {
                        m.caption
                    }),
                ),
        )
        .child(
            div()
                .flex()
                .gap(px(8.))
                .mt(px(12.))
                .child(cell("Pace", &m.pace, tone))
                .child(cell("Runs out", &m.out, if m.state == MeterState::RunningOut { t.warn } else { t.text }))
                .child(cell("Burn rate", &m.rate, t.text)),
        )
}
fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',')
        }
        out.push(c)
    }
    out
}
pub(in crate::ui) fn details(t: &Theme, s: &StatusSnapshot, a: &AccountRowSnap, narrow: bool) -> Div {
    if a.provider == Provider::Copilot {
        let now = mini_display_core::unix_now();
        let mut panel = card(t)
            .p(px(18.))
            .mt(px(18.))
            .gap(px(10.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Monthly credits"));
        let m = Metrics::new(s, a, now, a.period(), t.show_used);
        if let Some(monthly) = a.monthly() {
            panel = panel
                .child(big(t, a, unit(t), narrow, if a.stale { t.dim } else { t.usage(m.state).number }))
                .child(bar(t, a, &m))
                .when_some(monthly.credits, |d, (used, total)| {
                    d.child(label(t, format!("{} of {} credits used", grouped(used), grouped(total))))
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .flex_wrap()
                        .child(label(t, monthly.reset_label()))
                        .child(label(t, m.caption).text_color(if a.stale {
                            t.dim
                        } else {
                            t.usage(m.caption_state).caption
                        })),
                );
        } else if a.unlimited() {
            panel = panel.child("Unlimited").when(a.stale, |d| d.child(label(t, a.last_update(now))))
        } else {
            panel = panel.child(label(t, m.caption))
        }
        return panel;
    }
    let (caption, limit) = match s.usage.limits.get(&a.folder).and_then(|d| d.spend_period.as_deref()) {
        Some("day") => ("left today", "Daily spend"),
        Some("month") => ("left this month", "Monthly spend"),
        Some(_) => ("left this week", "Weekly spend"),
        None => ("left this week", "Weekly"),
    };
    use mini_display_core::{
        runs_out::{pace, RunsOut, WEEK_SECS},
        usage::Window as UsageWindow,
    };
    let now = mini_display_core::unix_now();
    let clock = |ts| {
        DateTime::from_timestamp(ts, 0)
            .map(|v| {
                let local = v.with_timezone(&Local);
                local
                    .format(if local.date_naive() == Local::now().date_naive() {
                        "today at %-I:%M %p"
                    } else {
                        "%a %-I:%M %p"
                    })
                    .to_string()
            })
            .unwrap_or_default()
    };
    let when = a.resets_at.filter(|&at| at > now).map_or_else(
        || reset(a, now),
        |end| {
            format!(
                "{} {} (in {})",
                if a.pct >= Some(100) { "Back" } else { "Resets" },
                clock(end),
                crate::countdown(end - now)
            )
        },
    );
    let sampled = a.read_at.filter(|&v| v <= now && now - v < 3600).unwrap_or(now);
    let prediction = a
        .pct
        .zip(a.resets_at)
        .and_then(|(pct, at)| {
            pace(&UsageWindow { pct, resets_at: DateTime::from_timestamp(at, 0) }, sampled, WEEK_SECS, a.since)
        })
        .filter(|_| !a.stale)
        .map_or_else(
            || {
                let line = forecast(a, now);
                if s.signed_out(a) {
                    format!("Signed out · {line}")
                } else {
                    line
                }
            },
            |p| match p.out {
                RunsOut::In(sec) => format!("At this pace it runs out {}", clock(sampled + sec)),
                RunsOut::OnPace => "At this pace it lasts until the reset".to_owned(),
                RunsOut::LimitReached => "Limit reached".to_owned(),
            },
        );
    let cards = div()
        .flex()
        .when(narrow, |d| d.flex_col().flex_shrink_0())
        .gap(px(16.))
        .mt(px(22.))
        .child(
            card(t)
                .flex_1()
                .when(narrow, |d| d.flex_none().w_full())
                .min_w_0()
                .p(px(18.))
                .justify_center()
                .min_h(px(150.))
                .child(big(t, a, &caption.replace("left", unit(t)), narrow, value_color(t, a)))
                .child(
                    div()
                        .mt(px(16.))
                        .text_size(px(13.))
                        .line_height(px(23.))
                        .child(div().text_color(t.dim).child(when))
                        .child(div().text_color(status(t, a)).child(prediction)),
                ),
        )
        .child(history(t, s, a).when(narrow, |d| d.w_full()).when(!narrow, |d| d.flex_1()));
    let metric = |name: String, pct: Option<u32>, tick: Option<u32>, forecast: Option<&str>| {
        row()
            .min_h(px(44.))
            .child(div().w(px(120.)).font_weight(FontWeight::SEMIBOLD).child(name))
            .child(meter(t, pct, tick, None).flex_1())
            .child(
                div()
                    .w(px(110.))
                    .text_right()
                    .text_color(if a.stale {
                        t.dim
                    } else {
                        t.usage(MeterState::for_sample(pct, forecast, false)).number
                    })
                    .child(if pct.is_some() { format!("{} {}", number(t, pct), unit(t)) } else { "–".to_owned() }),
            )
    };
    let mut limits = Rows::new(card(t), t, 16.).child(metric(limit.into(), a.pct, a.expected, a.runs_out.as_deref()));
    if let Some(d) = s.usage.limits.get(&a.folder) {
        for l in &d.other {
            limits = limits.child(metric(l.name.replace(" limit", ""), Some(l.used), l.expected, l.pace.as_deref()));
        }
    }
    div().flex().flex_col().text_size(px(14.)).child(cards).child(heading(t, "Limits")).child(limits)
}
impl OverviewView {
    pub(super) fn waiting_page(&self, t: &Theme, now: i64, window: &Window) -> Div {
        let narrow = window.viewport_size().width < px(900.);
        let mut page = div()
            .flex()
            .flex_col()
            .text_color(t.text)
            .text_size(px(14.))
            .gap(px(4.))
            .child(div().text_size(px(22.)).font_weight(FontWeight(680.)).child("Waiting for you"))
            .child(
                div()
                    .text_color(t.dim)
                    .text_size(px(13.))
                    .mb(px(18.))
                    .child("Chats in Orca that need you. They leave this list once you reply."),
            );
        let empty = StatusSnapshot::default();
        let s = self.snap.as_ref().unwrap_or(&empty);
        let chats = s.chats.iter().filter(|c| !c.hidden);
        if chats.clone().next().is_some() {
            let mut box_ = Rows::new(card(t), t, 16.);
            for (i, c) in chats.enumerate() {
                let paths = self.paths.clone();
                let ep = c.episode.clone();
                let meta = c.context();
                let actions = div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_none()
                    .child(button(t, ("open-orca", i), "Open in Orca", ButtonKind::Normal, true, |_, _, _| {
                        crate::open_orca()
                    }))
                    .child(
                        div()
                            .id(("hide", i))
                            .p(px(8.))
                            .text_color(t.dim)
                            .on_click(move |_, _, _| command(&paths, AppCommand::HideChat(ep.clone())))
                            .child("Hide")
                            .respond(t, Kind::Item),
                    );
                let (below, beside) = if narrow { (Some(actions), None) } else { (None, Some(actions)) };
                box_ = box_.child(
                    row()
                        .min_h(px(62.))
                        .py(px(10.))
                        .child(div().size(px(7.)).flex_none().rounded_full().bg(t.brand))
                        .child(
                            div()
                                .size(px(30.))
                                .rounded(px(9.))
                                .bg(t.selected)
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .overflow_hidden()
                                .child(match c.icon_png.as_deref().and_then(mini_display_core::icon::b64_decode) {
                                    Some(png) => gpui::img(std::sync::Arc::new(gpui::Image::from_bytes(
                                        gpui::ImageFormat::Png,
                                        png,
                                    )))
                                    .size(px(30.))
                                    .into_any_element(),
                                    None => {
                                        div().child(mini_display_core::orca::initials(&c.project)).into_any_element()
                                    }
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(3.))
                                .child(label(t, meta).truncate())
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(px(14.))
                                        .truncate()
                                        .child(if c.title.is_empty() { "Waiting".into() } else { c.title.clone() }),
                                )
                                .children(below),
                        )
                        .when(!narrow, |d| d.child(label(t, waited(now - c.since))))
                        .children(beside),
                );
            }
            page = page.child(box_);
        } else {
            page = page.child(label(t, "Nothing waiting."));
        }
        page
    }
    pub(super) fn usage_page(
        &self,
        t: &Theme,
        s: &StatusSnapshot,
        now: i64,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let narrow = window.viewport_size().width < px(1000.);
        let active = s.connected_over();
        let connection = if s.offline {
            format!("Offline · trying again in {} s", (s.retry_at.unwrap_or(now) - now).max(0))
        } else if let Some(transport) = active {
            let age = s.age(now).map_or_else(|| "reading usage".into(), |a| format!("updated {}", ago(a)));
            format!("Board connected over {} · {}", transport, age)
        } else if s.link == "no_adapter" {
            "Bluetooth unavailable".into()
        } else {
            "Board offline · usage still updates".into()
        };
        let header = div()
            .flex()
            .flex_shrink_0()
            .when(narrow, |d| d.flex_col().items_start())
            .when(!narrow, |d| d.items_start().justify_between())
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .when(narrow, |d| d.w_full().flex_shrink_0())
                    .when(!narrow, |d| d.flex_1())
                    .min_w_0()
                    .gap(px(4.))
                    .child(div().text_size(px(22.)).font_weight(FontWeight(680.)).child("Usage"))
                    .child(
                        div()
                            .debug_selector(|| "usage-connection".into())
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().flex_shrink_0().size(px(8.)).rounded_full().bg(if s.offline {
                                t.warn
                            } else if active.is_some() {
                                t.ok
                            } else {
                                t.mark
                            }))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .text_size(px(13.))
                                    .text_color(if s.offline { t.warn } else { t.dim })
                                    .child(connection),
                            ),
                    )
                    .when_some(
                        s.read_at.filter(|_| s.offline).and_then(|ts| DateTime::from_timestamp(ts, 0)),
                        |d, v| {
                            d.child(label(t, format!("Last updated {}", v.with_timezone(&Local).format("%-I:%M %p"))))
                        },
                    ),
            )
            .when(self.desk_status, |d| d.child(Self::desk_switcher(&self.paths, t, s, narrow)));
        let mut page = div().flex().flex_col().text_color(t.text).text_size(px(14.)).child(header);
        let mut active = div().flex().gap(px(14.)).when(narrow, |d| d.flex_col());
        let mut rest = Rows::new(card(t), t, 14.);
        let mut rows = s.accounts.iter().collect::<Vec<_>>();
        rows.sort_by_key(|a| if a.in_use { u8::from(a.provider == Provider::Codex) } else { 2 });
        for (i, a) in rows.into_iter().enumerate() {
            let page_id = Page::detail(&a.folder);
            let body = if a.in_use {
                hero(t, s, a, now, narrow)
            } else {
                let m = Metrics::new(s, a, now, a.period(), t.show_used);
                let missing = a.provider == Provider::Copilot && a.pct.is_none();
                let caption = if narrow { m.brief.clone() } else { m.caption.clone() };
                let recovery = (!a.stale && !narrow && m.state == MeterState::Limit)
                    .then(|| reset(a, now).to_lowercase())
                    .filter(|v| !v.is_empty());
                let status = if a.stale { t.dim } else { t.usage(m.caption_state).caption };
                div()
                    .relative()
                    .min_h(px(52.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(if narrow { 8. } else { 14. }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .w(px(if narrow { 101. } else { 140. }))
                            .child(glyph(t, a.provider, 14.))
                            .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(a.label.clone())),
                    )
                    .when(missing, |d| {
                        d.child(div().flex_1().text_right().text_color(t.dim).child(if a.unlimited() {
                            "Unlimited"
                        } else {
                            ""
                        }))
                    })
                    .when(!missing, |d| {
                        d.child(bar(t, a, &m).flex_1().min_w(px(24.))).child(
                            div()
                                .w(px(if narrow { 84. } else { 90. }))
                                .flex()
                                .justify_end()
                                .gap(px(4.))
                                .items_baseline()
                                .child(
                                    div()
                                        .text_color(if a.stale { t.dim } else { t.usage(m.state).number })
                                        .font_weight(FontWeight(650.))
                                        .text_size(px(16.))
                                        .child(number(t, a.pct)),
                                )
                                .when(a.pct.is_some(), |d| d.child(label(t, unit(t)).pb(px(2.)))),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .items_center()
                            .w(px(if narrow { 123. } else { 205. }))
                            .text_size(px(12.5))
                            .child(div().min_w_0().truncate().text_color(status).child(caption))
                            .when_some(recovery, |d, back| {
                                d.child(div().text_color(t.dim).child(format!(" · {back}")))
                            }),
                    )
            };
            let el = body
                .id(("account", i))
                .debug_selector(move || format!("usage-account-{i}"))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Navigate(page_id))))
                .respond(t, if a.in_use { Kind::Card } else { Kind::Row });
            if a.in_use {
                active = active.child(el)
            } else {
                rest = rest.child(el)
            }
        }
        if s.accounts.iter().any(|a| a.in_use) {
            page = page.child(heading(t, "In use")).child(active);
        }
        if !rest.is_empty() {
            page = page.child(heading(t, "Other accounts")).child(rest);
        }
        if !s.accounts.is_empty() && s.accounts.iter().all(|a| a.provider == Provider::Copilot) {
            return page;
        }
        let all = |days| money(s.usage.totals(None, days).as_ref());
        let partial = s.usage.missing > 0 || s.usage.sources.iter().any(|s| s.partial);
        let note = format!("Today {} · 7 days {} · 30 days {} · estimated at API prices", all(1), all(7), all(30));
        page.child(
            heading(t, if partial { "Spend (partial)" } else { "Spend" })
                .flex()
                .items_baseline()
                .justify_between()
                .flex_wrap()
                .child(div().text_size(px(12.)).font_weight(FontWeight::NORMAL).text_color(t.dim).child(note)),
        )
        .child(spend(t, &s.usage, narrow, now))
    }
    pub(in crate::ui) fn waiting_count(&self) -> usize {
        self.snap.as_ref().map_or(0, |s| s.chats.iter().filter(|c| !c.hidden).count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usage_keeps_the_percentage_and_the_age_of_the_right_account() {
        let status = StatusSnapshot { read_at: Some(3399), ..Default::default() };
        let row = AccountRowSnap { pct: Some(99), stale: true, read_at: Some(100), ..Default::default() };
        for t in [Theme::dark(), Theme::light()] {
            assert_ne!(number(&t, row.pct), "–");
            assert_eq!(value_color(&t, &row), t.dim);
            assert_eq!(forecast(&row, 3400), "Updated 55 min ago");
            assert_eq!(Metrics::new(&status, &row, 3400, WEEK_SECS, t.show_used).caption, "Updated 55 min ago");
        }
    }

    #[test]
    fn saved_windows_age_even_if_a_new_scan_fails() {
        assert_eq!(window_age(501, 500), Some(0));
        assert_eq!(window_age(500, 500), Some(1));
        assert_eq!(window_age(500, 605300), Some(2));
    }
    #[test]
    fn spend_handles_unavailable_and_thousands() {
        assert_eq!(money(None), "–");
        assert_eq!(money(Some(&Totals { usd: Some(12570.), ..Default::default() })), "$12,570");
    }
}
