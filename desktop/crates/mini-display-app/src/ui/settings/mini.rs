use super::super::widgets::{menu_button, menu_row, popover_menu};
use super::*;
use gpui::{Corner, Div, FontWeight};
fn other_app_connected(home: &Path, id: Option<&str>) -> bool {
    let path = home.join(".config/clawdmeter/app-status.json");
    let Some(status) = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
    else {
        return false;
    };
    let connected = status["link"] == "connected";
    let recent = status["updated_at"]
        .as_i64()
        .is_some_and(|t| (0..=ipc::STATUS_ALIVE_SECS).contains(&(mini_display_core::unix_now() - t)));
    connected && recent && id.zip(status["board_id"].as_str()).is_none_or(|(a, b)| a == b)
}
fn bluetooth_hint(linked: bool, permission: bool, trying: bool, paired: bool) -> &'static str {
    if linked {
        "Paired with this Mac"
    } else if permission {
        "Mini Display needs Bluetooth permission"
    } else if trying {
        "Looking for the board"
    } else if paired {
        "Paired · waiting for a connection"
    } else {
        "Keep the board nearby to pair"
    }
}

fn setup_hint(linked: bool, permission: bool) -> &'static str {
    if permission {
        "Allow Bluetooth access or plug in a USB data cable to change Wi-Fi."
    } else if linked {
        "Wi-Fi setup is unavailable until the board is ready."
    } else {
        "Connect the board over Bluetooth or with a USB data cable to change Wi-Fi."
    }
}

pub(super) fn panel(t: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .rounded(px(10.))
        .border(px(0.5))
        .border_color(t.line)
        .bg(t.panel)
        .px(px(14.))
        .text_color(t.text)
        .text_size(px(14.))
}
pub(super) fn title(t: &Theme, name: &'static str, subtitle: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().text_color(t.text).text_size(px(22.)).font_weight(FontWeight(680.)).child(name))
        .child(div().text_color(t.dim).text_size(px(13.)).child(subtitle.into()))
}
pub(super) fn heading_group(t: &Theme, name: &'static str) -> Div {
    div()
        .mt(px(22.))
        .mb(px(8.))
        .pl(px(2.))
        .text_size(px(13.))
        .text_color(t.text)
        .font_weight(FontWeight(650.))
        .child(name)
}
pub(super) fn line(
    t: &Theme,
    name: impl Into<SharedString>,
    sub: impl Into<SharedString>,
    control: impl IntoElement,
) -> Div {
    let sub = sub.into();
    div()
        .flex()
        .items_center()
        .flex_wrap()
        .gap(px(16.))
        .min_h(px(52.))
        .py(px(9.))
        .border_b(px(0.5))
        .border_color(t.line)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(112.))
                .gap(px(3.))
                .child(div().text_size(px(13.5)).font_weight(FontWeight(550.)).child(name.into()))
                .when(!sub.is_empty(), |d| d.child(div().text_size(px(12.5)).text_color(t.dim).child(sub))),
        )
        .child(control)
}
fn offline_outline(t: &Theme) -> Div {
    div()
        .size(px(118.))
        .flex_shrink_0()
        .rounded(px(14.))
        .border_2()
        .border_dashed()
        .border_color(t.mark)
        .flex()
        .items_center()
        .justify_center()
        .child(icon("tablet", 28., t.mark))
}
impl SettingsView {
    pub(super) fn flip(
        t: &Theme,
        id: &'static str,
        on: bool,
        cx: &mut Context<Self>,
        change: impl Fn(&mut Settings, bool) + Copy + 'static,
    ) -> gpui::AnyElement {
        toggle(
            t,
            id,
            on,
            true,
            cx.listener(move |v, _, _, cx| {
                v.save(|s, _| change(s, !on));
                cx.notify()
            }),
        )
        .into_any_element()
    }
    pub(super) fn select<V: Clone + PartialEq + 'static>(
        t: &Theme,
        id: &str,
        opts: &[(V, &str)],
        now: V,
        cx: &mut Context<Self>,
        change: fn(&mut Settings, V),
    ) -> impl IntoElement {
        let target = cx.entity().downgrade();
        segmented(t, id, opts, &now, true, move |value, _, cx| {
            let _ = target.update(cx, |v, cx| {
                v.save(|s, _| change(s, value));
                cx.notify()
            });
        })
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pick(
        &self,
        t: &Theme,
        id: &'static str,
        choices: &[&'static str],
        selected: usize,
        window: &Window,
        cx: &mut Context<Self>,
        change: impl Fn(&mut Settings, usize) + Copy + 'static,
    ) -> Div {
        let mut el = div().flex().flex_col().items_end().child(menu_button(
            t,
            id,
            if id.starts_with("sound-") && window.viewport_size().width < px(860.) { 120. } else { 168. },
            choices.get(selected).copied().unwrap_or("None"),
            ButtonKind::Normal,
            true,
            cx.listener(move |v, _, w, cx| {
                v.picker = Some(id);
                w.focus(&v.picker_focus);
                cx.notify()
            }),
        ));
        if self.picker == Some(id) {
            let rows = choices
                .iter()
                .enumerate()
                .map(|(i, &name)| {
                    menu_row(
                        t,
                        format!("{id}-{i}"),
                        div().child(name),
                        if selected == i { "✓" } else { "" },
                        t.dim,
                        cx.listener(move |v, _, w, cx| {
                            v.picker = None;
                            w.blur();
                            v.save(|s, _| change(s, i));
                            cx.notify()
                        }),
                    )
                    .into_any_element()
                })
                .collect::<Vec<_>>();
            let me = cx.entity().downgrade();
            el = el.children(popover_menu(
                t,
                &format!("{id}-list"),
                &self.picker_focus,
                window.viewport_size(),
                Corner::TopRight,
                rows,
                move |_, cx| {
                    let _ = me.update(cx, |v, cx| {
                        v.picker = None;
                        cx.notify()
                    });
                },
            ));
        }
        el
    }
    fn levels(&self, t: &Theme, night: bool, cx: &mut Context<Self>) -> Div {
        let step = if night { self.settings.brightness_night } else { self.settings.brightness_day };
        let mut bars = div().flex().items_center();
        for i in 0..10u8 {
            let id = format!("{}-{}", if night { "night" } else { "day" }, i);
            bars = bars.child(
                div()
                    .id(SharedString::from(id))
                    .tooltip(crate::ui::widgets::tooltip(format!("Brightness {}", i + 1)))
                    .py(px(11.))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.save(|s, _| if night { s.brightness_night = i } else { s.brightness_day = i });
                        cx.notify()
                    }))
                    .on_mouse_move(cx.listener(move |v, ev: &gpui::MouseMoveEvent, _, cx| {
                        if !ev.dragging() || step == i {
                            return;
                        }
                        v.save(|s, _| if night { s.brightness_night = i } else { s.brightness_day = i });
                        cx.notify()
                    }))
                    .child(
                        div().relative().w(px(17.)).h(px(6.)).bg(if i <= step { t.fill } else { t.meter_track }).when(
                            i == step,
                            |d| {
                                d.child(
                                    div().absolute().top(px(-5.)).left(px(1.)).size(px(16.)).rounded_full().bg(t.text),
                                )
                            },
                        ),
                    )
                    .respond(t, Kind::Item),
            );
        }
        bars.child(div().w(px(24.)).text_right().text_size(px(13.)).text_color(t.text).child((step + 1).to_string()))
    }
    pub(super) fn display_pane(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let s = &self.settings;
        let screen = panel(t)
            .child(line(
                t,
                "Appearance",
                "Separate from this Mac’s",
                Self::select(
                    t,
                    "board-palette",
                    &[(false, "Dark"), (true, "Light")],
                    s.is_light_board(),
                    cx,
                    |s, v| s.theme = DeviceTheme::Preset(if v { themes::light() } else { themes::default_preset() }),
                ),
            ))
            .child(line(
                t,
                "Big number",
                "On each account's tile",
                Self::select(t, "percent-used", &[(false, "% left"), (true, "% used")], s.percent_used, cx, |s, v| {
                    s.percent_used = v
                }),
            ))
            .child(line(
                t,
                "Clock",
                if matches!(s.clock, ClockMode::Auto | ClockMode::Off) { "Follows this Mac" } else { "" },
                Self::select(
                    t,
                    "clock",
                    &[(ClockMode::Auto, "Auto"), (ClockMode::H12, "12-hour"), (ClockMode::H24, "24-hour")],
                    if s.clock == ClockMode::Off { ClockMode::Auto } else { s.clock },
                    cx,
                    |s, v| s.clock = v,
                ),
            ));
        let brightness = panel(t)
            .child(line(
                t,
                "Adjust",
                match s.brightness_mode {
                    0 => "Follows your Mac. Day and Night apply when its screen is unavailable.",
                    1 => "Uses the day and night levels for your time zone.",
                    _ => "Uses the levels you set below.",
                },
                Self::select(
                    t,
                    "auto-light",
                    &[(0, "Follow my Mac"), (1, "Sunrise and sunset"), (2, "Manual")],
                    s.brightness_mode,
                    cx,
                    |s, v| s.brightness_mode = v,
                ),
            ))
            .child(line(t, "Day", "", self.levels(t, false, cx)))
            .child(line(t, "Night", "", self.levels(t, true, cx)));
        let away = panel(t)
            .child(line(
                t,
                "Night clock",
                "While your Mac is locked, the board shows just the time, dimmed",
                Self::flip(t, "night-clock", s.night_clock, cx, |s, v| s.night_clock = v),
            ))
            .child(line(
                t,
                "Off or asleep",
                "After 2 minutes without word from your Mac",
                Self::select(
                    t,
                    "offline-clock",
                    &[(true, "Show the time"), (false, "Keep last usage")],
                    s.offline_clock,
                    cx,
                    |s, v| s.offline_clock = v,
                ),
            ));
        div()
            .flex()
            .flex_col()
            .child(title(t, "Display", "How the screen on your board looks"))
            .child(heading_group(t, "Look"))
            .child(screen)
            .child(heading_group(t, "Brightness"))
            .child(brightness)
            .child(heading_group(t, "Weather"))
            .child(self.weather_group(t, cx))
            .child(heading_group(t, "Night and when your Mac is away"))
            .child(away)
    }
    pub(super) fn controls_pane(&self, t: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let s = &self.settings;
        let clawd = panel(t)
            .child(line(
                t,
                "Energy",
                "How much he moves around",
                Self::select(
                    t,
                    "energy",
                    &[(1, "Calm"), (3, "Normal"), (5, "Lively")],
                    s.liveliness | 1,
                    cx,
                    |s, v| s.liveliness = v,
                ),
            ))
            .child(line(
                t,
                "Big face when idle",
                "His face fills the screen after a quiet stretch",
                self.pick(
                    t,
                    "big-face",
                    &["Never", "After 2 min", "After 5 min", "After 10 min", "After 30 min"],
                    ScreensaverAfter::ALL.iter().position(|x| *x == s.screensaver).unwrap_or(0),
                    window,
                    cx,
                    |s, i| s.screensaver = ScreensaverAfter::ALL[i],
                ),
            ));
        let mut buttons = panel(t);
        const ACTIONS: [ButtonAction; 5] = [
            ButtonAction::None,
            ButtonAction::Brightness,
            ButtonAction::DeskCycle,
            ButtonAction::NextAccount,
            ButtonAction::HideOrNight,
        ];
        for (b, id, name) in [
            (Button::Primary, "left-button", "Left button"),
            (Button::Pwr, "middle-button", "Power button"),
            (Button::Secondary, "right-button", "Right button"),
        ] {
            buttons = buttons.child(line(
                t,
                name,
                "",
                self.pick(
                    t,
                    id,
                    &["Nothing", "Brightness", "Desk status", "Next account", "Hide chats / night"],
                    ACTIONS.iter().position(|x| *x == s.buttons[b.index()]).unwrap_or(0),
                    window,
                    cx,
                    move |s, i| s.buttons[b.index()] = ACTIONS[i],
                ),
            ));
        }
        let knocks = panel(t).child(line(
            t,
            "Knock on the case",
            "Knock to open Desk status, then knock again or touch a choice",
            Self::flip(t, "knock", s.knock, cx, |s, v| s.knock = v),
        ));
        div()
            .flex()
            .flex_col()
            .child(title(t, "Clawd & buttons", "Clawd’s energy and the board’s buttons and knocks"))
            .child(heading_group(t, "Clawd"))
            .child(clawd.child(line(
                t,
                "Face on tap",
                "A tap on Clawd shows his big face",
                Self::flip(t, "tap-face", s.tap_face, cx, |s, v| s.tap_face = v),
            )))
            .child(heading_group(t, "Buttons"))
            .child(buttons)
            .child(heading_group(t, "Knocks"))
            .child(knocks.child(line(
                t,
                "Sensitivity",
                "",
                Self::select(
                    t,
                    "sensitivity",
                    &[(0, "Gentle"), (1, "Normal"), (2, "Firm")],
                    s.knock_sensitivity,
                    cx,
                    |s, v| s.knock_sensitivity = v,
                ),
            )))
    }
    fn commit_volume(&mut self, cx: &mut Context<Self>) {
        let Some(level) = self.volume_drag.take() else { return };
        self.save(|s, _| s.board_volume = level);
        if self.settings.board_volume == level && self.notice.is_none() {
            // The calibrated Strike is independent of the individual event picks.
            let sent = crate::preview::play(&self.paths.state_dir, 1, Some(level)).is_ok();
            self.sound_feedback = Some((6, std::time::Instant::now(), sent));
        }
        cx.notify();
    }

    fn volume_slider(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let level = self.volume_drag.unwrap_or(self.settings.board_volume);
        let x = level as f32 * 1.6;
        let release =
            |v: &mut Self, _: &gpui::MouseUpEvent, _: &mut Window, cx: &mut Context<Self>| v.commit_volume(cx);
        let mut rail = div()
            .id("board-volume")
            .relative()
            .w(px(176.))
            .h(px(28.))
            .flex()
            .items_center()
            .track_focus(&self.volume_focus)
            .on_key_down(cx.listener(move |v, ev: &gpui::KeyDownEvent, _, cx| {
                let value = match ev.keystroke.key.as_str() {
                    "left" | "down" => level.saturating_sub(10),
                    "right" | "up" => (level + 10).min(100),
                    "home" => 0,
                    "end" => 100,
                    _ => return,
                };
                cx.stop_propagation();
                v.volume_drag = Some(value);
                v.commit_volume(cx);
            }))
            .on_mouse_up(gpui::MouseButton::Left, cx.listener(release))
            .on_mouse_up_out(gpui::MouseButton::Left, cx.listener(release))
            .child(
                div()
                    .absolute()
                    .left(px(8.))
                    .top(px(11.))
                    .w(px(160.))
                    .h(px(6.))
                    .rounded_full()
                    .bg(t.meter_track)
                    .child(div().rounded_full().bg(t.fill).h_full().w(px(x))),
            )
            .child(div().absolute().top(px(6.)).left(px(x)).size(px(16.)).rounded_full().bg(t.text))
            .child(super::super::interaction::ring(&self.volume_focus, 6.));
        for value in (0u8..=100).step_by(10) {
            rail = rail.child(
                div()
                    .id(("level", value as usize))
                    .w(px(16.))
                    .h_full()
                    .flex_none()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |v, _, w, cx| {
                            w.focus(&v.volume_focus);
                            v.volume_drag = Some(value);
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(cx.listener(move |v, ev: &gpui::MouseMoveEvent, _, cx| {
                        if ev.dragging() && v.volume_drag.is_some() && v.volume_drag != Some(value) {
                            v.volume_drag = Some(value);
                            cx.notify();
                        }
                    })),
            );
        }
        div()
            .flex()
            .items_center()
            .child(rail)
            .child(div().w(px(44.)).text_right().text_size(px(13.)).text_color(t.text).child(format!("{level}%")))
    }

    pub(super) fn sound_pane(&self, t: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let s = &self.settings;
        let route = match (s.board_sound, s.desktop_chime) {
            (true, true) => 2,
            (_, true) => 1,
            _ => 0,
        };
        let mut sounds = panel(t).child(line(
            t,
            "Play sounds on",
            "",
            Self::select(t, "speaker", &[(0, "Board"), (1, "This Mac"), (2, "Both")], route, cx, |s, n| {
                s.board_sound = n != 1;
                s.desktop_chime = n != 0
            }),
        ));
        let connected = self.snap.as_ref().and_then(|snap| snap.connected_over()).is_some();
        sounds = sounds.child(line(
            t,
            "Volume",
            match self.sound_feedback.filter(|(id, time, _)| *id == 6 && time.elapsed().as_secs() < 2) {
                Some((_, _, false)) => "Couldn’t request a preview",
                Some(_) if !connected => "Board disconnected · Preview on this Mac only",
                _ => "Board volume. The Mac chime follows system volume.",
            },
            self.volume_slider(t, cx),
        ));
        let label = |name: &'static str, width: f32| {
            div().w(px(width)).flex_shrink_0().text_size(px(12.)).text_color(t.dim).child(name)
        };
        let narrow = window.viewport_size().width < px(860.);
        let column = if narrow { 48. } else { 58. };
        let menu = if narrow { 120. } else { 168. };
        let mut events = panel(t).child(
            div()
                .flex()
                .items_center()
                .h(px(36.))
                .child(div().flex_1())
                .child(label("Mac", column))
                .child(label("Board", column))
                .child(label("Sound", menu + 36.)),
        );
        let mac =
            [s.notify_chats, s.notify_back, s.notify_running_out, s.notify_limit, s.notify_questions, s.notify_weather];
        let board = [s.board_chats, s.board_back, s.board_warning, s.board_limit, s.board_questions, s.board_weather];
        for (i, id, name) in [
            (2, "sound-warning", "Running out"),
            (3, "sound-limit", "Limit reached"),
            (1, "sound-back", "An account is back"),
            (0, "sound-chat", "A chat is waiting"),
            (4, "sound-question", if narrow { "Agent question" } else { "An agent asks a question" }),
            (5, "sound-weather", "Weather heads-up"),
        ] {
            let current = s.event_sound(i);
            let mac_toggle = Self::flip(
                t,
                ["mac-chat", "mac-back", "mac-run", "mac-limit", "mac-question", "mac-weather"][i],
                mac[i],
                cx,
                move |s, v| match i {
                    0 => s.notify_chats = v,
                    1 => s.notify_back = v,
                    2 => s.notify_running_out = v,
                    3 => s.notify_limit = v,
                    4 => s.notify_questions = v,
                    _ => s.notify_weather = v,
                },
            );
            let board_toggle = Self::flip(
                t,
                ["board-chat", "board-back", "board-run", "board-limit", "board-question", "board-weather"][i],
                board[i],
                cx,
                move |s, v| match i {
                    0 => s.board_chats = v,
                    1 => s.board_back = v,
                    2 => s.board_warning = v,
                    3 => s.board_limit = v,
                    4 => s.board_questions = v,
                    _ => s.board_weather = v,
                },
            );
            let playing =
                self.sound_feedback.is_some_and(|(id, time, ok)| id == i && ok && time.elapsed().as_millis() < 1670);
            let help = if !connected {
                "Preview on this Mac only · Board disconnected"
            } else if s.desktop_chime {
                "Preview on the board and this Mac"
            } else {
                "Preview on the board"
            };
            let pick = self.pick(
                t,
                id,
                &["None", "Strike", "Rise", "Fall", "Pluck", "Glass", "Double tap", "Knock", "Chord"],
                current as usize,
                window,
                cx,
                move |s, n| {
                    if i < 3 {
                        s.sounds[i] = n as u8;
                    } else {
                        s.other_sounds[i - 3] = n as u8;
                    }
                },
            );
            let detail = match self.sound_feedback.filter(|(id, time, _)| *id == i && time.elapsed().as_secs() < 3) {
                Some((_, _, true)) if !connected => "Mac only · Board disconnected",
                Some((_, _, false)) => "Couldn’t request a preview",
                None if i == 5 && !s.weather_enabled => "Off in Display",
                None if i == 0 && !s.orca_chats => "Off in Desk & Orca",
                _ => "",
            };
            events = events.child(
                div()
                    .flex()
                    .items_center()
                    .min_h(px(52.))
                    .py(px(9.))
                    .border_b(px(0.5))
                    .border_color(t.line)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .pr(px(6.))
                            .text_size(px(13.5))
                            .font_weight(FontWeight(550.))
                            .child(name)
                            .when(!detail.is_empty(), |d| {
                                d.child(div().text_size(px(12.)).text_color(t.dim).child(detail))
                            }),
                    )
                    .child(div().w(px(column)).flex_none().child(mac_toggle))
                    .child(div().w(px(column)).flex_none().child(board_toggle))
                    .child(div().w(px(menu)).flex_none().child(pick))
                    .child(div().ml(px(8.)).flex_none().child(super::super::widgets::icon_button(
                        t,
                        ["play-chat", "play-back", "play-warning", "play-limit", "play-question", "play-weather"][i],
                        if playing { "volume-2" } else { "play" },
                        help,
                        current > 0,
                        cx.listener(move |v, _, _, cx| {
                            let sent = crate::preview::play(&v.paths.state_dir, current, None).is_ok();
                            v.sound_feedback = Some((i, std::time::Instant::now(), sent));
                            cx.notify();
                        }),
                    ))),
            );
        }
        sounds = sounds.child(line(
            t,
            "Quiet hours",
            if s.quiet_sound {
                "Mute both the Mac and board during these hours"
            } else {
                "Applies to the Mac and board"
            },
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .when(s.quiet_sound, |d| {
                    d.child(self.time_field(t, QuietEnd::From, cx)).child("to").child(self.time_field(
                        t,
                        QuietEnd::To,
                        cx,
                    ))
                })
                .child(Self::flip(t, "quiet-sound", s.quiet_sound, cx, |s, v| s.quiet_sound = v)),
        ));
        let mut accounts = panel(t);
        for (i, (dir, codex)) in s.accounts().enumerate() {
            accounts =
                accounts.child(line(t, self.account(dir, codex).label, "", self.toggle_account(t, i, dir, true, cx)));
        }
        div()
            .flex()
            .flex_col()
            .child(title(t, "Notifications & sounds", "What tells you, where, and how it sounds"))
            .child(heading_group(t, "Events"))
            .child(events)
            .child(heading_group(t, "Which accounts warn"))
            .child(accounts)
            .child(heading_group(t, "Sounds"))
            .child(sounds)
            .child(div().mt(px(10.)).child(self.test_notification(t, cx)))
    }
    pub(super) fn desk_pane(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let s = &self.settings;
        let snap = self.snap.clone().unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .child(title(t, "Desk & Orca", "Your desk status and chats from Orca"))
            .child(heading_group(t, "Desk status"))
            .child(
                panel(t)
                    .child(line(
                        t,
                        "Right now",
                        "Shown on the board and in the menu panel",
                        super::super::overview::OverviewView::desk_switcher(&self.paths, t, &snap, false),
                    ))
                    .child(line(
                        t,
                        "Tell my PM chat",
                        "Changing status sends a note to your PM chat in Orca",
                        Self::flip(t, "desk-status", s.desk_status, cx, |s, v| s.desk_status = v),
                    ))
                    .child(line(t, "Service address", "", self.name_field(t, 3, &PathBuf::new(), None, cx))),
            )
            .child(heading_group(t, "Orca"))
            .child(
                panel(t)
                    .child(line(
                        t,
                        "Show waiting chats",
                        "On the board, in the menu panel and on Usage",
                        Self::flip(t, "orca-chats", s.orca_chats, cx, |s, v| s.orca_chats = v),
                    ))
                    .child(line(
                        t,
                        "Project icons",
                        "Use the icons from Orca",
                        Self::flip(t, "project-icons", s.project_icons, cx, |s, v| s.project_icons = v),
                    )),
            )
    }
    fn miniature(&self, snap: Option<&ipc::StatusSnapshot>) -> Div {
        let light = self.settings.is_light_board();
        let color = |day, night| gpui::rgb(if light { day } else { night });
        let dim = color(0x6b6964, 0x8f8d88);
        let mut screen = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(px(4.))
            .p(px(9.))
            .size(px(152.))
            .rounded(px(16.))
            .bg(color(0xf9f8f5, 0x090909))
            .text_color(color(0x242421, 0xeeece7))
            .text_size(px(10.));
        let Some(data) = snap.filter(|s| s.connected_over().is_some() && !s.accounts.is_empty()) else {
            return screen
                .justify_center()
                .items_center()
                .child(super::super::mark().size(px(34.)))
                .child("Mini Display");
        };
        let time = chrono::Local::now();
        let h12 = match self.settings.clock {
            ClockMode::H12 => true,
            ClockMode::H24 => false,
            _ => mini_display_core::platform::prefers_12h(),
        };
        let active = match data.connected_over() {
            Some("USB") => "usb",
            Some("Wi-Fi") => "wifi",
            _ => "bluetooth",
        };
        let ink = color(0x242421, 0xeeece7);
        let waiting = data.chats.iter().filter(|c| !c.hidden).count();
        let (status, dot) = if waiting > 0 {
            (format!("{waiting} chat{}", if waiting == 1 { "" } else { "s" }), 0xe28054)
        } else {
            match data.desk.as_deref() {
                Some("here") => ("Here".into(), 0x9fbf7a),
                Some("phone") => ("Phone".into(), 0xe0a458),
                Some("away") => ("Away".into(), 0x8f8d88),
                _ => (String::new(), 0),
            }
        };
        let mut header = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .text_size(px(9.))
            .child(time.format(if h12 { "%-I:%M" } else { "%H:%M" }).to_string())
            .when(h12, |d| d.child(div().text_size(px(5.5)).text_color(dim).child(time.format("%p").to_string())))
            .child(icon(active, 6., ink).opacity(0.7))
            .child(div().flex().flex_1().justify_center().child(icon("clawd", 14., gpui::rgb(0xd97757))));
        if let Some((temp, code)) = data.connections.weather.filter(|_| self.settings.weather_enabled) {
            let deg = if self.settings.weather_celsius { f32::from(temp) / 10. } else { f32::from(temp) * 0.18 + 32. };
            let sky = match code {
                0 | 1 => "☀",
                51..=67 | 80..=82 => "☂",
                71..=77 | 85..=86 => "❄",
                _ => "☁",
            };
            header = header.child(div().mr(px(5.)).child(format!("{sky} {}°", deg.round() as i32)));
        }
        if !status.is_empty() {
            header = header.child(div().size(px(4.)).rounded_full().bg(gpui::rgb(dot))).child(status);
        }
        screen = screen.child(header);
        for pair in data.accounts.iter().take(4).collect::<Vec<_>>().chunks(2) {
            let mut group = div().flex().flex_1().gap(px(4.));
            for row in pair {
                let name = self.settings.account_label(&PathBuf::from(&row.folder)).unwrap_or(&row.label);
                let val =
                    row.pct.map(|p| if self.settings.percent_used { p.min(100) } else { 100u32.saturating_sub(p) });
                let mut tile = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .rounded(px(6.))
                    .bg(color(0xffffff, 0x242424))
                    .p(px(5.))
                    .justify_center()
                    .child(div().truncate().text_size(px(9.)).child(name.to_owned()))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight(620.))
                            .child(val.map_or_else(|| "–".into(), |n| format!("{n}%"))),
                    );
                if let Some(n) = val {
                    let used_up = row.pct.is_some_and(|p| p >= 100);
                    tile = tile.child(
                        div().h(px(3.)).rounded_full().bg(color(0xe6e5e1, 0x474743)).child(
                            div()
                                .h_full()
                                .rounded_full()
                                .w(gpui::relative(if used_up { 1. } else { n as f32 / 100. }))
                                .bg(gpui::rgb(if used_up { 0x7a3428 } else { 0xd97757 })),
                        ),
                    );
                }
                group = group.child(tile.when(row.stale, |d| d.text_color(dim)));
            }
            screen = screen.child(group);
        }
        screen
    }
    pub(super) fn board(&self, t: &Theme, _window: &Window, cx: &mut Context<Self>) -> Div {
        let snap = self.snap.as_ref();
        let env = snap.and_then(|v| v.device_env.as_deref());
        let name = if env.is_some() || snap.is_some_and(|s| s.connected_over().is_some()) {
            "AMOLED 2.16"
        } else {
            "Looking for your board"
        };
        let version = snap.and_then(|s| s.device_ver.clone());
        let links = snap.map(|s| s.connections.clone()).unwrap_or_default();
        let usb = links.usb;
        let lan = links.wifi || snap.is_some_and(|s| s.using_lan);
        let linked = snap.is_some_and(|s| s.bluetooth);
        let can_setup = snap.is_some_and(|s| s.can_provision);
        let ssid = mini_display_ble::wifi::known_network(&self.paths.state_dir)
            .or_else(|| snap.and_then(|s| s.device_name.as_deref())?.strip_prefix("Wi-Fi · ").map(str::to_owned));
        let needs_access = !linked && links.ble_needs_permission;
        let trying_ble = !needs_access && links.ble_pending;
        let active = snap.and_then(|s| s.connected_over()).map(|path| if path == "USB" { "USB cable" } else { path });
        let last = snap
            .and_then(|s| s.last_write_at)
            .map(|at| format!("Last update {} s ago", (chrono::Utc::now().timestamp() - at).max(0)))
            .unwrap_or_else(|| "Waiting for the first update".into());
        let backup = if active == Some("Wi-Fi") && usb {
            " · USB is ready if Wi-Fi drops"
        } else if active == Some("USB") && lan {
            " · Checking Wi-Fi"
        } else if (usb || lan) && linked {
            " · Bluetooth is ready if the link drops"
        } else {
            ""
        };
        let (summary, subtitle, color) = if let Some(path) = active {
            (format!("Sending usage over {path}"), format!("{last}{backup}"), t.ok)
        } else {
            (
                "Board is off or out of reach".into(),
                "It reconnects by itself over Wi-Fi, USB or Bluetooth when it’s back.".into(),
                t.mark,
            )
        };
        let power = if active.is_none() {
            "Battery –".into()
        } else {
            match (links.battery, links.vbus) {
                (Some(n), true) => format!("Battery {n}% · USB power"),
                (Some(n), false) => format!("Battery {n}%"),
                (None, true) => "USB power".into(),
                _ => "Battery –".into(),
            }
        };
        let info = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(5.))
            .child(
                div()
                    .flex()
                    .gap(px(9.))
                    .items_center()
                    .font_weight(FontWeight(620.))
                    .child(div().size(px(9.)).rounded_full().bg(color))
                    .child(summary),
            )
            .child(div().pl(px(18.)).text_size(px(12.5)).text_color(t.dim).child(subtitle))
            .child(div().pl(px(18.)).text_color(t.dim).text_size(px(13.)).child(power));
        let top = panel(t)
            .flex_row()
            .gap(px(20.))
            .items_center()
            .mt(px(18.))
            .py(px(14.))
            .child(if active.is_none() { offline_outline(t) } else { self.miniature(snap) })
            .child(info);
        let unavailable = ssid.is_some() && !lan && !links.wifi_pending;
        let radio = |glyph: &'static str, label: &'static str, on: bool, trying: bool, help: String| {
            use gpui::{percentage, Animation, AnimationExt, Transformation};
            let busy = glyph == "usb" && links.usb_busy;
            let problem = glyph == "wifi" && unavailable || busy;
            let status = if busy {
                "In use by another app"
            } else if on {
                "Connected"
            } else if trying {
                "Connecting…"
            } else if problem {
                "Can't reach"
            } else if glyph == "wifi" && ssid.is_none() {
                "Not set up"
            } else {
                "Not connected"
            };
            let mark = if on {
                t.ok
            } else if problem {
                t.warn
            } else {
                t.mark
            };
            let dot = if trying && !crate::ui::interaction::reduce_motion() {
                icon("refresh-cw", 12., t.dim)
                    .with_animation(
                        (
                            "link-spinner",
                            match glyph {
                                "wifi" => 0usize,
                                "usb" => 1,
                                _ => 2,
                            },
                        ),
                        Animation::new(Duration::from_millis(950)).repeat(),
                        |v, d| v.with_transformation(Transformation::rotate(percentage(d))),
                    )
                    .into_any_element()
            } else {
                div()
                    .size(px(8.))
                    .rounded_full()
                    .border_1()
                    .border_color(mark)
                    .when(on || problem, |d| d.bg(mark))
                    .into_any_element()
            };
            div()
                .flex()
                .items_center()
                .gap(px(11.))
                .min_h(px(65.))
                .py(px(9.))
                .when(glyph != "bluetooth", |d| d.border_b(px(0.5)).border_color(t.line))
                .child(
                    div()
                        .size(px(32.))
                        .rounded(px(8.))
                        .bg(t.surface)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(glyph, 17., t.text)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .gap(px(7.))
                                .items_center()
                                .font_weight(FontWeight(560.))
                                .child(label)
                                .when(active == Some(label), |d| d.child(profiles::chip(t, "In use", t.ok))),
                        )
                        .child(div().text_size(px(12.5)).text_color(t.dim).child(help)),
                )
                .when(!(glyph == "bluetooth" && needs_access), |row| {
                    row.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(12.5))
                            .text_color(if problem { t.warn } else { t.dim })
                            .child(dot)
                            .child(status),
                    )
                })
        };
        let mut wifi_text = match ssid.as_deref() {
            Some(n) if lan => format!(
                "{n} · {}",
                match links.signal {
                    Some(-60..=0) => "Strong signal",
                    Some(-72..=-61) => "Good signal",
                    Some(_) => "Weak signal",
                    None => "Connected",
                }
            ),
            Some(n) if unavailable => format!("{n} · the board isn’t answering"),
            Some(n) => n.into(),
            None => "Set up over USB or Bluetooth".into(),
        };
        if !can_setup && !unavailable && !self.wifi_pending {
            let hint = setup_hint(linked, needs_access);
            wifi_text = if ssid.is_some() { format!("{wifi_text}\n{hint}") } else { hint.into() };
        }
        let connection = panel(t)
            .child(radio(
                "usb",
                "USB cable",
                usb,
                links.usb_pending,
                if links.usb_busy {
                    "Plugged into this Mac"
                } else if usb {
                    "Plugged into this Mac · charging"
                } else if links.usb_pending {
                    "Identifying the board"
                } else {
                    "Not plugged into this Mac"
                }
                .into(),
            ))
            .child(radio("wifi", "Wi-Fi", lan, links.wifi_pending, wifi_text).child(button(
                t,
                "wifi",
                if unavailable && !can_setup {
                    "Try again"
                } else if ssid.is_some() {
                    "Change network…"
                } else {
                    "Set up Wi-Fi…"
                },
                ButtonKind::Normal,
                !self.wifi_pending && (unavailable || can_setup),
                cx.listener(move |v, _, w, cx| {
                    w.focus(&v.reset_focus);
                    if unavailable && !can_setup {
                        let _ = ipc::send_command(&v.paths, &AppCommand::RetryWifi);
                    } else {
                        v.show_network(cx)
                    }
                }),
            )))
            .child(
                radio(
                    "bluetooth",
                    "Bluetooth",
                    linked,
                    trying_ble,
                    bluetooth_hint(linked, needs_access, trying_ble, self.paths.ble_address_file().exists()).into(),
                )
                .when(needs_access, |row| {
                    row.child(button(
                        t,
                        "bluetooth-access",
                        "Open Bluetooth settings…",
                        ButtonKind::Normal,
                        true,
                        cx.listener(|_, _, _, cx| {
                            cx.open_url(
                                "x-apple.systempreferences:com.apple.preference.security?Privacy_BluetoothAlways",
                            );
                        }),
                    ))
                }),
            );
        let connection =
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .when(other_app_connected(&self.paths.home, snap.and_then(|s| s.board_id.as_deref())), |d| {
                    d.child(div().text_color(t.warn).text_size(px(13.)).child(
                        "Another display app is connected. Quit it before connecting this board to Mini Display.",
                    ))
                })
                .child(connection);
        let supported = crate::board_software::supports(env);
        let update = snap.is_some_and(|s| s.update_available().is_some());
        let bundle = crate::board_software::bundled();
        let detail = match bundle {
            Some(fw) if supported && version.as_deref() == Some(fw.version()) => {
                "Up to date · matches this app".to_owned()
            }
            Some(fw) if supported => format!("Included with Mini Display · {}", fw.version()),
            _ => crate::board_software::MISSING.to_owned(),
        };
        let mut software = panel(t)
            .child(line(
                t,
                "Board software",
                format!("{} · {detail}", version.as_deref().unwrap_or("–")),
                div().when(update && supported, |d| {
                    d.child(button(
                        t,
                        "check-board",
                        "Update…",
                        ButtonKind::Normal,
                        true,
                        cx.listener(|_, _, _, cx| cx.emit(Navigate(Page::Flash))),
                    ))
                }),
            ))
            .child(line(
                t,
                "Reinstall over USB",
                if supported {
                    "If the board won't start or connect. Plug it into this Mac first."
                } else {
                    crate::board_software::MISSING
                },
                button(
                    t,
                    "reinstall",
                    "Reinstall…",
                    ButtonKind::Normal,
                    supported,
                    cx.listener(|_, _, _, cx| cx.emit(Navigate(Page::Flash))),
                ),
            ))
            .child(line(
                t,
                "Forget this board",
                if usb { "Clears its pairing and Wi-Fi." } else { "Clears its pairing and Wi-Fi. Connect USB first." },
                button(
                    t,
                    "forget",
                    "Forget…",
                    ButtonKind::Destructive,
                    !self.device.busy && snap.and_then(|s| s.board_id.as_deref()).is_some_and(ipc::valid_board_id),
                    cx.listener(|v, _, _, cx| {
                        v.confirm_forget = v.snap.as_ref().and_then(|s| s.board_id.clone());
                        cx.notify()
                    }),
                ),
            ));
        let reset_id = snap.and_then(|s| s.board_id.clone()).filter(|id| ipc::valid_board_id(id));
        software = software.child(line(
            t,
            "Reset to factory settings",
            "Erases Wi-Fi, pairing and every setting on the board. The installed software stays.",
            button(
                t,
                "reset-board",
                "Reset…",
                ButtonKind::Destructive,
                reset_id.is_some(),
                cx.listener(move |v, _, w, cx| {
                    if let Some(id) = reset_id.clone() {
                        v.reset_sheet = Some(reset::Sheet::Confirm(id));
                        w.focus(&v.reset_focus);
                        cx.notify()
                    }
                }),
            ),
        ));
        if self.confirm_forget.is_some() {
            software = software.child(line(
                t,
                "Clear this board's pairing and Wi-Fi?",
                "You’ll need to set it up again.",
                div()
                    .flex()
                    .gap(px(8.))
                    .child(button(
                        t,
                        "cancel-forget",
                        "Cancel",
                        ButtonKind::Normal,
                        true,
                        cx.listener(|v, _, _, cx| {
                            v.confirm_forget = None;
                            cx.notify()
                        }),
                    ))
                    .child(button(
                        t,
                        "forget-now",
                        "Forget",
                        ButtonKind::Primary,
                        self.device.port.is_some(),
                        cx.listener(|v, _, _, cx| v.unpair(cx)),
                    )),
            ));
        }
        if let Some((tone, msg)) = &self.device.unpair {
            software = software.child(notice(t, *tone, msg.clone()));
        }
        let header = format!("{name} · {}", version.as_deref().unwrap_or("–"));
        let mut page = div().flex().flex_col().child(title(t, "Board", header)).child(top);
        if self.paths.state_dir.join("pair-again").exists() {
            page=page.child(panel(t).py(px(14.)).child("Pair your board")
                .child("Remove Mini Display in System Settings → Bluetooth if it’s still listed. Keep your board nearby.")
                .child(button(t,"pair-now","Pair again",ButtonKind::Primary,true,cx.listener(|v,_,_,cx|v.pair_again(cx)))));
        }
        for (label, content) in [("Connection", connection), ("Board software", software)] {
            page = page.child(heading_group(t, label)).child(content)
        }
        page
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_precedes_pairing_and_background_retries() {
        for trying in [true, false] {
            assert_eq!(bluetooth_hint(false, true, trying, true), "Mini Display needs Bluetooth permission");
        }
        assert_eq!(bluetooth_hint(true, false, false, true), "Paired with this Mac");
        assert_eq!(bluetooth_hint(false, false, true, true), "Looking for the board");
        assert!(setup_hint(false, true).contains("Allow Bluetooth"));
        assert!(setup_hint(false, false).contains("over Bluetooth"));
    }

    #[test]
    fn other_display_warning_expires_and_checks_board() {
        let root = std::env::temp_dir().join(format!("mini-other-{}", std::process::id()));
        let dir = root.join(".config/clawdmeter");
        std::fs::create_dir_all(&dir).unwrap();
        let write = |at| {
            std::fs::write(
                dir.join("app-status.json"),
                serde_json::json!({"board_id":"A","link":"connected","updated_at":at}).to_string(),
            )
            .unwrap()
        };
        write(mini_display_core::unix_now());
        assert!(other_app_connected(&root, Some("A")));
        assert!(!other_app_connected(&root, Some("B")));
        write(0);
        assert!(!other_app_connected(&root, None));
        std::fs::remove_dir_all(root).unwrap();
    }
}
