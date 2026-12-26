//! The main window keeps the source page when showing an account.

use gpui::{div, prelude::*, px, Context, Entity, SharedString, Window};
use mini_display_core::Paths;

use super::flasher::FlasherView;
use super::interaction::{Kind, Respond};
use super::overview::OverviewView;
use super::settings::SettingsView;
use super::theme::{Theme, R_ITEM, R_PILL};
use super::widgets::icon;
use super::{chrome, Navigate, REFRESH};
use crate::{ipc, Page};

/// The app window.
pub struct AppView {
    page: Page,
    /// Dark appearance as last drawn.
    dark: Option<bool>,
    origin: Page,
    overview: Entity<OverviewView>,
    settings: Entity<SettingsView>,
    flasher: Entity<FlasherView>,
}

impl AppView {
    /// Build the views and open the requested page.
    pub fn new(paths: Paths, page: Page, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let overview = cx.new(|cx| OverviewView::new(paths.clone(), cx));
        let settings = cx.new(|cx| SettingsView::new(paths.clone(), Page::Device, cx));
        let flasher = cx.new(|cx| FlasherView::new(paths.clone(), cx));
        Self::build(paths, page, overview, settings, flasher, window, cx)
    }

    /// [`AppView::new`] from ready-made pages (tests and the demo swap the
    /// hardware out).
    pub fn build(
        paths: Paths,
        page: Page,
        overview: Entity<OverviewView>,
        settings: Entity<SettingsView>,
        flasher: Entity<FlasherView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&overview, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&overview, |v, _, n: &Navigate, cx| v.go(n.0, cx)).detach();
        cx.subscribe(&settings, |v, _, n: &Navigate, cx| v.go(n.0, cx)).detach();
        cx.subscribe(&flasher, |v, _, n: &Navigate, cx| v.go(n.0, cx)).detach();
        cx.observe_keystrokes(|v, event, window, cx| {
            let key = &event.keystroke;
            let mods = key.modifiers;
            if mods.platform && !mods.control && !mods.alt && !mods.shift {
                match key.key.as_str() {
                    "[" => v.back(window, cx),
                    "h" => cx.hide(),
                    _ => {}
                }
            }
        })
        .detach();
        let p = paths;
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor().timer(REFRESH).await;
            let pages = ipc::take_window_commands(&p);
            let r = this.update_in(cx, |v, window, cx| {
                if let Some(page) = pages.last() {
                    window.blur(cx);
                    v.go(*page, cx);
                    // The nonactivating status panel lives in a separate process.
                    // Ordering this window alone can leave its app in the background.
                    cx.activate(true);
                    window.activate_window();
                }
                let dark = Theme::for_appearance(window.appearance()).dark;
                if v.dark != Some(dark) {
                    v.dark = Some(dark);
                    cx.notify();
                }
            });
            if r.is_err() {
                break;
            }
        })
        .detach();
        let mut v = AppView { dark: None, page: Page::Overview, origin: Page::Accounts, overview, settings, flasher };
        v.go(page, cx);
        v
    }

    /// Page being displayed.
    pub fn page(&self) -> Page {
        self.page
    }

    /// Stay on the installation page while the board is being written.
    pub fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.flasher.read(cx).flashing() && page != self.page() {
            return;
        }
        if matches!(page, Page::Detail(_)) && !matches!(self.page, Page::Detail(_)) {
            self.origin = if self.page == Page::Overview { Page::Overview } else { Page::Accounts };
        }
        self.page = page;
        self.overview.update(cx, |v, cx| {
            v.show_waiting = page == Page::Waiting;
            cx.notify();
        });
        self.settings.update(cx, |s, cx| s.show(page, cx));
        if page == Page::Flash {
            self.flasher.update(cx, |f, cx| f.activate(cx));
        }
        cx.notify();
    }

    fn parent(&self) -> Option<Page> {
        match self.page {
            Page::Detail(_) => Some(self.origin),
            Page::Flash => Some(Page::Device),
            _ => None,
        }
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(parent) = self.parent() {
            if self.settings.read(cx).sheet_open() || self.flasher.read(cx).flashing() {
                return;
            }
            window.blur(cx);
            self.go(parent, cx);
        }
    }

    fn nav_item(
        &self,
        t: &Theme,
        page: Page,
        badge: Option<SharedString>,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let on = page == self.page
            || (page == self.origin && matches!(self.page, Page::Detail(_)))
            || (page == Page::Device && self.page == Page::Flash);
        let enabled = on || !locked;
        let item = div()
            .id(page.as_str())
            .debug_selector(move || format!("nav-{}", page.as_str()))
            .flex()
            .items_center()
            .gap(px(9.))
            .h(px(30.))
            .flex_shrink_0()
            .px(px(10.))
            .rounded(px(R_ITEM))
            .text_color(if on || enabled { t.text } else { t.dim })
            .when(on, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
            .when(enabled && page != self.page, |d| {
                d.on_click(cx.listener(move |v, event: &gpui::ClickEvent, window, cx| {
                    if matches!(event, gpui::ClickEvent::Mouse(_)) {
                        window.blur(cx);
                    }
                    v.go(page, cx)
                }))
            })
            .child(icon(
                page_icon(page),
                16.,
                match (on, enabled) {
                    (true, _) => gpui::rgb(0xd97757),
                    (false, true) => t.dim,
                    (false, false) => t.mark,
                },
            ))
            .child(div().flex_1().child(page.label()))
            .when_some(badge, |d, b| {
                d.child(
                    div()
                        .min_w(px(18.))
                        .h(px(18.))
                        .items_center()
                        .px(px(5.))
                        .rounded(px(R_PILL))
                        .bg(t.brand)
                        .text_color(t.count_ink)
                        .text_size(px(11.))
                        .flex()
                        .justify_center()
                        .child(b),
                )
            });
        if enabled {
            item.respond(t, if on { Kind::Selected } else { Kind::Item }).into_any_element()
        } else {
            item.into_any_element()
        }
    }

    fn sidebar(&self, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let locked = self.flasher.read(cx).flashing();
        let n = self.overview.read(cx).waiting_count();
        let link = self.overview.read(cx).snap.as_ref().and_then(|s| s.displayed_link());
        let group = |name: &'static str, status: bool| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(10.))
                .mt(px(12.))
                .h(px(20.))
                .text_size(px(11.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(t.dim)
                .child(name)
                .when(status, |d| {
                    d.child(
                        div()
                            .flex()
                            .gap(px(5.))
                            .items_center()
                            .text_color(t.dim)
                            .text_size(px(11.5))
                            .child(div().size(px(6.)).rounded_full().bg(if link.is_some() { t.ok } else { t.mark }))
                            .child(link.map(|s| format!("On {s}")).unwrap_or_else(|| "Offline".into())),
                    )
                })
        };
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .w(px(super::SIDEBAR_W))
            .flex_shrink_0()
            .p(px(10.))
            .pt(px(41.))
            .text_size(px(13.))
            .bg(t.bg)
            .border_r_1()
            .border_color(t.line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .pl(px(8.))
                    .gap(px(12.))
                    .mb(px(12.))
                    .text_size(px(15.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(t.text)
                    .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.start_window_move())
                    .child(super::mark().size(px(22.)))
                    .child("Mini Display"),
            )
            .child(self.nav_item(t, Page::Waiting, (n > 0).then(|| n.to_string().into()), locked, cx))
            .child(self.nav_item(t, Page::Overview, None, locked, cx))
            .child(self.nav_item(t, Page::Accounts, None, locked, cx))
            .child(group("Board", true))
            .child(self.nav_item(t, Page::Device, None, locked, cx))
            .child(self.nav_item(t, Page::Display, None, locked, cx))
            .child(self.nav_item(t, Page::Controls, None, locked, cx))
            .child(group("Alerts", false))
            .child(self.nav_item(t, Page::Notifications, None, locked, cx))
            .child(group("Mac", false))
            .child(self.nav_item(t, Page::MenuBar, None, locked, cx))
            .child(self.nav_item(t, Page::Desk, None, locked, cx))
            .child(self.nav_item(t, Page::Settings, None, locked, cx))
    }
}

/// The sidebar icon for a page.
fn page_icon(page: Page) -> &'static str {
    match page {
        Page::Waiting => "clock",
        Page::Overview => "gauge",
        Page::Device => "tablet",
        Page::Flash => "zap",
        Page::Accounts | Page::Detail(_) => "users",
        Page::Display => "sun",
        Page::Controls => "clawd",
        Page::Notifications => "bell",
        Page::MenuBar => "menubar",
        Page::Desk => "circle-dot",
        Page::Settings => "settings",
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::for_appearance(window.appearance());
        let body = {
            let content = match self.page {
                Page::Waiting | Page::Overview => self.overview.clone().into_any_element(),
                Page::Flash => self.flasher.clone().into_any_element(),
                _ => self.settings.clone().into_any_element(),
            };
            let page_h = window.viewport_size().height;
            let scroll = self.settings.read(cx).scroll.clone();
            div().size_full().flex().child(self.sidebar(&t, cx)).child(
                div()
                    .on_children_prepainted(move |_, w, _| super::interaction::reveal(&scroll, w))
                    .id(SharedString::from(format!("page-{}", self.page.command())))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .when(self.page != Page::Flash, |d| d.track_scroll(&self.settings.read(cx).scroll))
                    .overflow_y_scroll()
                    // At least the visible height, so a page can pin
                    // something to its foot; taller pages scroll.
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_h(page_h)
                            .w_full()
                            .max_w(px(1050.))
                            .mx_auto()
                            .debug_selector(|| "page-content".into())
                            .px(px(super::PAGE_PAD_X))
                            .pt(px(30.))
                            .pb(px(40.))
                            .when(self.parent().is_some(), |d| {
                                d.child(div().flex().mb(px(10.)).child(super::widgets::icon_button(
                                    &t,
                                    "go-back",
                                    "chevron-left",
                                    "Back ⌘[",
                                    !self.flasher.read(cx).flashing(),
                                    cx.listener(|v, _, w, cx| v.back(w, cx)),
                                )))
                            })
                            .child(content),
                    ),
            )
        };
        chrome(&t, body)
    }
}

#[cfg(test)]
mod tests {

    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    use super::*;
    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        cx.run_until_parked();
        let b = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} isn't on screen"));
        cx.simulate_click(b.center(), Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn sidebar_and_window_commands_switch_pages(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join(format!("cm-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::under(&root);
        std::fs::create_dir_all(&paths.state_dir).unwrap();
        let p = paths.clone();
        let (view, cx) = cx.add_window_view(move |window, cx| {
            let overview = cx.new(|cx| OverviewView::new(p.clone(), cx));
            let settings = cx.new(|cx| SettingsView::with_usb(p.clone(), Page::Device, false, cx));
            let flasher = cx.new(|cx| FlasherView::new(p.clone(), cx));
            AppView::build(p, Page::Overview, overview, settings, flasher, window, cx)
        });
        click(cx, "nav-accounts");
        view.read_with(cx, |v, _| assert_eq!(v.page(), Page::Accounts));

        ipc::send_window_command(&paths, Page::Settings).unwrap();
        cx.executor().advance_clock(REFRESH * 2);
        cx.run_until_parked();
        view.read_with(cx, |v, _| assert_eq!(v.page(), Page::Settings));

        cx.simulate_resize(gpui::size(px(720.), px(540.)));
        cx.run_until_parked();
        let appearance = cx.debug_bounds("mac-appearance-0").unwrap();
        let last = cx.debug_bounds("mac-appearance-2").unwrap();
        assert!(appearance.origin.x > px(340.), "appearance dropped under its label: {appearance:?}");
        assert!(last.right() < px(720.), "appearance clipped on the right");
        click(cx, "nav-overview");
        view.update(cx, |v, cx| v.go(Page::detail("a"), cx));
        view.read_with(cx, |v, _| assert_eq!(v.origin, Page::Overview));
        assert_eq!(Page::parse("hooks"), Some(Page::Accounts));
        assert_eq!(Page::parse("update"), Some(Page::Device));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The app window on the Overview, under `root`, with `config` and a
    /// status showing `shown`.
    fn overview_window<'a>(
        cx: &'a mut TestAppContext,
        root: &std::path::Path,
        config: &str,
        shown: &std::path::Path,
    ) -> (Paths, Entity<AppView>, Entity<OverviewView>, &'a mut VisualTestContext) {
        let _ = std::fs::remove_dir_all(root);
        let paths = Paths::under(root);
        std::fs::create_dir_all(&paths.state_dir).unwrap();
        std::fs::write(&paths.config_file, config).unwrap();
        let snap = ipc::StatusSnapshot {
            updated_at: mini_display_core::unix_now(),
            account: Some(shown.display().to_string()),
            ..Default::default()
        };
        ipc::write_status(&paths, &snap).unwrap();
        let p = paths.clone();
        let (view, cx) = cx.add_window_view(move |window, cx| {
            let overview = cx.new(|cx| OverviewView::new(p.clone(), cx));
            let settings = cx.new(|cx| SettingsView::with_usb(p.clone(), Page::Device, false, cx));
            let flasher = cx.new(|cx| FlasherView::new(p.clone(), cx));
            AppView::build(p, Page::Overview, overview, settings, flasher, window, cx)
        });
        let overview = view.read_with(cx, |v, _| v.overview.clone());
        (paths, view, overview, cx)
    }

    #[gpui::test]
    fn tab_and_shift_tab_follow_the_visible_sidebar_and_mouse_clears_the_ring(cx: &mut TestAppContext) {
        cx.update(super::super::keyboard_navigation);
        let root = std::env::temp_dir().join(format!("mini-keyboard-{}", std::process::id()));
        let (_, view, _, cx) = overview_window(cx, &root, "", &root);
        for (key, page) in [
            ("tab", "nav-waiting"),
            ("tab", "nav-overview"),
            ("tab", "nav-accounts"),
            ("tab", "nav-device"),
            ("shift-tab", "nav-accounts"),
        ] {
            cx.simulate_keystrokes(key);
            cx.run_until_parked();
            let focus = cx.debug_bounds("keyboard-target").unwrap();
            assert_eq!(focus.center(), cx.debug_bounds(page).unwrap().center(), "{page}");
        }
        cx.simulate_keystrokes("enter");
        cx.simulate_event(gpui::KeyUpEvent { keystroke: gpui::Keystroke::parse("enter").unwrap() });
        view.read_with(cx, |v, _| assert_eq!(v.page(), Page::Accounts));
        assert!(super::super::interaction::keyboard_mode());
        click(cx, "nav-device");
        view.read_with(cx, |v, _| assert_eq!(v.page(), Page::Device));
        assert!(!super::super::interaction::keyboard_mode());
        let _ = std::fs::remove_dir_all(root);
    }

    #[gpui::test]
    fn back_button_and_shortcut_return_to_the_origin(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join(format!("mini-back-{}", std::process::id()));
        let (_, view, _, cx) = overview_window(cx, &root, "", &root);
        let account = Page::detail("test-profile");
        view.update(cx, |v, cx| v.go(account, cx));
        cx.run_until_parked();
        click(cx, "go-back");
        view.read_with(cx, |v, _| assert_eq!(v.page(), Page::Overview));
        click(cx, "nav-accounts");
        view.update(cx, |v, cx| v.go(account, cx));
        cx.simulate_keystrokes("cmd-[");
        cx.run_until_parked();
        view.read_with(cx, |v, _| assert_eq!(v.page(), Page::Accounts));
        // Back on a top-level page has no destination.
        cx.simulate_keystrokes("cmd-[");
        cx.run_until_parked();
        view.read_with(cx, |v, _| assert_eq!((v.page(), v.parent()), (Page::Accounts, None)));
        view.update(cx, |v, cx| v.go(Page::Flash, cx));
        cx.simulate_keystrokes("cmd-[");
        cx.run_until_parked();
        view.read_with(cx, |v, _| assert_eq!(v.page(), Page::Device));
        let _ = std::fs::remove_dir_all(root);
    }

    #[gpui::test]
    fn usage_reflows_and_uses_the_window_after_live_resizing(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join(format!("mini-live-resize-{}", std::process::id()));
        let (claude, codex) = (root.join("acct"), root.join("codex"));
        let config = format!("config_dirs = {}\ncodex_dirs = {}\n", claude.display(), codex.display());
        let (paths, _view, _overview, cx) = overview_window(cx, &root, &config, &claude);
        let mut snap = ipc::StatusSnapshot {
            updated_at: mini_display_core::unix_now(),
            link: "connected".into(),
            ..Default::default()
        };
        for (d, is_codex) in [(&claude, false), (&codex, true)] {
            snap.accounts.push(ipc::AccountRowSnap {
                folder: d.display().to_string(),
                label: "Account".into(),
                provider: if is_codex {
                    mini_display_core::usage::Provider::Codex
                } else {
                    mini_display_core::usage::Provider::Claude
                },
                in_use: true,
                pct: Some(42),
                ..Default::default()
            });
        }
        ipc::write_status(&paths, &snap).unwrap();
        cx.executor().advance_clock(REFRESH);
        for (width, height) in [(1020., 720.), (720., 540.), (1440., 900.), (800., 620.), (1280., 720.)] {
            cx.simulate_resize(gpui::size(px(width), px(height)));
            cx.run_until_parked();
            let bounds = cx.debug_bounds("page-content").unwrap();
            assert!(bounds.right() <= px(width) && bounds.size.width <= px(1050.));
            if width < 1220. {
                assert_eq!(bounds.right(), px(width));
            }
            let connection = cx.debug_bounds("usage-connection").unwrap();
            let desk = cx.debug_bounds("desk-0").unwrap();
            if width < 920. {
                assert!(connection.bottom() <= desk.top(), "{connection:?} and {desk:?}");
            } else {
                assert!(connection.right() <= desk.left());
            }
            for codex in [false, true] {
                let meter = cx.debug_bounds(if codex { "weekly-meter-true" } else { "weekly-meter-false" }).unwrap();
                assert!(meter.size.width > px(200.) && meter.size.height == px(6.), "meter {meter:?} at {width}");
            }
            let first = cx.debug_bounds("usage-account-0").unwrap();
            let second = cx.debug_bounds("usage-account-1").unwrap();
            if width < 920. {
                assert!(
                    second.top() >= first.bottom() && first.size.height > px(120.),
                    "{first:?} and {second:?} at {width}"
                );
            } else {
                assert_eq!(first.top(), second.top());
                assert!(first.right() <= second.left());
            }
            assert_eq!(second.right(), bounds.right() - px(super::super::PAGE_PAD_X));
        }
        let _ = std::fs::remove_dir_all(root);
    }

    // What the header's one-line texts draw (`widgets::one_line`): with
    // gpui 0.2.2's own ellipsis the drop-down drew "Mos" and the account
    // line "~/." in any window. With two accounts and a long folder, the
    // account line gives way to the drop-down, which reads "Most recent"
    // in full from the default window up and keeps "Most" in the narrowest
    // (the test's text system is wider than the real fonts, which fit it
    // whole there too); each text is whole or a prefix ending in "…".
    // Narrow, wide, then narrow again, as a resize goes.
    #[gpui::test]
    fn stale_release_cannot_nudge_or_enable_an_unbundled_install(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join(format!("cm-app-fw-skip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::under(&root);
        std::fs::create_dir_all(&paths.state_dir).unwrap();
        let status = |latest: &str| {
            let snap = ipc::StatusSnapshot {
                updated_at: mini_display_core::unix_now(),
                latest_firmware: Some(latest.into()),
                device_firmware: Some("v1.0.0".into()),
                ..Default::default()
            };
            ipc::write_status(&paths, &snap).unwrap();
        };
        status("v999.0.0");
        let p = paths.clone();
        let (view, cx) = cx.add_window_view(move |window, cx| {
            let overview = cx.new(|cx| OverviewView::new(p.clone(), cx));
            let settings = cx.new(|cx| SettingsView::with_usb(p.clone(), Page::Device, false, cx));
            let flasher = cx.new(|cx| FlasherView::new(p.clone(), cx));
            AppView::build(p, Page::Overview, overview, settings, flasher, window, cx)
        });
        assert!(cx.debug_bounds("app-update").is_none());
        view.update(cx, |v, cx| v.go(Page::Device, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("download").is_none());
        assert!(cx.debug_bounds("go-update").is_none());
        view.update(cx, |v, cx| v.go(Page::Flash, cx));
        cx.executor().advance_clock(REFRESH * 3);
        cx.run_until_parked();
        assert!(cx.debug_bounds("local").is_none());
        if crate::board_software::bundled().is_none() {
            view.read_with(cx, |v, cx| {
                let f = v.flasher.read(cx);
                assert!(!f.image_ready() && !f.flashing());
            });
        }
        let _ = std::fs::remove_dir_all(root);
    }
}
