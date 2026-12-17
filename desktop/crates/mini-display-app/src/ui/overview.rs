//! The Usage page and shared refresh states for the menu panel.
pub(crate) mod usage;
use super::theme::Theme;
use super::widgets::{button, icon, ButtonKind};
use super::{command, live_status, Navigate, REFRESH};
use crate::ipc::{AccountRowSnap, AppCommand, StatusSnapshot};
use crate::{ago, Page};
use gpui::{div, prelude::*, px, relative, Context, EventEmitter, Rgba, SharedString, Window};
use mini_display_core::{Paths, Settings};
/// Follows the same live snapshot as the menu bar.
pub struct OverviewView {
    paths: Paths,
    pub(super) snap: Option<StatusSnapshot>,
    pub(super) show_waiting: bool,
    desk_status: bool,
    show_used: bool,
}
impl EventEmitter<Navigate> for OverviewView {}
impl OverviewView {
    /// Read now and follow the tray snapshot.
    pub fn new(paths: Paths, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(REFRESH).await;
            if this
                .update(cx, |v, cx| {
                    v.reload();
                    cx.notify()
                })
                .is_err()
            {
                break;
            }
        })
        .detach();
        let mut v = Self { paths, snap: None, show_waiting: false, desk_status: false, show_used: false };
        v.reload();
        v
    }
    fn reload(&mut self) {
        self.snap = live_status(&self.paths);
        if let Ok(settings) = Settings::load(&self.paths) {
            self.show_used = settings.menu_used;
            self.desk_status = settings.desk_status
        }
    }
}
impl Render for OverviewView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut t = Theme::for_appearance(window.appearance());
        t.show_used = self.show_used;
        if self.show_waiting {
            return self.waiting_page(&t, mini_display_core::unix_now(), window);
        }
        let mut page = self.usage_page(
            &t,
            self.snap.as_ref().unwrap_or(&StatusSnapshot::default()),
            mini_display_core::unix_now(),
            window,
            cx,
        );
        if self.snap.as_ref().is_none_or(|s| s.accounts.is_empty()) {
            page =
                page.child(div().flex().items_center().gap(px(10.)).child("Waiting for account usage").child(button(
                    &t,
                    "open-accounts",
                    "Accounts…",
                    ButtonKind::Normal,
                    true,
                    cx.listener(|_, _, _, cx| cx.emit(Navigate(Page::Accounts))),
                )));
        }
        page
    }
}
/// A `/usage` poll times out well before this.
const REFRESH_SETTLE_SECS: i64 = 3;
const REFRESH_GIVE_UP_SECS: i64 = 60;
/// A refresh pressed at `at` is over: the check ran (fresh numbers or a new
/// error) or never will. The Overview and the tray header show it as
/// checking until then.
pub fn refresh_settled(s: &StatusSnapshot, at: i64, now: i64) -> bool {
    s.read_at.is_some_and(|r| r >= at)
        || (!s.polling && now - at > REFRESH_SETTLE_SECS)
        || now - at > REFRESH_GIVE_UP_SECS
}

/// What the refresh button can do right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefreshState {
    /// A manual or scheduled usage check is running.
    Checking,
    /// A press checks right away.
    Ready,
    /// The provider paused scheduled checks until then (unix s).
    Paused(i64),
}

/// The refresh button's state for `s`; `pressed` is a press not yet served.
pub fn refresh_state(s: &StatusSnapshot, pressed: bool, now: i64) -> RefreshState {
    if s.polling || pressed {
        return RefreshState::Checking;
    }
    s.paused_until.filter(|u| *u > now).map_or(RefreshState::Ready, RefreshState::Paused)
}

fn waited(secs: i64) -> String {
    let m = secs.max(0) / 60;
    match m {
        0 => "just now".into(),
        1..=59 => format!("{m} min"),
        _ => format!("{} h {} min", m / 60, m % 60),
    }
}

impl OverviewView {
    /// Here / Phone / Away, as the Desk Status page switches it (it tells the
    /// PM chat too). The state being asked for is lit and dimmed until
    /// Desk Status agrees; unavailable when the server doesn't answer.
    pub(super) fn desk_switcher(root: &Paths, t: &Theme, s: &StatusSnapshot, narrow: bool) -> impl IntoElement {
        let current = s.desk.clone();
        let pending = s.desk_pending;
        let note = if s.desk.is_none() {
            "Desk Status unavailable"
        } else if s.desk_failed {
            "That didn't go through"
        } else {
            ""
        };
        let paths = root.clone();
        let seg = super::widgets::segmented(
            t,
            "desk",
            &[(String::from("here"), "Here"), (String::from("phone"), "Phone"), (String::from("away"), "Away")],
            &current.clone().unwrap_or_default(),
            current.is_some() && !pending,
            move |word, _, _| super::command(&paths, AppCommand::SetDesk(word)),
        );
        div()
            .flex()
            .when(narrow, |d| d.w_full().flex_wrap().items_center())
            .when(!narrow, |d| d.flex_col().items_end())
            .gap(px(6.))
            .child(seg)
            .when(!note.is_empty(), |d| {
                d.child(div().text_size(px(12.5)).text_color(if s.desk_failed { t.bad } else { t.dim }).child(note))
            })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_is_ready_during_local_backoff() {
        let s = StatusSnapshot { refresh_at: Some(1_100), ..Default::default() };
        assert_eq!(refresh_state(&s, false, 1_000), RefreshState::Ready);
        assert_eq!(refresh_state(&s, false, 1_100), RefreshState::Ready);
        assert_eq!(refresh_state(&s, true, 1_000), RefreshState::Checking);
        let polling = StatusSnapshot { polling: true, ..Default::default() };
        assert_eq!(refresh_state(&polling, false, 1_000), RefreshState::Checking);
        assert_eq!(refresh_state(&StatusSnapshot::default(), false, 0), RefreshState::Ready);
        let paused = StatusSnapshot { paused_until: Some(4_600), refresh_at: Some(4_600), ..Default::default() };
        assert_eq!(refresh_state(&paused, true, 1_000), RefreshState::Checking);
        assert_eq!(refresh_state(&paused, false, 4_600), RefreshState::Ready);
    }
}
