use super::*;
use mini::{group, line};
use mini_display_core::weather::{self, Place};
#[derive(Default)]
pub(super) struct State {
    pub(super) query: String,
    city: bool,
    busy: bool,
    message: String,
    places: Vec<Place>,
    generation: u64,
}
extern "C" {
    fn mini_locate();
    fn mini_place(lat: *mut i32, lon: *mut i32, cancel: i32) -> i32;
}
impl SettingsView {
    fn choose_location(&mut self, place: Place) {
        self.location.places.clear();
        self.location.message = String::new();
        self.save(|s, _| {
            s.weather_location = Some(place.point);
            s.weather_city = place.label;
        });
    }
    fn locate_mac(&mut self, cx: &mut Context<Self>) {
        self.location.busy = true;
        self.location.city = false;
        self.location.message = "Requesting location…".into();
        self.location.generation += 1;
        let token = self.location.generation;
        // SAFETY: called from the app's main thread by an explicit click. The delegate
        // keeps the manager alive only for this one request.
        unsafe {
            mini_locate();
        }
        cx.spawn(async move |this, cx| {
            for attempt in 1..=60 {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let mut point = (0, 0);
                // SAFETY: still on the main thread and both out pointers are live.
                let status = unsafe { mini_place(&mut point.0, &mut point.1, i32::from(attempt == 60)) };
                if status != 0 || attempt == 60 {
                    let _ = this.update(cx, |v, cx| {
                        if v.location.generation != token {
                            return;
                        }
                        v.location.busy = false;
                        if status == 1 {
                            v.choose_location(Place { label: String::new(), point });
                        } else {
                            v.location.message =
                                "Location unavailable. Allow access in Privacy & Security or choose a city.".into();
                        }
                        cx.notify()
                    });
                    break;
                }
            }
        })
        .detach();
        cx.notify()
    }
    pub(super) fn weather_group(&self, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.settings;
        let w = &self.location;
        let mut rows = group(t).child(line(
            t,
            "Show weather",
            "The board checks Open-Meteo over Wi-Fi every 15 minutes.",
            Self::flip(t, "wx", s.weather_enabled, cx, |s, b| s.weather_enabled = b),
        ));
        if !s.weather_enabled {
            return rows;
        }
        if s.weather_location.is_some() {
            let message = match self.snap.as_ref() {
                Some(snap) if snap.connected_over().is_some() => weather_message(
                    snap.connections.weather_at,
                    mini_display_core::unix_now(),
                    snap.connections.wifi || snap.using_lan,
                ),
                _ => "Waiting for the board".into(),
            };
            rows = rows.child(line(t, "Forecast", message, div()));
        }
        let current = match s.weather_location {
            None => "Choose a location".into(),
            Some(_) if s.weather_city.is_empty() => "This Mac · approximate location".into(),
            Some(_) => s.weather_city.clone(),
        };
        rows = rows.child(line(
            t,
            "Location",
            current,
            div()
                .flex()
                .gap(px(6.))
                .child(button(
                    t,
                    "wx-mac",
                    "Use this Mac",
                    ButtonKind::Normal,
                    !w.busy,
                    cx.listener(|v, _, _, cx| v.locate_mac(cx)),
                ))
                .child(button(
                    t,
                    "wx-town",
                    "A city…",
                    ButtonKind::Normal,
                    !w.busy,
                    cx.listener(|v, _, _, cx| {
                        v.location.city = true;
                        v.location.message.clear();
                        cx.notify()
                    }),
                )),
        ));
        if w.city {
            rows = rows.child(line(
                t,
                "City",
                "",
                div().flex().gap(px(6.)).child(self.name_field(t, 4, &PathBuf::new(), None, cx)).child(button(
                    t,
                    "wx-find",
                    "Search",
                    ButtonKind::Small,
                    !w.busy,
                    cx.listener(|v, _, _, cx| {
                        v.commit_name();
                        let query = v.location.query.trim().to_owned();
                        if query.is_empty() {
                            v.location.message = "Type a city name first.".into();
                            cx.notify();
                            return;
                        }
                        v.location.busy = true;
                        v.location.places.clear();
                        v.location.message = "Searching…".into();
                        cx.notify();
                        run_blocking(
                            cx,
                            move || weather::lookup(&query),
                            |v, r, cx| {
                                v.location.busy = false;
                                v.location.message.clear();
                                match r {
                                    Ok(places) => v.location.places = places,
                                    Err(e) => v.location.message = e,
                                }
                                cx.notify()
                            },
                        )
                    }),
                )),
            ));
            for (i, p) in w.places.iter().enumerate() {
                let place = p.clone();
                rows = rows.child(line(
                    t,
                    p.label.clone(),
                    "",
                    button(
                        t,
                        ("wx-choice", i),
                        "Choose",
                        ButtonKind::Small,
                        true,
                        cx.listener(move |v, _, _, cx| {
                            v.choose_location(place.clone());
                            v.location.city = false;
                            cx.notify()
                        }),
                    ),
                ));
            }
        }
        if !w.message.is_empty() {
            rows = rows.child(div().py(px(6.)).text_size(px(12.5)).text_color(t.dim).child(w.message.clone()));
        }
        rows.child(line(
            t,
            "Units",
            "",
            Self::select(t, "units", &[(false, "°F"), (true, "°C")], s.weather_celsius, cx, |s, v| {
                s.weather_celsius = v
            }),
        ))
        .child(line(
            t,
            "Weather heads-ups",
            "Rain and freezing temperatures",
            button(
                t,
                "wx-alerts",
                "Notifications…",
                ButtonKind::Normal,
                true,
                cx.listener(|_, _, _, cx| cx.emit(Navigate(Page::Notifications))),
            ),
        ))
    }
}

fn weather_message(at: Option<i64>, now: i64, wifi: bool) -> String {
    match at {
        Some(t) if t < 0 => "The board couldn’t reach the weather service. It will retry automatically.".into(),
        Some(t) if t > 0 => match now.saturating_sub(t).max(0) / 60 {
            0 => "Last updated just now".into(),
            1 => "Last updated 1 minute ago".into(),
            m if m < 60 => format!("Last updated {m} minutes ago"),
            m => format!("Last updated {} h {} min ago", m / 60, m % 60),
        },
        _ if !wifi => "Connect the board to Wi-Fi to get the forecast.".into(),
        _ => "Waiting for the first update".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weather_uses_board_fetch_time_and_reports_failures() {
        assert!(weather_message(Some(-1), 3600, true).contains("couldn’t reach"));
        assert_eq!(weather_message(Some(3480), 3600, true), "Last updated 2 minutes ago");
        assert!(weather_message(None, 3600, false).contains("Wi-Fi"));
        assert!(weather_message(Some(0), 3600, true).contains("first update"));
    }
}
