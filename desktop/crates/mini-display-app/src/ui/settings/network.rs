use super::super::widgets::{icon, icon_button};
use super::*;
use gpui::{anchored, deferred, FontWeight};
use mini_display_ble::wifi;
pub(super) struct Sheet {
    fields: [TextFieldState; 2],
    error: Option<String>,
    nearby: Vec<wifi::Network>,
    request: std::time::Instant,
    scanning: bool,
    picked: bool,
    manual: bool,
    locked: bool,
    revealed: bool,
    connected: bool,
    retry_focus: bool,
}
impl Sheet {
    fn join_error(&mut self, reason: &str) {
        self.error = Some(message(reason, &self.fields[0].text()));
        self.retry_focus = self.locked;
    }
}

fn local_zone() -> String {
    // TZif v2+ stores the POSIX future rule on the final line.
    if let Ok(file) = std::fs::read("/etc/localtime") {
        if let Some(t) = file
            .split(|&b| b == b'\n')
            .rev()
            .nth(1)
            .and_then(|b| std::str::from_utf8(b).ok())
            .filter(|s| !s.is_empty() && s.len() <= 80 && s.bytes().all(|b| b.is_ascii_graphic()))
        {
            return t.into();
        }
    }
    let west = -mini_display_core::platform::utc_offset_secs() / 60;
    format!("LOC{}{}:{:02}", if west < 0 { "-" } else { "" }, west.abs() / 60, west.abs() % 60)
}

fn network() -> Option<String> {
    let setup = "/usr/sbin/networksetup";
    let devices = std::process::Command::new(setup).arg("-listallhardwareports").output().ok()?;
    let port = std::str::from_utf8(&devices.stdout)
        .ok()?
        .split("\n\n")
        .find(|block| block.contains("Hardware Port: Wi-Fi") || block.contains("Hardware Port: AirPort"))?
        .lines()
        .find_map(|line| line.strip_prefix("Device: "))?;
    let out = std::process::Command::new(setup).args(["-getairportnetwork", port]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let name = std::str::from_utf8(&out.stdout).ok()?.trim_end().split_once(": ")?.1;
    (!name.is_empty() && name != "<redacted>" && name.len() <= 32).then(|| name.into())
}

fn field_value(s: &str) -> TextFieldState {
    TextFieldState::new(s, 65, |c| !c.is_control())
}
fn message(code: &str, name: &str) -> String {
    match code {
        "auth" => "Wrong password".into(),
        "notfound" => format!("The board can’t see {name}. It needs 2.4 GHz and to be in range."),
        "server" => "Joined, but the board couldn’t start its link.".into(),
        "timeout" => "The board didn’t finish joining. Check the signal and try again.".into(),
        "storage" => "The board couldn’t save this network. Try again.".into(),
        "scan" => "The board couldn’t scan. Try again or type the network name.".into(),
        "link" | "setup" => "Check the USB cable or Bluetooth connection and try again.".into(),
        _ if code.contains("Bluetooth") => "Connect your board by USB or Bluetooth and try again.".into(),
        _ => code.to_string(),
    }
}

impl SettingsView {
    /// Also used by the setup guide.
    pub fn show_network(&mut self, cx: &mut Context<Self>) {
        if self.wifi_pending || !self.snap.as_ref().is_some_and(|s| s.can_provision) {
            return;
        }
        let request = std::time::Instant::now();
        self.wifi = Some(Sheet {
            fields: [field_value(""), field_value("")],
            error: None,
            nearby: Vec::new(),
            request,
            scanning: self.usb,
            picked: false,
            manual: false,
            locked: true,
            revealed: false,
            connected: false,
            retry_focus: false,
        });
        if self.usb {
            let root = self.paths.state_dir.clone();
            run_blocking(
                cx,
                move || wifi::scan(&root, network().as_deref()),
                move |v, result, cx| {
                    if let Some(s) = v.wifi.as_mut().filter(|w| w.request == request) {
                        s.scanning = false;
                        match result {
                            Ok(found) => s.nearby = found,
                            Err(e) => s.error = Some(message(&e.to_string(), "")),
                        }
                        cx.notify();
                    }
                },
            );
        } else if let Some(s) = &mut self.wifi {
            s.nearby = vec![
                wifi::Network("Studio".into(), -43, true),
                wifi::Network("Guest".into(), -61, false),
                wifi::Network("Downstairs".into(), -73, true),
            ];
        }
        cx.notify();
    }
    fn pick_network(&mut self, picked: Option<wifi::Network>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = &mut self.wifi else { return };
        s.manual = picked.is_none();
        s.picked = true;
        let wifi::Network(name, _, locked) = picked.unwrap_or_else(|| wifi::Network(String::new(), 0, true));
        s.fields = [field_value(&name), field_value("")];
        s.locked = locked;
        s.error = None;
        s.revealed = false;
        if locked {
            window.focus(&self.wifi_focus[usize::from(!s.manual)], cx);
        } else {
            window.focus(&self.reset_focus, cx);
        }
        cx.notify()
    }
    fn send_network(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.wifi_pending {
            return;
        }
        let Some(w) = &mut self.wifi else { return };
        if w.scanning || w.connected || !w.picked {
            return;
        }
        let ssid = w.fields[0].text();
        let pass = w.fields[1].text();
        if ssid.is_empty() || ssid.len() > 32 || pass.len() > 64 {
            w.error = Some("Check the network name and password.".into());
            cx.notify();
            return;
        }
        // The pending view removes the button and password field. Keep
        // Escape and Tab routed through the sheet after a failed join.
        window.focus(&self.reset_focus, cx);
        if !self.usb {
            w.error = Some("Demo only. No network was sent.".into());
            cx.notify();
            return;
        }
        self.wifi_pending = true;
        w.revealed = false;
        w.error = None;
        let root = self.paths.state_dir.clone();
        run_blocking(
            cx,
            move || wifi::provision(&root, &ssid, &pass, &local_zone()),
            |v, r, cx| {
                v.wifi_pending = false;
                if let Some(w) = &mut v.wifi {
                    if let Err(err) = r {
                        w.join_error(&err.to_string());
                    } else {
                        w.fields[1] = field_value("");
                        w.connected = true;
                    }
                }
                cx.notify()
            },
        );
        cx.notify()
    }
    pub(super) fn network_sheet(&mut self, t: &Theme, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.wifi.as_mut().is_some_and(|s| std::mem::take(&mut s.retry_focus)) {
            window.focus(&self.wifi_focus[1], cx);
        }
        let view = window.viewport_size();
        let s = self.wifi.as_ref().unwrap();
        let saved = wifi::known_network(&self.paths.state_dir);
        let current = saved.as_deref();
        let mut card = div()
            .id("wifi-sheet")
            .flex()
            .flex_col()
            .w(px(470.))
            .p(px(24.))
            .rounded(px(14.))
            .border_1()
            .border_color(t.line)
            .bg(t.panel)
            .text_color(t.text)
            .text_size(px(14.))
            .child(div().font_weight(FontWeight(650.)).text_size(px(17.)).child(if s.picked && !s.manual {
                s.fields[0].text()
            } else {
                if current.is_some() {
                    "Change network".into()
                } else {
                    "Set up Wi-Fi".into()
                }
            }))
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(13.))
                    .text_color(t.dim)
                    .child("The board uses your network’s 2.4 GHz band. Most home Wi-Fi has one."),
            );
        if !s.picked {
            let mut list = div().id("nearby").flex().flex_col().overflow_y_scroll().max_h(px(208.)).mt(px(16.));
            if s.nearby.is_empty() {
                use gpui::{percentage, Animation, AnimationExt, Transformation};
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .py(px(14.))
                        .text_color(t.dim)
                        .when(s.scanning && !crate::ui::interaction::reduce_motion(), |d| {
                            d.child(icon("refresh-cw", 14., t.dim).with_animation(
                                "network-scan-spinner",
                                Animation::new(std::time::Duration::from_millis(950)).repeat(),
                                |v, d| v.with_transformation(Transformation::rotate(percentage(d))),
                            ))
                        })
                        .child(if s.scanning {
                            format!("Looking for networks on your board…  {} s", s.request.elapsed().as_secs())
                        } else {
                            "No networks found.".to_string()
                        }),
                );
            }
            for (i, n) in s.nearby.iter().enumerate() {
                let ap = n.clone();
                let strength = match n.1 {
                    -54.. => 4,
                    -66.. => 3,
                    -78.. => 2,
                    _ => 1,
                };
                let mut bars = div().flex().items_end().gap(px(2.));
                for j in 0..4 {
                    bars = bars.child(div().rounded(px(1.)).w(px(3.)).h(px(4. + 3. * j as f32)).bg(if j < strength {
                        t.text
                    } else {
                        t.line
                    }));
                }
                list = list.child(
                    div()
                        .id(("nearby-ap", i))
                        .debug_selector(move || format!("nearby-{i}"))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(10.))
                        .rounded(px(6.))
                        .h(px(40.))
                        .flex_shrink_0()
                        .child(div().flex_1().truncate().child(n.0.clone()))
                        .when(current == Some(n.0.as_str()), |d| d.child(super::profiles::chip(t, "Current", t.dim)))
                        .when(n.2, |d| d.child(icon("lock", 14., t.dim)))
                        .child(bars)
                        .on_click(cx.listener(move |v, _, w, cx| v.pick_network(Some(ap.clone()), w, cx)))
                        .respond(t, Kind::Row),
                );
            }
            card = card.child(list).child(
                div()
                    .mt(px(12.))
                    .flex()
                    .gap(px(8.))
                    .child(button(
                        t,
                        "rescan",
                        "Rescan",
                        ButtonKind::Normal,
                        !s.scanning,
                        cx.listener(|v, _, _, cx| v.show_network(cx)),
                    ))
                    .child(button(
                        t,
                        "other",
                        "Other network…",
                        ButtonKind::Normal,
                        true,
                        cx.listener(|v, _, w, cx| v.pick_network(None, w, cx)),
                    )),
            );
        } else if s.connected || self.wifi_pending {
            let status = if s.connected {
                format!("Connected · {}", s.fields[0].text())
            } else if wifi::joining(&self.paths.state_dir) {
                format!("Joining {}…", s.fields[0].text())
            } else {
                "Sending to the board…".into()
            };
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .mt(px(20.))
                    .when(s.connected, |d| d.child(icon("check", 18., t.text)))
                    .child(status),
            );
        }
        for (i, name) in ["Network", "Password"].into_iter().enumerate() {
            if !s.picked || self.wifi_pending || s.connected || (i == 0 && !s.manual) || (i == 1 && !s.locked) {
                continue;
            }
            let focus = self.wifi_focus[i].clone();
            let focused = focus.is_focused(window);
            let state = &s.fields[i];
            let text = if i == 1 && !s.revealed { "•".repeat(state.text().chars().count()) } else { state.text() };
            let mut body = div().flex().items_center().min_w_0().overflow_hidden();
            if focused && !state.all_selected() {
                let x = state.caret();
                body = body
                    .child(text.chars().take(x).collect::<String>())
                    .child(div().h(px(15.)).w(px(1.)).bg(t.text))
                    .child(text.chars().skip(x).collect::<String>());
            } else {
                body = body.child(div().when(focused, |d| d.bg(t.selected)).child(text));
            }
            card = card.child(div().text_size(px(12.)).mt(px(16.)).mb(px(4.)).text_color(t.dim).child(name)).child(
                div()
                    .id(("network-field", i))
                    .debug_selector(move || format!("network-field-{i}"))
                    .track_focus(&focus)
                    .flex()
                    .items_center()
                    .bg(t.surface)
                    .rounded(px(7.))
                    .border_1()
                    .border_color(t.line)
                    .child(crate::ui::interaction::ring(&focus, 7.))
                    .px(px(10.))
                    .h(px(34.))
                    .cursor_text()
                    .child(body.flex_1())
                    .when(i == 1, |d| {
                        d.child(icon_button(
                            t,
                            "show-password",
                            if s.revealed { "eye-off" } else { "eye" },
                            if s.revealed { "Hide password" } else { "Show password" },
                            true,
                            cx.listener(|v, _, _, cx| {
                                if let Some(w) = &mut v.wifi {
                                    w.revealed = !w.revealed;
                                }
                                cx.notify();
                            }),
                        ))
                    })
                    .on_click(move |_, w, cx| w.focus(&focus, cx))
                    .on_key_down(cx.listener(move |v, e: &KeyDownEvent, w, cx| {
                        if v.wifi_pending {
                            return;
                        }
                        if v.sheet_key(e, w, cx) {
                            return;
                        }
                        let Some(sheet) = v.wifi.as_mut() else { return };
                        let f = &mut sheet.fields[i];
                        let k = &e.keystroke;
                        match k.key.as_str() {
                            "escape" => v.wifi = None,
                            "enter" if i == 0 => w.focus(&v.wifi_focus[1], cx),
                            "enter" => v.send_network(w, cx),
                            "a" if k.modifiers.secondary(cx) => f.select_all(),
                            "v" if k.modifiers.secondary(cx) => {
                                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                                    f.insert(&text)
                                }
                            }
                            "backspace" => f.backspace(),
                            "delete" => f.delete(),
                            "left" => f.left(),
                            "right" => f.right(),
                            "home" => f.home(),
                            "end" => f.end(),
                            _ if k.modifiers.control || k.modifiers.platform => {}
                            "space" => f.insert(" "),
                            key => {
                                let c = k.key_char.as_deref().unwrap_or(key);
                                if c.chars().count() == 1 {
                                    f.insert(c)
                                }
                            }
                        }
                        cx.stop_propagation();
                        cx.notify();
                    })),
            );
        }
        card = card.when_some(s.error.clone(), |d, msg| d.child(div().mt(px(8.)).text_color(t.bad).child(msg))).child(
            div()
                .mt(px(16.))
                .flex()
                .justify_end()
                .gap(px(8.))
                .when(
                    self.usb && !s.picked && !s.scanning && wifi::known_network(&self.paths.state_dir).is_some(),
                    |d| {
                        d.child(button(
                            t,
                            "wifi-forget",
                            "Forget Wi-Fi",
                            ButtonKind::Destructive,
                            self.snap.as_ref().is_some_and(|v| v.can_provision) && !self.wifi_pending,
                            cx.listener(|v, _, _, cx| {
                                v.wifi = None;
                                v.wifi_pending = true;
                                let root = v.paths.state_dir.clone();
                                run_blocking(
                                    cx,
                                    move || mini_display_ble::wifi::command(&root, &["wifi-forget".to_owned()]),
                                    |v, r, _| {
                                        v.wifi_pending = false;
                                        v.notice = Some(match r {
                                            Ok(()) => (Tone::Ok, "Wi-Fi forgotten.".into()),
                                            Err(e) => (Tone::Bad, e.to_string()),
                                        });
                                    },
                                );
                            }),
                        ))
                        .child(div().flex_1())
                    },
                )
                .child(button(
                    t,
                    "wifi-cancel",
                    if s.connected { "Done" } else { "Cancel" },
                    ButtonKind::Normal,
                    !self.wifi_pending,
                    cx.listener(|v, _, _, cx| {
                        v.wifi = None;
                        cx.notify()
                    }),
                ))
                .when(s.picked && !s.connected && !self.wifi_pending, |d| {
                    d.child(button(
                        t,
                        "wifi-back",
                        "Back",
                        ButtonKind::Normal,
                        true,
                        cx.listener(|v, _, window, cx| {
                            window.focus(&v.reset_focus, cx);
                            if let Some(s) = &mut v.wifi {
                                s.picked = false;
                                s.fields[1] = field_value("");
                                s.error = None;
                            }
                            cx.notify()
                        }),
                    ))
                    .child(button(
                        t,
                        "wifi-send",
                        "Join",
                        ButtonKind::Primary,
                        !s.scanning && !s.fields[0].text().is_empty(),
                        cx.listener(|v, _, w, cx| v.send_network(w, cx)),
                    ))
                }),
        );
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .id("wifi-backdrop")
                    .track_focus(&self.reset_focus)
                    .on_key_down(cx.listener(|v, e: &KeyDownEvent, w, cx| {
                        if v.sheet_key(e, w, cx) {
                            return;
                        }
                        if e.keystroke.key == "escape" {
                            v.wifi = None;
                            cx.notify();
                            cx.stop_propagation()
                        }
                    }))
                    .occlude()
                    .w(view.width)
                    .h(view.height)
                    .bg(with_alpha(t.surface, 0.74))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(card),
            ),
        )
        .with_priority(3)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{click, home};
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn selecting_networks_preserves_retry_and_clears_the_previous_password(cx: &mut TestAppContext) {
        let paths = home("nearby");
        let (view, cx) = cx.add_window_view(move |_, cx| SettingsView::with_usb(paths, Page::Device, false, cx));
        cx.simulate_resize(gpui::size(px(1020.), px(720.)));
        view.update(cx, |v, cx| {
            v.snap = Some(StatusSnapshot {
                link: "connected".into(),
                device_mini: true,
                can_provision: true,
                ..Default::default()
            });
            v.show_network(cx);
        });
        click(cx, "nearby-0");
        click(cx, "network-field-1");
        cx.simulate_keystrokes("a b c");
        click(cx, "show-password");
        view.read_with(cx, |v, _| assert!(v.wifi.as_ref().unwrap().revealed));
        click(cx, "wifi-send");
        view.read_with(cx, |v, _| {
            let sheet = v.wifi.as_ref().unwrap();
            assert_eq!(sheet.fields[1].text(), "abc");
            assert!(sheet.error.is_some());
        });
        click(cx, "wifi-back");
        view.read_with(cx, |v, _| assert!(!v.wifi.as_ref().unwrap().picked));
        click(cx, "nearby-1");
        view.read_with(cx, |v, _| {
            let sheet = v.wifi.as_ref().unwrap();
            assert_eq!(sheet.fields[0].text(), "Guest");
            assert!(sheet.picked && !sheet.locked && sheet.fields[1].text().is_empty());
        });
        click(cx, "wifi-back");
        click(cx, "other");
        view.read_with(cx, |v, _| {
            let sheet = v.wifi.as_ref().unwrap();
            assert!(sheet.manual && !sheet.revealed && sheet.fields[1].text().is_empty());
        });
        click(cx, "wifi-cancel");
        view.read_with(cx, |v, _| assert!(v.wifi.is_none()));
    }

    #[gpui::test]
    fn escape_closes_after_join_controls_disappear_and_the_board_reports_an_error(cx: &mut TestAppContext) {
        let paths = home("join-focus");
        let (view, cx) = cx.add_window_view(move |_, cx| SettingsView::with_usb(paths, Page::Device, false, cx));
        cx.simulate_resize(gpui::size(px(1020.), px(720.)));
        view.update(cx, |v, cx| {
            v.snap = Some(StatusSnapshot { can_provision: true, ..Default::default() });
            v.show_network(cx);
        });
        click(cx, "nearby-0");
        click(cx, "network-field-1");
        cx.simulate_keystrokes("a b c");
        click(cx, "wifi-send");
        // Reproduce the async interval in which both the button and input
        // leave the focus tree, without touching the owner's network.
        view.update(cx, |v, cx| {
            v.wifi_pending = true;
            cx.notify();
        });
        cx.run_until_parked();
        view.update(cx, |v, cx| {
            v.wifi_pending = false;
            v.wifi.as_mut().unwrap().join_error("auth");
            cx.notify();
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("d");
        view.read_with(cx, |v, _| assert_eq!(v.wifi.as_ref().unwrap().fields[1].text(), "abcd"));
        cx.simulate_keystrokes("escape");
        view.read_with(cx, |v, _| assert!(v.wifi.is_none()));
    }

    #[test]
    fn network_errors_explain_the_failed_stage() {
        assert_eq!(message("auth", "Studio"), "Wrong password");
        assert!(message("notfound", "Studio").contains("Studio"));
        assert!(message("notfound", "Studio").contains("2.4 GHz"));
        assert!(message("server", "Studio").starts_with("Joined, but"));
        assert_ne!(message("timeout", "Studio"), message("auth", "Studio"));
    }
}
