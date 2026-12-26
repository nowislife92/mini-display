//! Account details, Board and Settings.
//!
//! It edits the same config file the daemon reads (through
//! `ConfigFile`/`Settings`, which keep comments, unknown keys and hand-written
//! values), so a hand-edited config and the GUI never disagree. The daemon
//! re-reads the file every few seconds.

/// Preserve the filename and its parent in narrow review sheets.
fn display_path(path: &str, home: &std::path::Path) -> String {
    let text = tilde(path, home);
    let len = text.chars().count();
    if len > 43 {
        format!("…{}", text.chars().skip(len - 42).collect::<String>())
    } else {
        text
    }
}

#[test]
fn long_review_paths_keep_the_filename() {
    let home = std::path::Path::new("/Users/m");
    let path = format!("/Users/m/{}/home/settings.json", "界".repeat(55));
    let displayed = display_path(&path, home);
    assert!(displayed.ends_with("/home/settings.json"));
    assert_eq!(displayed.chars().count(), 43);
    assert_eq!(display_path("/Users/m/.claude/settings.json", home), "~/.claude/settings.json");
}

use super::interaction::{Kind, Respond};
mod add;
mod location;
mod mini;
mod network;
mod profiles;
mod reset;
mod review;
use std::path::{Path, PathBuf};

use std::time::Duration;

use mini_display_core::autostart::{self, LaunchMode};
use mini_display_core::config::{
    Button, ButtonAction, ClockMode, ConfigFile, DeviceTheme, QuietHours, ScreensaverAfter, TimeOfDay,
};

use gpui::{div, point, prelude::*, px, rgb, Context, EventEmitter, FocusHandle, KeyDownEvent, SharedString, Window};
use mini_display_core::themes;
use mini_display_core::{Paths, Settings};
use mini_display_flash::device::{self};

use super::text_field::{board_name_char, TextFieldState};
use super::theme::{Theme, FONT_MONO, R_ITEM, R_S};
use super::widgets::{button, icon, notice, segmented, toggle, ButtonKind, Tone};
use super::{command, live_status, run_blocking, Navigate, REFRESH};
use crate::diff::{line_diff, with_context, DiffLine};
use crate::errors;
use crate::hooks::install::{self as hooks, HookPlan, HookStatus};
use crate::ipc::{self, AppCommand, StatusSnapshot};
use crate::tilde;
use crate::Page;

struct HookRow {
    dir: PathBuf,
    status: HookStatus,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HookAction {
    Install,
    Remove,
}

struct HookPreview {
    action: HookAction,
    plans: Vec<HookPlan>,
}

/// How long "Sent" stays on the test alert button.
const TEST_ALERT_SENT: Duration = Duration::from_secs(3);
/// How long a test alert failure stays beside the button.
const TEST_ALERT_FAILED: Duration = Duration::from_secs(8);

#[derive(Default)]
struct DeviceState {
    port: Option<String>,
    busy: bool,
    /// Result of clearing the board's pairing over USB.
    unpair: Option<(Tone, String)>,
}

/// The settings pages.
pub struct SettingsView {
    pub(super) scroll: gpui::ScrollHandle,
    adding: Option<add::Sheet>,
    review: Option<review::Sheet>,
    paths: Paths,
    page: Page,
    /// One of this view's pages is on screen.
    visible: bool,
    snap: Option<StatusSnapshot>,
    settings: Settings,
    config_error: Option<String>,
    hooks: Vec<HookRow>,
    preview: Option<HookPreview>,
    hook_msg: Option<(Tone, String)>,
    /// The last test alert's outcome, shown on and beside its button for a
    /// few seconds. `Err` holds the reason it didn't reach the app.
    volume_drag: Option<u8>,
    volume_focus: FocusHandle,
    sound_feedback: Option<(usize, std::time::Instant, bool)>,
    test_alert: Option<Result<(), String>>,
    /// Bumped per test alert so an older reset timer leaves a newer result.
    test_alert_seq: u32,
    /// The binary the login entry launches (`None`: couldn't be
    /// determined). See [`mini_display_core::launch`].
    launch_exe: Option<PathBuf>,
    /// The binary the hooks run: the same, except an AppImage's copy under
    /// the state dir.
    hook_exe: Option<PathBuf>,
    device: DeviceState,
    /// Probe USB for a board (off in tests).
    usb: bool,
    autostart_on: bool,
    /// The login entry launches something other than [`Self::launch_exe`]
    /// (gone, or another copy): what it launches, if readable.
    autostart_stale: Option<Option<PathBuf>>,
    notice: Option<(Tone, String)>,
    /// The Accounts page's name fields, one focus per row (by position).
    name_focus: Vec<FocusHandle>,
    /// The name being edited: its account's folder and the field's state.
    name_edit: Option<(PathBuf, u8, TextFieldState)>,
    /// The Device page's Desk Status address field.
    picker: Option<&'static str>,
    picker_focus: FocusHandle,
    wifi: Option<network::Sheet>,
    wifi_focus: [FocusHandle; 2],
    wifi_pending: bool,
    location: location::State,
    reset_mac: bool,
    reset_sheet: Option<reset::Sheet>,
    reset_focus: FocusHandle,
    confirm_forget: Option<String>,
    confirm_update: Option<String>,
    account_options: Option<PathBuf>,
    /// The quiet hours' four number fields, by [`TimeField::index`].
    time_focus: [FocusHandle; 4],
    /// The digits typed into the focused one.
    time_draft: String,
    /// Which one is focused, as of the last render.
    time_focused: Option<TimeField>,
    ticks: u32,
}

impl EventEmitter<Navigate> for SettingsView {}

impl SettingsView {
    /// Build and load the config. USB is probed while the Device page is up.
    pub fn new(paths: Paths, page: Page, cx: &mut Context<Self>) -> Self {
        Self::with_usb(paths, page, true, cx)
    }

    /// [`SettingsView::new`]; `usb: false` never touches serial ports (tests).
    pub fn with_usb(paths: Paths, page: Page, usb: bool, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(REFRESH).await;
            if this.update(cx, |v, cx| v.tick(cx)).is_err() {
                break;
            }
        })
        .detach();
        let hook_exe = hooks::hook_binary(&paths.state_dir).ok();
        let scroll = gpui::ScrollHandle::new();
        let mut v = SettingsView {
            scroll,
            adding: None,
            review: None,
            settings: Settings::from_config(&ConfigFile::default(), &paths, None),
            paths,
            page,
            visible: false,
            snap: None,
            config_error: None,
            hooks: Vec::new(),
            preview: None,
            hook_msg: None,
            volume_drag: None,
            volume_focus: cx.focus_handle().tab_stop(true),
            sound_feedback: None,
            test_alert: None,
            test_alert_seq: 0,
            launch_exe: mini_display_core::launch::stable_launch_path().ok(),
            hook_exe,
            device: DeviceState::default(),
            usb,
            autostart_on: false,
            autostart_stale: None,
            notice: None,
            name_focus: (0..16).map(|_| cx.focus_handle().tab_stop(true)).collect(),
            name_edit: None,
            picker: None,
            picker_focus: cx.focus_handle(),
            wifi: None,
            wifi_pending: false,
            wifi_focus: [cx.focus_handle().tab_stop(true), cx.focus_handle().tab_stop(true)],
            location: location::State::default(),
            reset_mac: false,
            reset_sheet: None,
            reset_focus: cx.focus_handle(),
            confirm_forget: None,
            confirm_update: None,
            account_options: None,
            time_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            time_draft: String::new(),
            time_focused: None,
            ticks: 0,
        };
        v.reload();
        v.show(page, cx);
        v
    }

    pub(super) fn sheet_open(&self) -> bool {
        self.adding.is_some()
            || self.preview.is_some()
            || self.review.is_some()
            || self.reset_sheet.is_some()
            || self.wifi.is_some()
            || self.confirm_forget.is_some()
            || self.confirm_update.is_some()
            || self.account_options.is_some()
            || self.picker.is_some()
            || self.reset_mac
    }

    fn sheet_key(&self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if event.keystroke.key != "tab" {
            return false;
        }
        super::interaction::input(true, w);
        let start = w.focused(cx);
        // Keep the focus inside the active sheet. A full loop means this
        // sheet has no enabled actions (for instance during a reset).
        for _ in 0..256 {
            if event.keystroke.modifiers.shift {
                w.focus_prev(cx)
            } else {
                w.focus_next(cx)
            }
            if self.reset_focus.contains_focused(w, cx) {
                break;
            }
            if w.focused(cx) == start {
                w.focus(&self.reset_focus, cx);
                break;
            }
        }
        if !self.reset_focus.contains_focused(w, cx) {
            w.focus(&self.reset_focus, cx)
        }
        cx.stop_propagation();
        true
    }

    /// Switch pages, dismissing sheets tied to the previous page.
    pub fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        self.commit_name();
        self.account_options = None;
        self.hook_msg = None;
        self.picker = None;
        self.wifi = None;
        self.volume_drag = None;
        self.preview = None;
        self.confirm_forget = None;
        self.confirm_update = None;
        self.review = None;
        self.adding = None;
        if !matches!(self.reset_sheet, Some(reset::Sheet::Pending(..))) {
            self.reset_sheet = None;
        }
        self.scroll.set_offset(gpui::Point::default());
        self.reset_mac = false;
        self.page = page;
        self.visible = !matches!(page, Page::Waiting | Page::Overview | Page::Flash);
        if !self.visible {
            return;
        }
        self.page = page;
        self.reload();
        self.refresh_port();
        cx.notify();
    }

    fn reload(&mut self) {
        match Settings::load(&self.paths) {
            Ok(s) => {
                super::theme::select(s.app_appearance);
                self.settings = s;
                self.config_error = None;
            }
            Err(e) => {
                self.config_error = Some(format!(
                    "Couldn’t read {}: {e}",
                    tilde(&self.paths.config_file.display().to_string(), &self.paths.home)
                ))
            }
        }
        self.hooks = self
            .settings
            .config_dirs
            .iter()
            .map(|d| HookRow {
                dir: d.clone(),
                status: match &self.hook_exe {
                    Some(exe) => hooks::dir_status(d, exe),
                    None => HookStatus::Unreadable("Couldn’t locate the Mini Display executable.".into()),
                },
            })
            .collect();
        self.autostart_on = autostart::is_enabled(&self.paths.home, LaunchMode::Tray);
        self.autostart_stale = self
            .launch_exe
            .as_ref()
            .filter(|want| autostart::is_stale(&self.paths.home, LaunchMode::Tray, want))
            .map(|_| autostart::entry_exe(&self.paths.home, LaunchMode::Tray));
        self.snap = live_status(&self.paths);
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        self.poll_reset();
        self.ticks += 1;
        self.snap = live_status(&self.paths);
        // Pick up hand edits and other windows' changes every few seconds,
        // but never under an open diff preview.
        if self.ticks.is_multiple_of(6) && self.preview.is_none() {
            self.reload();
        }
        if self.ticks.is_multiple_of(4) {
            self.refresh_port();
        }
        cx.notify();
    }

    /// Change settings: re-read the file, apply the change, write only the
    /// keys whose value differs.
    fn save(&mut self, change: impl FnOnce(&mut Settings, &mut ConfigFile)) {
        let path = self.paths.config_file.clone();
        match write_settings(&self.paths, change) {
            Ok(()) => self.notice = None,
            Err(e) => self.notice = Some((Tone::Bad, errors::save_failed("settings", &path, &self.paths.home, &e))),
        }
        self.reload();
    }

    // The daemon owns the port. Listing ports must never interrupt its reads.
    fn refresh_port(&mut self) {
        if self.usb && self.page == Page::Device {
            self.device.port =
                crate::usb_install::selected_port(self.snap.as_ref().and_then(|s| s.board_id.as_deref()))
                    .map(|p| p.path);
        }
    }

    /// Clear every Bluetooth bond on the board (firmware `unpair`), so it
    /// can pair with this or another computer again.
    fn unpair(&mut self, cx: &mut Context<Self>) {
        let Some(port) = self.device.port.clone() else { return };
        self.device.busy = true;
        let Some(id) = self
            .confirm_forget
            .take()
            .filter(|s| ipc::valid_board_id(s) && self.snap.as_ref().and_then(|x| x.board_id.as_ref()) == Some(s))
        else {
            self.device.busy = false;
            self.device.unpair = Some((Tone::Bad, "Connect the board over Bluetooth and USB first.".into()));
            return;
        };
        let expected = id.clone();
        let request = format!("unpair-id {id}");
        let root = self.paths.state_dir.clone();
        self.device.unpair = None;
        run_blocking(
            cx,
            move || {
                let _lease =
                    crate::usb_install::lease(&root).map_err(|_| device::DeviceError::Busy { port: port.clone() })?;
                crate::usb_install::verify_port(&port, &expected)?;
                device::query_json(&port, &request, "unpair", Duration::from_millis(1500))
            },
            move |v, r, _| {
                v.device.busy = false;
                v.device.unpair = Some(match r {
                    Ok(Some(reply)) if reply["unpair"] == true => {
                        command(&v.paths, AppCommand::BoardReset(id));
                        (Tone::Ok,
                        "The board's pairing is cleared. Remove Mini Display from this computer's Bluetooth settings, \
                         then pair it again."
                            .into(),
                    )
                    }
                    Ok(Some(_)) => (Tone::Bad, "The USB board is different. Nothing was erased.".into()),
                    Ok(None) => (
                        Tone::Bad,
                        "No response from the device. Reconnect USB or update the firmware, then try again.".into(),
                    ),
                    Err(e) => (Tone::Bad, e.to_string()),
                });
            },
        );
    }

    /// The binary to set the hooks (`hooks`) or the login entry up with,
    /// or why not.
    fn launchable(&self, hooks: bool) -> Result<PathBuf, String> {
        let missing = || "Couldn’t locate the Mini Display executable.".to_owned();
        let exe = self.launch_exe.clone().ok_or_else(missing)?;
        if let Some(u) = mini_display_core::launch::unstable(&exe) {
            return Err(format!("Mini Display is running from {}. {}", u.location_noun(), u.advice()));
        }
        if hooks {
            self.hook_exe.clone().ok_or_else(missing)
        } else {
            Ok(exe)
        }
    }

    fn plan_hooks(&mut self, action: HookAction, dirs: Vec<PathBuf>) {
        self.hook_msg = None;
        let exe = match (action, self.launchable(true)) {
            (_, Ok(exe)) => exe,
            (HookAction::Install, Err(why)) => {
                self.hook_msg = Some((Tone::Bad, why));
                return;
            }
            // Removing doesn't write a path.
            (HookAction::Remove, Err(_)) => match self.hook_exe.clone() {
                Some(exe) => exe,
                None => return,
            },
        };
        let mut plans = Vec::new();
        for d in dirs {
            let plan = match action {
                HookAction::Install => hooks::plan_install(&d, &exe),
                HookAction::Remove => hooks::plan_uninstall(&d),
            };
            match plan {
                Ok(p) if p.changes() => plans.push(p),
                Ok(_) => {}
                Err(e) => {
                    let f = tilde(&d.join("settings.json").display().to_string(), &self.paths.home);
                    self.hook_msg = Some((Tone::Bad, format!("{f}: {e}")));
                    return;
                }
            }
        }
        if plans.is_empty() {
            self.hook_msg = Some((Tone::Ok, "No changes needed.".into()));
        } else {
            self.preview = Some(HookPreview { action, plans });
        }
    }

    fn apply_hooks(&mut self) {
        let Some(p) = self.preview.take() else { return };
        let mut done = 0;
        for plan in &p.plans {
            if let Err(e) = plan.apply() {
                // Files are written one by one: say which ones made it.
                let what = tilde(&plan.path.display().to_string(), &self.paths.home);
                let saved = match done {
                    0 => String::new(),
                    1 => " 1 other file was already saved.".into(),
                    n => format!(" {n} other files were already saved."),
                };
                self.hook_msg = Some((Tone::Bad, format!("Couldn’t write {what}. {e}{saved}")));
                self.reload();
                return;
            }
            done += 1;
        }
        let accounts = if done == 1 { "1 account".to_string() } else { format!("{done} accounts") };
        self.hook_msg = Some((
            Tone::Ok,
            match p.action {
                HookAction::Install => {
                    format!("Hooks installed in {accounts}. Your original settings are kept in settings.json.bak.")
                }
                HookAction::Remove => {
                    format!("Hooks removed from {accounts}. Your original settings are kept in settings.json.bak.")
                }
            },
        ));
        self.reload();
    }

    fn send_test_alert(&mut self, cx: &mut Context<Self>) {
        let path = self.paths.attention_file();
        let body = serde_json::json!({"m": "Mini Display test alert", "s": mini_display_core::attention::TEST_SESSION});
        let written =
            std::fs::create_dir_all(&self.paths.state_dir).and_then(|_| std::fs::write(&path, body.to_string()));
        self.test_alert = Some(match written {
            Ok(()) if self.snap.is_none() => Err("Mini Display isn’t running.".into()),
            Ok(()) => Ok(()),
            Err(e) => Err(format!("Couldn’t send it. {}", errors::io_message(&e))),
        });
        self.test_alert_seq += 1;
        let seq = self.test_alert_seq;
        let hold = if self.test_alert == Some(Ok(())) { TEST_ALERT_SENT } else { TEST_ALERT_FAILED };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(hold).await;
            let _ = this.update(cx, |v, cx| {
                if v.test_alert_seq == seq {
                    v.test_alert = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // ---------------------------------------------------------------- panes

    fn name_field(
        &self,
        t: &Theme,
        i: usize,
        dir: &PathBuf,
        initials: Option<String>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let focus = self.name_focus[i.min(self.name_focus.len() - 1)].clone();
        let menu = initials.is_some();
        let field = if menu { 2 } else { i as u8 };
        let limit = match field {
            2 => 4,
            3 => 160,
            4 => 60,
            _ => 12,
        };
        let editing = self.name_edit.as_ref().filter(|(d, m, _)| d == dir && *m == field).map(|(_, _, f)| f.clone());
        let saved = if menu && dir == &*mini_display_core::copilot::KEY {
            (!self.settings.copilot_label.is_empty()).then(|| self.settings.copilot_label.clone())
        } else if field == 1 {
            Some(self.account(&dir.to_path_buf(), mini_display_core::usage::Provider::Claude).label)
        } else if field == 3 {
            Some(self.settings.desk_url.clone())
        } else if field == 4 {
            Some(self.location.query.clone())
        } else {
            match field {
                2 => &self.settings.menu_labels,
                1 => &self.settings.mac_labels,
                _ => &self.settings.account_labels,
            }
            .iter()
            .find(|(d, _)| d == dir)
            .map(|(_, s)| s.clone())
        };
        let (text, color, count) = match &editing {
            Some(f) => (f.text(), t.text, f.count()),
            None => match &saved {
                Some(l) => (l.clone(), t.text, (l.chars().count(), limit)),
                None => (
                    initials.unwrap_or_else(|| {
                        mini_display_core::account_list::label(&mini_display_core::payload::account_name(
                            dir,
                            Some(&self.paths.home),
                        ))
                    }),
                    t.dim,
                    (0, limit),
                ),
            },
        };
        let caret = editing.as_ref().map(|f| f.caret());
        let all = editing.as_ref().is_some_and(TextFieldState::all_selected);
        let selection = t.selected;
        let text_shown = text.clone();
        let mut body = div().flex().items_center().min_w_0().overflow_hidden();
        match caret {
            Some(c) if !all => {
                let chars: Vec<char> = text.chars().collect();
                let (a, b): (String, String) = (chars[..c].iter().collect(), chars[c..].iter().collect());
                body = body.child(a).child(div().w(px(2.)).h(px(16.)).bg(t.focus)).child(b);
            }
            Some(_) => body = body.child(div().bg(selection).child(text)),
            None => body = body.child(text),
        }
        let dir_click = dir.clone();
        // Start from the name on show, also when it's the automatic one.
        let current = text_shown;
        let begin = move |v: &mut SettingsView| {
            if v.name_edit.as_ref().is_none_or(|(d, m, _)| *d != dir_click || *m != field) {
                v.commit_name();
                v.name_edit = Some((
                    dir_click.clone(),
                    field,
                    TextFieldState::new(
                        &current,
                        limit,
                        if field >= 3 { |c| !c.is_control() && c != '#' } else { board_name_char },
                    ),
                ));
            }
        };
        let click = begin.clone();
        let focus_click = focus.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .w(px(match field {
                2 => 86.,
                3 => 235.,
                _ => 168.,
            }))
            .flex_shrink_0()
            .child(
                div()
                    .id(SharedString::from(format!("name-{i}")))
                    .debug_selector(move || format!("name-{i}"))
                    .track_focus(&focus)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .h(px(28.))
                    .px(px(9.))
                    .rounded(px(R_ITEM))
                    .bg(t.selected)
                    .border_1()
                    .border_color(t.line)
                    .child(super::interaction::ring(&focus, R_ITEM))
                    .cursor_text()
                    .text_size(px(13.5))
                    .text_color(color)
                    .child(body)
                    .child(div().flex_shrink_0().text_size(px(11.)).text_color(t.dim).child(if editing.is_some() {
                        format!("{}/{}", count.0, count.1)
                    } else {
                        String::new()
                    }))
                    .on_click(cx.listener(move |v, ev: &gpui::ClickEvent, window, cx| {
                        click(v);
                        if let Some((_, _, f)) = v.name_edit.as_mut() {
                            match ev.click_count() {
                                1 if f.all_selected() => f.end(),
                                1 => {}
                                _ => f.select_all(),
                            }
                        }
                        window.focus(&focus_click, cx);
                        cx.notify();
                    }))
                    .on_key_down(cx.listener(move |v, ev: &KeyDownEvent, window, cx| {
                        if ev.keystroke.key != "tab" && ev.keystroke.key != "escape" {
                            begin(v)
                        }
                        v.name_key(i, ev, window, cx)
                    })),
            )
    }

    fn name_key(&mut self, i: usize, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        if self.page == Page::MenuBar && k.modifiers.alt && matches!(k.key.as_str(), "up" | "down") {
            // Option–Up/Down moves the focused row.
            let to = if k.key == "up" { i.saturating_sub(1) } else { i + 1 };
            self.commit_name();
            let len = self.settings.mac_accounts(true).len();
            if i != to && to < len {
                self.save(move |s, _| s.move_menu_account(i, to));
                if let Some(focus) = self.name_focus.get(to) {
                    window.focus(focus, cx);
                }
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let Some((_, _, f)) = self.name_edit.as_mut() else { return };
        if k.modifiers.secondary(cx) && k.key == "v" {
            if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                f.insert(&text);
            }
        } else if k.modifiers.secondary(cx) && k.key == "a" {
            f.select_all();
        } else {
            match k.key.as_str() {
                "backspace" => f.backspace(),
                "delete" => f.delete(),
                "left" => f.left(),
                "right" => f.right(),
                "home" => f.home(),
                "end" => f.end(),
                "enter" | "tab" => {
                    self.commit_name();
                    if k.key == "tab" {
                        cx.notify();
                        return;
                    }
                    window.blur(cx);
                }
                "escape" => {
                    self.name_edit = None;
                    window.blur(cx);
                }
                _ if k.modifiers.control || k.modifiers.platform => {}
                key => {
                    let typed = k.key_char.as_deref().unwrap_or(key);
                    if typed.chars().count() == 1 {
                        f.insert(typed);
                    }
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn commit_name(&mut self) {
        let Some((dir, field, f)) = self.name_edit.take().filter(|(_, _, f)| f.changed()) else { return };
        let name = f.text().trim().to_owned();
        if field == 3 {
            if name != self.settings.desk_url {
                if (name.starts_with("http://") || name.starts_with("https://"))
                    && name.split_once("://").is_some_and(|(_, h)| !h.is_empty() && !h.starts_with('/'))
                    && !name.contains(char::is_whitespace)
                {
                    self.save(|s, _| s.desk_url = name.trim_end_matches('/').into());
                } else {
                    self.notice = Some((Tone::Bad, "Use a full http or https address.".into()));
                }
            }
            return;
        }
        if field == 4 {
            self.location.query = name;
            return;
        }
        if field == 1 && self.account(&dir, mini_display_core::usage::Provider::Claude).label == name {
            return;
        }
        if dir == *mini_display_core::copilot::KEY {
            self.save(move |s, _| if field == 2 { s.copilot_label = name } else { s.copilot_name = name });
            return;
        }
        let labels = match field {
            2 => &self.settings.menu_labels,
            1 => &self.settings.mac_labels,
            _ => &self.settings.account_labels,
        };
        if labels.iter().find(|(d, _)| *d == dir).map_or("", |(_, n)| n.as_str()) == name {
            return;
        }
        self.save(move |s, _| {
            let labels = match field {
                2 => &mut s.menu_labels,
                1 => &mut s.mac_labels,
                _ => &mut s.account_labels,
            };
            labels.retain(|(d, _)| *d != dir);
            if !name.is_empty() {
                labels.push((dir, name));
            }
        });
    }

    /// One end of the quiet hours: its hour and its minute, a number field
    /// each.
    fn time_field(&self, t: &Theme, end: QuietEnd, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(self.number_field(t, TimeField { end, part: TimePart::Hour }, cx))
            .child(div().text_size(px(13.)).text_color(t.dim).child(":"))
            .child(self.number_field(t, TimeField { end, part: TimePart::Minute }, cx))
    }

    /// The hour or the minute of a time: two typed digits, saved once they
    /// make one, beside arrows that step it (as the Up and Down keys do).
    fn number_field(&self, t: &Theme, field: TimeField, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.time_focused == Some(field);
        // Focused, it shows the digits being typed, or its number until
        // there are some (after a click, or a step).
        let text = if focused && !self.time_draft.is_empty() {
            self.time_draft.clone()
        } else {
            format!("{:02}", field.get(self.settings.quiet_hours))
        };
        let color = if focused { t.text } else { t.dim };

        let arrow = |up: bool| {
            let id = format!("{}-{}", field.id(), if up { "up" } else { "down" });
            let selector = id.clone();
            div()
                .id(SharedString::from(id))
                .debug_selector(move || selector)
                .flex()
                .items_center()
                .justify_center()
                .w(px(16.))
                .h(px(14.))
                .rounded(px(R_S))
                .tooltip(super::widgets::tooltip(if up { "Increase" } else { "Decrease" }))
                .child(icon(if up { "chevron-up" } else { "chevron-down" }, 12., t.dim))
                .on_click(cx.listener(move |v, _, _, cx| v.step_time(field, up, cx)))
                .respond(t, Kind::Icon)
        };
        let input = div()
            .id(field.id())
            .debug_selector(move || field.id().to_owned())
            .track_focus(&self.time_focus[field.index()])
            .flex()
            .items_center()
            .w(px(38.))
            .h(px(28.))
            .px(px(8.))
            .rounded(px(R_ITEM))
            .bg(t.surface)
            .border_1()
            .border_color(t.line)
            .child(super::interaction::ring(&self.time_focus[field.index()], R_ITEM))
            .cursor_text()
            .font_family(FONT_MONO)
            .text_size(px(13.))
            .text_color(color)
            .child(text)
            .when(focused, |d| d.child(div().w(px(1.)).h(px(15.)).bg(t.text)))
            .on_click(cx.listener(move |v, _, window, cx| {
                v.time_draft.clear();
                window.focus(&v.time_focus[field.index()], cx);
                cx.notify();
            }))
            .on_key_down(cx.listener(move |v, ev: &KeyDownEvent, window, cx| v.time_key(field, ev, window, cx)));
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(input)
            .child(div().flex().flex_col().child(arrow(true)).child(arrow(false)))
    }

    fn step_time(&mut self, field: TimeField, up: bool, cx: &mut Context<Self>) {
        self.time_draft.clear();
        self.save(|s, _| s.quiet_hours = field.stepped(s.quiet_hours, up));
        cx.notify();
    }

    /// Save the digits typed into `field`, if they make an hour or a minute.
    fn commit_time(&mut self, field: TimeField) {
        let typed = self.time_draft.parse().ok().and_then(|value| field.set(self.settings.quiet_hours, value));
        if let Some(quiet) = typed.filter(|quiet| *quiet != self.settings.quiet_hours) {
            self.save(|s, _| s.quiet_hours = quiet);
        }
    }

    /// A key in a number field: digits (two are saved at once), Backspace,
    /// Up and Down to step it, Enter or Tab to leave with what is typed, and
    /// Escape to leave without it.
    fn time_key(&mut self, field: TimeField, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let shortcut = k.modifiers.control || k.modifiers.platform || k.modifiers.alt;
        match k.key.as_str() {
            "backspace" => {
                self.time_draft.pop();
            }
            "enter" | "tab" => {
                self.commit_time(field);
                self.time_draft.clear();
                if k.key == "tab" {
                    cx.notify();
                    return;
                }
                window.blur(cx);
            }
            "escape" => {
                self.time_draft.clear();
                window.blur(cx);
            }
            "up" => self.step_time(field, true, cx),
            "down" => self.step_time(field, false, cx),
            _ if shortcut => {}
            key => {
                let typed = k.key_char.as_deref().unwrap_or(key);
                let mut chars = typed.chars();
                if let (Some(c), None) = (chars.next(), chars.next()) {
                    if c.is_ascii_digit() {
                        if self.time_draft.len() >= 2 {
                            self.time_draft.clear(); // a new number after a full one
                        }
                        self.time_draft.push(c);
                    }
                }
            }
        }
        if self.time_draft.len() == 2 {
            self.commit_time(field);
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The Controls field: a keycap per button the board has, in the order
    /// they sit on it, showing what it does. Clicking one opens its editor
    /// underneath. Until the board is known, all three show by their usual
    /// names; a board without buttons the app can remap has no field.
    fn hooks_pane(&self, t: &Theme, w: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.preview.as_ref().expect("live updates preview");
        let enable = matches!(p.action, HookAction::Install);
        let apply = if enable { "Turn on" } else { "Turn off" };
        let first = &p.plans[0].path;
        let name = first
            .parent()
            .map(|x| self.account(&x.to_owned(), mini_display_core::usage::Provider::Claude).label)
            .unwrap_or_default();
        let title = format!("{apply} live updates for {name}");
        let mut pane = mini::panel(t)
            .p(px(22.))
            .gap(px(13.))
            .w(px(620.))
            .child(div().font_weight(gpui::FontWeight(650.)).text_size(px(17.)).child(title));
        for (index, plan) in p.plans.iter().enumerate() {
            let file = display_path(&plan.path.display().to_string(), &self.paths.home);
            let description = if enable {
                format!("Mini Display adds these lines to {file}. Your original file is kept as a backup.")
            } else {
                format!("Mini Display removes these lines from {file}. Your original file is kept as a backup.")
            };
            pane = pane.child(div().text_size(px(13.)).text_color(t.dim).child(description));
            // Diff what changes, not how the file was formatted: compare
            // against the old file pretty-printed the way it will be saved.
            let before = plan.before.as_deref().unwrap_or("");
            let pretty_before = serde_json::from_str::<serde_json::Value>(before)
                .ok()
                .and_then(|v| serde_json::to_string_pretty(&v).ok())
                .map(|s| s + "\n");
            let diff = with_context(line_diff(pretty_before.as_deref().unwrap_or(before), &plan.after), 2);
            let mut block = div()
                .id(("hooks-preview", index))
                .h((w.viewport_size().height - px(260.)).min(px(360.)))
                .overflow_scroll()
                .flex()
                .flex_col()
                .py(px(10.))
                .rounded(px(R_S))
                .bg(t.bg)
                .border_1()
                .border_color(t.line)
                .font_family(FONT_MONO)
                .text_size(px(12.))
                .line_height(px(18.));
            for l in diff {
                let (sign, text, fg) = match l {
                    DiffLine::Same(s) => (" ", s, t.dim),
                    DiffLine::Added(s) => ("+", s, t.ok),
                    DiffLine::Removed(s) => ("-", s, t.bad),
                };
                let syntax = text.trim().chars().all(|ch| "{}[],".contains(ch));
                block = block.child(
                    div()
                        .flex()
                        .flex_none()
                        .px(px(12.))
                        .child(div().w(px(16.)).flex_none().text_color(t.dim).child(sign))
                        .child(div().flex_none().text_color(if syntax { t.dim } else { fg }).child(text)),
                );
            }
            pane = pane.child(block);
        }
        pane = pane.child(
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(10.))
                .child(button(
                    t,
                    "cancel-hooks",
                    "Cancel",
                    ButtonKind::Normal,
                    true,
                    cx.listener(|v, _, _, cx| {
                        v.preview = None;
                        cx.notify()
                    }),
                ))
                .child(button(
                    t,
                    "apply-hooks",
                    apply,
                    if enable { ButtonKind::Primary } else { ButtonKind::Destructive },
                    true,
                    cx.listener(|v, _, _, cx| {
                        v.apply_hooks();
                        cx.notify()
                    }),
                )),
        );
        self.review_sheet(pane, t, w, cx)
    }

    fn test_notification(&self, t: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let group = mini::panel(t);
        let label = if self.test_alert == Some(Ok(())) { "Sent" } else { "Send test alert" };
        group.child(
            div()
                .flex()
                .items_center()
                .min_h(px(46.))
                .gap(px(12.))
                .child(div().flex_1().text_size(px(12.5)).text_color(t.dim).child("Try an alert on your board."))
                .when_some(self.test_alert.clone().and_then(Result::err), |d, why| {
                    d.child(div().text_size(px(12.5)).text_color(t.bad).child(why))
                })
                .child(button(
                    t,
                    "test-alert",
                    label,
                    ButtonKind::Small,
                    true,
                    cx.listener(|v, _, _, cx| {
                        v.send_test_alert(cx);
                        cx.notify()
                    }),
                )),
        )
    }

    fn settings_pane(&mut self, t: &Theme, window: &Window, cx: &mut Context<Self>) -> gpui::Div {
        let me = cx.entity().downgrade();
        let on = self.autostart_on;
        let home = self.paths.home.clone();
        let title = mini::title(t, "General", "Mini Display on this Mac");
        let target = cx.entity().downgrade();
        let app_mode = mini::line(
            t,
            "Appearance",
            "How Mini Display looks on this Mac",
            segmented(
                t,
                "mac-appearance",
                &[(0, "Follow Mac"), (1, "Light"), (2, "Dark")],
                &self.settings.app_appearance,
                true,
                move |mode, _, cx| {
                    let _ = target.update(cx, |v, cx| {
                        v.save(|s, _| s.app_appearance = mode);
                        cx.notify();
                        cx.refresh_windows();
                    });
                },
            ),
        );
        let mut pane = div().flex().flex_col().child(title).child(mini::heading_group(t, "This Mac"));
        let general = mini::group(t).child(app_mode).child(mini::line(
            t,
            "Open at login",
            "",
            toggle(t, "autostart", on, true, move |_, _, cx| {
                let home = home.clone();
                let _ = me.update(cx, |v, cx| {
                    let r = match v.launchable(false) {
                        _ if on => autostart::disable(&home, LaunchMode::Tray).map_err(|e| errors::io_message(&e)),
                        Ok(exe) => autostart::enable(&home, &exe, LaunchMode::Tray).map_err(|e| errors::io_message(&e)),
                        Err(why) => Err(why),
                    };
                    if let Err(why) = r {
                        v.notice = Some((Tone::Bad, format!("Couldn’t change Open at login. {why}")));
                    }
                    v.reload();
                    cx.notify();
                });
            }),
        ));
        const KEYS: &[&str] = &["Off", "⌥⌘M", "⌥⌘D", "⌥⌘U", "⌥⌘B", "⌥⌘A", "⌥⌘P", "⌥⌘S"];
        let key = &self.settings.menu_key;
        let selected = KEYS.iter().position(|k| !key.is_empty() && k.ends_with(key)).unwrap_or_default();
        let busy = std::fs::read_to_string(self.paths.state_dir.join("menu-key-busy")).ok().as_ref() == Some(key);
        pane = pane.child(general.child(mini::line(
            t,
            "Open the menu panel",
            if busy { "Shortcut unavailable. Choose another." } else { "Works from any app" },
            self.pick(t, "menu-shortcut", KEYS, selected, window, cx, |s, i| {
                s.menu_key = if i == 0 { String::new() } else { KEYS[i].chars().last().unwrap().to_string() }
            }),
        )));
        if let (Some(old), Some(exe)) = (self.autostart_stale.clone(), self.launch_exe.clone()) {
            let text = match old {
                Some(o) if mini_display_core::launch::unstable(&o).is_some() => format!(
                    "Open at login opens {}, {}.",
                    tilde(&o.display().to_string(), &self.paths.home),
                    mini_display_core::launch::unstable(&o).map_or("", |u| u.location())
                ),
                Some(o) if !o.exists() => format!(
                    "Open at login opens {}, which no longer exists.",
                    tilde(&o.display().to_string(), &self.paths.home)
                ),
                Some(o) => format!(
                    "Open at login opens another copy of Mini Display: {}.",
                    tilde(&o.display().to_string(), &self.paths.home)
                ),
                None => "Open at login can’t be read.".into(),
            };
            let me = cx.entity().downgrade();
            let home = self.paths.home.clone();
            pane =
                pane.child(div().pb(px(6.)).child(notice(t, Tone::Warn, text).child(div().flex().pl(px(18.)).child(
                    button(t, "fix-autostart", "Use this copy", ButtonKind::Small, true, move |_, _, cx| {
                        let _ = me.update(cx, |v, cx| {
                            let r = match v.launchable(false) {
                                Ok(_) => {
                                    autostart::enable(&home, &exe, LaunchMode::Tray).map_err(|e| errors::io_message(&e))
                                }
                                Err(why) => Err(why),
                            };
                            if let Err(why) = r {
                                v.notice = Some((Tone::Bad, format!("Couldn’t change Open at login. {why}")));
                            }
                            v.reload();
                            cx.notify();
                        });
                    }),
                ))));
        }

        use mini::{group, heading_group, line};
        let p = self.paths.clone();
        let log = self.paths.state_dir.join("daemon.log");
        pane = pane.child(heading_group(t, "About")).child(
            group(t)
                .child(line(
                    t,
                    format!("Mini Display {}", crate::version()),
                    "Board software is included with the app",
                    button(
                        t,
                        "app-check",
                        "Board software…",
                        ButtonKind::Normal,
                        true,
                        cx.listener(|_, _, _, cx| cx.emit(Navigate(Page::Device))),
                    ),
                ))
                .child({
                    let row = mini::row_label(t, "Activity log", if log.exists() { "" } else { "Nothing recorded yet" }).id("show-log").mx(px(-14.)).px(px(14.));
                    if log.exists() {
                        row.on_click(cx.listener(move |v, _, w, cx| {
                            v.review = Some(review::Sheet::activity(log.clone()));
                            w.focus(&v.reset_focus, cx);
                            cx.notify();
                        }))
                        .respond(t, Kind::Row)
                        .into_any_element()
                    } else {
                        row.text_color(t.dim).into_any_element()
                    }
                })
                 .child(line(t,"Reset Mac settings",if self.reset_mac{"Reset appearance, menu, Mac notifications, Desk and Orca? Accounts, board settings and history stay."}else{"Keeps your accounts, board and history"},
                    div().flex().gap(px(6.)).when(self.reset_mac,|d|d.child(button(t,"cancel-mac", "Cancel",ButtonKind::Small,true,cx.listener(|v,_,_,cx|{v.reset_mac=false;cx.notify()}))))
                    .child(button(t,"reset-mac",if self.reset_mac{"Reset now"}else{"Reset…"},ButtonKind::Normal,true,cx.listener(|v,_,_,cx|{
                        if v.reset_mac{v.save(|s,_|s.reset_mac_preferences());}
                        v.reset_mac = !v.reset_mac; cx.notify()
                    })))))
                .child(line(
                    t,
                    "Quit Mini Display",
                    "Stops sending usage to the board",
                    button(t, "quit", "Quit", ButtonKind::Normal, self.snap.is_some(), move |_, w, _| {
                        command(&p, AppCommand::Quit);
                        w.remove_window()
                    }),
                )),
        );
        pane
    }
}

fn with_alpha(c: gpui::Rgba, a: f32) -> gpui::Hsla {
    let mut h: gpui::Hsla = c.into();
    h.a = a;
    h
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A name field that lost its focus keeps what was typed.
        if self.name_edit.is_some() && !self.name_focus.iter().any(|f| f.is_focused(window)) {
            self.commit_name();
        }
        self.time_focused = TimeField::ALL.into_iter().find(|f| self.time_focus[f.index()].is_focused(window));
        let mut t = Theme::for_window(window);
        t.show_used = self.settings.menu_used;
        let mut pane = match self.page {
            Page::Accounts => self.accounts_pane(&t, cx),
            Page::Detail(_) => self.detail_pane(&t, window, cx),
            Page::MenuBar => div()
                .flex()
                .flex_col()
                .child(mini::title(&t, "Menu bar", "The items at the top of your screen"))
                .child(mini::heading_group(&t, "Items"))
                .child(self.menu_settings(&t, cx)),
            Page::Desk => self.desk_pane(&t, cx),
            Page::Display => self.display_pane(&t, cx),
            Page::Controls => self.controls_pane(&t, window, cx),
            Page::Notifications => self.sound_pane(&t, window, cx),
            Page::Settings => self.settings_pane(&t, window, cx),
            _ => self.board(&t, window, cx),
        };
        if let Some(sheet) = &self.adding {
            pane = pane.child(self.add_modal(sheet, &t, window, cx));
        }
        if self.preview.is_some() {
            pane = pane.child(self.hooks_pane(&t, window, cx));
        }
        if let Some(sheet) = &self.review {
            pane = pane.child(self.review_modal(sheet, &t, window, cx));
        }
        if self.reset_sheet.is_some() {
            pane = pane.child(self.reset_modal(&t, window, cx));
        }
        if self.wifi.is_some() {
            pane = pane.child(self.network_sheet(&t, window, cx));
        }
        if let Some(e) = self.config_error.clone().or_else(|| self.notice.as_ref().map(|(_, m)| m.clone())) {
            pane = pane.child(div().pt(px(12.)).text_size(px(13.)).text_color(t.bad).child(e));
        }
        pane
    }
}

pub(crate) fn write_settings(
    paths: &Paths,
    change: impl FnOnce(&mut Settings, &mut ConfigFile),
) -> std::io::Result<()> {
    let path = &paths.config_file;
    std::fs::create_dir_all(&paths.state_dir)?;
    // The window, tray and daemon are independent processes. Lock a
    // stable sibling through the read/modify/rename, not the config inode
    // that save replaces. Otherwise a board event can revert a UI change.
    let transaction =
        std::fs::OpenOptions::new().create(true).append(true).open(paths.state_dir.join("config.lock"))?;
    transaction.lock()?;
    let mut cfg = ConfigFile::load(path)?;
    let original = cfg.clone();
    let mut s = Settings::from_config(&cfg, paths, None);
    s.discover_codex(&cfg, paths, std::env::var("CODEX_HOME").ok().as_deref());
    change(&mut s, &mut cfg);
    s.apply_to(&mut cfg, paths);
    if cfg != original {
        cfg.save(path)?;
    }
    drop(transaction);
    // The daemon re-reads the file every few seconds anyway; this makes a
    // device setting reach the device at once.
    command(paths, AppCommand::SettingsChanged);
    Ok(())
}

/// What Clawd does at a liveliness level, under the slider.
const MINUTE_STEP: u16 = 5;

/// One end of the quiet hours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuietEnd {
    From,
    To,
}

/// One number of a time of day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TimePart {
    Hour,
    Minute,
}

/// One of the Device page's number fields for the quiet hours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TimeField {
    end: QuietEnd,
    part: TimePart,
}

impl TimeField {
    const ALL: [TimeField; 4] = [
        TimeField { end: QuietEnd::From, part: TimePart::Hour },
        TimeField { end: QuietEnd::From, part: TimePart::Minute },
        TimeField { end: QuietEnd::To, part: TimePart::Hour },
        TimeField { end: QuietEnd::To, part: TimePart::Minute },
    ];

    /// Its place in [`TimeField::ALL`].
    fn index(self) -> usize {
        self.end as usize * 2 + self.part as usize
    }

    fn id(self) -> &'static str {
        match (self.end, self.part) {
            (QuietEnd::From, TimePart::Hour) => "quiet-from-hour",
            (QuietEnd::From, TimePart::Minute) => "quiet-from-minute",
            (QuietEnd::To, TimePart::Hour) => "quiet-to-hour",
            (QuietEnd::To, TimePart::Minute) => "quiet-to-minute",
        }
    }

    /// Its number in `quiet`.
    fn get(self, quiet: QuietHours) -> u16 {
        let at = match self.end {
            QuietEnd::From => quiet.from,
            QuietEnd::To => quiet.to,
        };
        match self.part {
            TimePart::Hour => at.hour(),
            TimePart::Minute => at.minute(),
        }
    }

    /// `quiet` with its number set to `value`; `None` when that is no hour
    /// or no minute.
    fn set(self, mut quiet: QuietHours, value: u16) -> Option<QuietHours> {
        let at = match self.end {
            QuietEnd::From => &mut quiet.from,
            QuietEnd::To => &mut quiet.to,
        };
        *at = match self.part {
            TimePart::Hour => TimeOfDay::new(value, at.minute())?,
            TimePart::Minute => TimeOfDay::new(at.hour(), value)?,
        };
        Some(quiet)
    }

    /// `quiet` with its number a step up or down, round the end of its
    /// range: 23 to 0 and back, 55 to 0 and back.
    fn stepped(self, quiet: QuietHours, up: bool) -> QuietHours {
        let (range, step) = match self.part {
            TimePart::Hour => (24, 1),
            TimePart::Minute => (60, MINUTE_STEP),
        };
        let value = (self.get(quiet) + if up { step } else { range - step }) % range;
        self.set(quiet, value).unwrap_or(quiet)
    }
}

pub(crate) fn save_board_brightness(paths: &Paths, day: Option<u8>, night: Option<u8>) -> std::io::Result<()> {
    write_settings(paths, |s, _| {
        if let Some(step) = day {
            s.brightness_mode = 2;
            s.brightness_day = step;
        }
        if let Some(step) = night {
            s.brightness_night = step;
        }
    })
}

#[cfg(test)]
mod tests {
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    use super::*;

    pub(super) fn home(tag: &str) -> Paths {
        let root = std::env::temp_dir().join(format!("cm-settings-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let paths = Paths::under(&root);
        std::fs::create_dir_all(&paths.state_dir).unwrap();
        std::fs::create_dir_all(root.join("acct")).unwrap();
        std::fs::write(&paths.config_file, format!("# mine\nconfig_dirs = {}\n", root.join("acct").display())).unwrap();
        paths
    }

    #[test]
    fn durable_day_and_night_edits_keep_unrelated_preferences() {
        let paths = home("brightness");
        std::fs::write(
            &paths.config_file,
            "brightness_mode = 0\nboard_brightness_day = 7\nboard_volume = 80\nsound_warning = 1\n",
        )
        .unwrap();
        save_board_brightness(&paths, None, Some(3)).unwrap();
        let s = Settings::load(&paths).unwrap();
        assert_eq!((s.brightness_mode, s.brightness_day, s.brightness_night), (0, 7, 3));
        save_board_brightness(&paths, Some(0), None).unwrap();
        let s = Settings::load(&paths).unwrap();
        assert_eq!((s.brightness_mode, s.brightness_day, s.brightness_night), (2, 0, 3));
        let cfg = ConfigFile::load(&paths.config_file).unwrap();
        assert_eq!(cfg.get("board_volume"), Some("80"));
        assert_eq!(cfg.get("sound_warning"), Some("1"));
        std::fs::remove_dir_all(paths.home).unwrap();
    }

    #[test]
    fn relaunch_and_reinstall_preserve_existing_preferences() {
        use std::fs;
        let paths = home("reinstall");
        // The optional file is read once, never written. All startup, import,
        // login and preference writes target only this test's private home.
        let bytes = std::env::var_os("MINI_DISPLAY_TEST_CONFIG")
            .map(|source| fs::read(source).unwrap())
            .unwrap_or_else(|| b"# an existing install\nmenu_used = on\npercent_used = on\nboard_brightness_night = 7\napp_appearance = light\nunknown_key = keep\n".to_vec());
        let old = paths.home.join(".config/clawdmeter");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("config"), "menu_used = off\npercent_used = off\n").unwrap();
        fs::write(&paths.config_file, &bytes).unwrap();
        let before = Settings::load(&paths).unwrap();
        let exe = paths.home.join("Applications/Mini Display.app/Contents/MacOS/mini-display");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        for build in [1, 1, 2, 3] {
            fs::write(&exe, [build]).unwrap();
            assert!(!paths.first_install(), "missing launch log must not reset login preferences");
            assert!(!paths.import_legacy().unwrap());
            autostart::migrate_enabled(&paths.home, &exe).unwrap();
            assert!(Settings::load(&paths).unwrap() == before);
            write_settings(&paths, |_, _| {}).unwrap();
            assert!(fs::read(&paths.config_file).unwrap() == bytes, "config changed on build {build}");
        }
        fs::remove_dir_all(paths.home).unwrap();
    }

    #[test]
    fn concurrent_window_and_device_edits_keep_both_choices() {
        use std::{sync::mpsc, thread, time::Duration};
        let paths = home("writers");
        let (entered, started) = mpsc::channel();
        let (complete, wait) = mpsc::channel();
        thread::scope(|scope| {
            let other = &paths;
            scope.spawn(move || {
                started.recv().unwrap();
                write_settings(other, |s, _| s.menu_used = true).unwrap();
                complete.send(()).unwrap();
            });
            write_settings(&paths, |s, _| {
                entered.send(()).unwrap();
                // Without transaction locking the second writer commits
                // before the first saves its now-obsolete copy.
                let _ = wait.recv_timeout(Duration::from_millis(180));
                s.percent_used = true;
            })
            .unwrap();
        });
        let s = Settings::load(&paths).unwrap();
        assert!(s.menu_used && s.percent_used, "a concurrent save lost a choice");
    }

    pub(super) fn click(cx: &mut VisualTestContext, selector: &'static str) {
        cx.run_until_parked();
        let b = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} isn't on screen"));
        cx.simulate_click(b.center(), Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn match_mac_requires_a_readable_display(cx: &mut TestAppContext) {
        let paths = home("monitor");
        write_settings(&paths, |s, _| s.brightness_mode = 0).unwrap();
        let p = paths.clone();
        let (view, cx) = cx.add_window_view(move |_, cx| SettingsView::with_usb(p, Page::Display, false, cx));
        cx.simulate_resize(gpui::size(px(1100.), px(1600.)));
        cx.run_until_parked();
        assert_eq!(Settings::load(&paths).unwrap().brightness_mode, 0);
        click(cx, "night-3");
        assert_eq!(Settings::load(&paths).unwrap().brightness_mode, 0);
        click(cx, "day-6");
        let manual = Settings::load(&paths).unwrap();
        assert_eq!((manual.brightness_mode, manual.brightness_day, manual.brightness_night), (2, 6, 3));
        click(cx, "auto-light-1");
        click(cx, "day-5");
        assert_eq!(Settings::load(&paths).unwrap().brightness_mode, 1);
        click(cx, "auto-light-2");
        click(cx, "auto-light-0");
        assert_eq!(Settings::load(&paths).unwrap().brightness_mode, 2);
        view.update(cx, |v, cx| {
            let mut snap = StatusSnapshot::default();
            snap.connections.monitor_brightness = true;
            v.snap = Some(snap);
            cx.notify();
        });
        click(cx, "auto-light-0");
        assert_eq!(Settings::load(&paths).unwrap().brightness_mode, 0);
    }

    #[gpui::test]
    fn clicking_a_name_keeps_it(cx: &mut TestAppContext) {
        let paths = home("names");
        write_settings(&paths, |s, _| {
            s.config_dirs = ["/work-account", "/side"].map(PathBuf::from).to_vec();
            s.codex_dirs.clear();
            s.account_labels = vec![("/side".into(), "Side".into())];
            s.menu_labels.clear();
        })
        .unwrap();
        let labels = || {
            let s = Settings::load(&paths).unwrap();
            (s.mac_labels, s.account_labels, s.menu_labels)
        };
        let before = labels();
        let open = |cx: &mut TestAppContext, page| {
            let p = paths.clone();
            let window = cx.add_window(move |_, cx| SettingsView::with_usb(p, page, false, cx));
            let cx = VisualTestContext::from_window(window.into(), cx);
            cx.simulate_resize(gpui::size(px(1100.), px(2400.)));
            cx.run_until_parked();
            cx
        };
        // Only looking saves nothing, not even an automatic name cut to fit.
        for page in [Page::detail("/work-account"), Page::detail("/side"), Page::MenuBar] {
            let mut cx = open(cx, page);
            for name in ["name-0", "name-1"] {
                click(&mut cx, name);
                cx.simulate_keystrokes("enter");
            }
            assert!(labels() == before, "{page:?}");
        }
        let mut side = open(cx, Page::detail("/side"));
        click(&mut side, "name-1");
        side.simulate_keystrokes("space 2 enter");
        assert_eq!(labels().0, [(PathBuf::from("/side"), "Side 2".to_owned())]);
        let b = side.debug_bounds("name-1").unwrap().center();
        for click_count in [1, 2] {
            side.simulate_event(gpui::MouseDownEvent { position: b, click_count, ..Default::default() });
            side.simulate_event(gpui::MouseUpEvent { position: b, click_count, ..Default::default() });
        }
        side.simulate_keystrokes("o k enter");
        assert_eq!(labels().0, [(PathBuf::from("/side"), "ok".to_owned())], "a double click selects it");
        let mut menu = open(cx, Page::MenuBar);
        click(&mut menu, "name-0");
        menu.simulate_keystrokes("x enter");
        let (_, short) = labels().2.pop().expect("a menu label");
        assert!(short.len() > 1 && short.ends_with('x'), "the initials stay: {short}");
    }

    #[gpui::test]
    fn board_accounts_can_be_chosen_down_to_one(cx: &mut TestAppContext) {
        let paths = home("board-accounts");
        write_settings(&paths, |s, _| {
            s.config_dirs = ["/a", "/b", "/c", "/d", "/e"].map(PathBuf::from).to_vec();
            s.codex_dirs.clear();
        })
        .unwrap();
        let p = paths.clone();
        let (_, cx) = cx.add_window_view(move |_, cx| SettingsView::with_usb(p, Page::Display, false, cx));
        cx.simulate_resize(gpui::size(px(1100.), px(2400.)));
        cx.run_until_parked();
        let hidden = || Settings::load(&paths).unwrap().board_hidden;
        assert!(hidden().is_empty());
        click(cx, "board-account-1");
        assert_eq!(hidden(), [PathBuf::from("/b"), "/e".into()], "the fifth was off already");
        click(cx, "board-account-4");
        assert_eq!(hidden(), [PathBuf::from("/b")]);
        for i in [0, 2, 3, 4] {
            click(cx, Box::leak(format!("board-account-{i}").into_boxed_str()));
        }
        assert_eq!(hidden().len(), 4, "the last one stays on");
        click(cx, "board-accounts-0");
        let s = Settings::load(&paths).unwrap();
        assert!(s.board_menu && s.board_hidden.len() == 4);
        click(cx, "board-accounts-1");
        assert!(!Settings::load(&paths).unwrap().board_menu);
    }

    #[gpui::test]
    fn account_add_button_stays_in_view_at_minimum_width(cx: &mut TestAppContext) {
        let p = home("narrow-profile");
        let (_, cx) = cx.add_window_view(move |_, cx| SettingsView::with_usb(p, Page::Accounts, false, cx));
        for width in [736., 436., 1036.] {
            cx.simulate_resize(gpui::size(px(width), px(540.)));
            cx.run_until_parked();
            let button = cx.debug_bounds("add-dir").expect("Add account");
            assert!(button.right() <= px(width), "{button:?} at {width}");
        }
    }

    #[gpui::test]
    fn mini_review_reset_toggle(cx: &mut TestAppContext) {
        let paths = home("back");
        let p = paths.clone();
        let (view, cx) = cx.add_window_view(move |_, cx| SettingsView::with_usb(p, Page::Notifications, false, cx));
        cx.simulate_resize(gpui::size(px(2400.), px(3200.)));
        view.update(cx, |v, cx| {
            v.snap = Some(StatusSnapshot {
                link: "connected".into(),
                device_name: Some("Wi-Fi · Test".into()),
                using_lan: true,
                device_mini: true,
                ..Default::default()
            });
            cx.notify();
        });
        click(cx, "sound-back");
        click(cx, "sound-back-0");
        let cfg = std::fs::read_to_string(paths.config_file).unwrap();
        assert!(cfg.contains("sound_back = 0"), "{cfg}");
    }

    #[test]
    fn time_fields_set_and_step_one_number() {
        let at = |h, m| TimeOfDay::new(h, m).unwrap();
        let night = QuietHours::default(); // 23:00 to 07:00
        let [from_hour, from_minute, to_hour, to_minute] = TimeField::ALL;
        assert_eq!(TimeField::ALL.map(TimeField::index), [0, 1, 2, 3]);
        assert_eq!(TimeField::ALL.map(|f| f.get(night)), [23, 0, 7, 0]);

        assert_eq!(from_minute.set(night, 45), Some(QuietHours { from: at(23, 45), ..night }));
        assert_eq!(to_hour.set(night, 6), Some(QuietHours { to: at(6, 0), ..night }));
        assert_eq!(from_hour.set(night, 24), None);
        assert_eq!(to_minute.set(night, 60), None);

        assert_eq!(from_hour.stepped(night, true).from, at(0, 0), "23 goes round to 0");
        assert_eq!(from_hour.stepped(night, false).from, at(22, 0));
        assert_eq!(to_minute.stepped(night, false).to, at(7, 55), "0 goes round to 55, the hour stays");
        assert_eq!(to_minute.stepped(QuietHours { to: at(7, 58), ..night }, true).to, at(7, 3));
    }

    #[gpui::test]
    fn hooks_install_after_preview(cx: &mut TestAppContext) {
        let paths = home("hooks");
        let settings = paths.home.join("acct/settings.json");
        let before = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"/old/attention-hook.sh event"}]}]}}"#;
        std::fs::write(&settings, before).unwrap();
        let p = paths.clone();
        let (view, cx) = cx.add_window_view(move |_, cx| SettingsView::with_usb(p, Page::Settings, false, cx));
        view.read_with(cx, |v, _| assert_eq!(v.hooks[0].status, HookStatus::Legacy));

        view.update(cx, |v, cx| {
            let dir = paths.home.join("acct");
            v.show(Page::detail(&dir.display().to_string()), cx);
            v.hook_exe = Some(PathBuf::from("/Applications/Mini Display.app/Contents/MacOS/mini-display"));
            v.plan_hooks(HookAction::Install, vec![dir]);
            cx.notify();
        });
        // Nothing is written until the preview is confirmed.
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), before);
        view.read_with(cx, |v, _| assert!(v.preview.is_some()));
        click(cx, "apply-hooks");

        let after = std::fs::read_to_string(&settings).unwrap();
        assert!(!after.contains("attention-hook.sh"), "{after}");
        assert!(after.contains(" hook clear event"), "{after}");
        assert_eq!(std::fs::read_to_string(settings.with_extension("json.bak")).unwrap(), before);
        view.read_with(cx, |v, _| {
            assert_eq!(v.hooks[0].status, HookStatus::Installed);
            assert!(v.preview.is_none());
        });
        let _ = std::fs::remove_dir_all(&paths.home);
    }

    #[gpui::test]
    fn stale_login_entry_is_offered_a_fix(cx: &mut TestAppContext) {
        let paths = home("autostart");
        let gone = Path::new("/tmp/.mount_Clawdgone/usr/bin/clawdmeter");
        autostart::enable(&paths.home, gone, LaunchMode::Tray).unwrap();
        let p = paths.clone();
        let (view, cx) = cx.add_window_view(move |_, cx| SettingsView::with_usb(p, Page::Settings, false, cx));
        view.read_with(cx, |v, _| assert_eq!(v.autostart_stale, Some(Some(gone.to_path_buf()))));
        click(cx, "fix-autostart");
        let want = view.read_with(cx, |v, _| {
            assert_eq!(v.autostart_stale, None);
            v.launch_exe.clone().unwrap()
        });
        assert_eq!(autostart::entry_exe(&paths.home, LaunchMode::Tray), Some(want));
        let _ = std::fs::remove_dir_all(&paths.home);
    }

    #[gpui::test]
    fn test_alert_reports_on_its_button(cx: &mut TestAppContext) {
        let paths = home("test-alert");
        let p = paths.clone();
        let (view, cx) = cx.add_window_view(move |_, cx| SettingsView::with_usb(p, Page::Notifications, false, cx));
        cx.simulate_resize(gpui::size(px(1020.), px(2400.)));
        click(cx, "test-alert");
        assert!(paths.attention_file().exists());
        // No app-status.json: the app isn't running to pick it up.
        view.read_with(cx, |v, _| {
            assert_eq!(v.test_alert, Some(Err("Mini Display isn’t running.".into())));
            assert!(v.hook_msg.is_none(), "no banner");
        });
        cx.executor().advance_clock(TEST_ALERT_FAILED);
        cx.run_until_parked();
        view.read_with(cx, |v, _| assert_eq!(v.test_alert, None));
        let _ = std::fs::remove_dir_all(&paths.home);
    }

    #[gpui::test]
    fn alert_kinds_save_to_the_config(cx: &mut TestAppContext) {
        let paths = home("alerts");
        let p = paths.clone();
        let (_view, cx) = cx.add_window_view(move |_, cx| SettingsView::with_usb(p, Page::Notifications, false, cx));
        // Render the entire notifications group. The production window
        // supplies the scrolling container outside SettingsView.
        cx.simulate_resize(gpui::size(px(1020.), px(2400.)));
        click(cx, "mac-question");
        let text = std::fs::read_to_string(&paths.config_file).unwrap();
        assert!(text.contains("notify_questions = on"), "{text}");
        click(cx, "board-question");
        let text = std::fs::read_to_string(&paths.config_file).unwrap();
        assert!(text.contains("board_questions = off"), "{text}");
        let _ = std::fs::remove_dir_all(&paths.home);
    }

    // Removing the account chosen for the device goes back to the latest
    // active one; removing another keeps the choice.
    #[gpui::test]
    fn removing_the_chosen_account_clears_the_choice(cx: &mut TestAppContext) {
        let paths = home("device-account");
        let (a, b, c) = (paths.home.join("acct"), paths.home.join("acct2"), paths.home.join("acct3"));
        std::fs::create_dir_all(&b).unwrap();
        std::fs::create_dir_all(&c).unwrap();
        let dirs = format!("config_dirs = {}, {}, {}\n", a.display(), b.display(), c.display());
        std::fs::write(&paths.config_file, format!("{dirs}device_account = ~/acct2\n")).unwrap();
        let p = paths.clone();
        let (view, cx) = cx.add_window_view(move |_, cx| SettingsView::with_usb(p, Page::Accounts, false, cx));
        let config = || std::fs::read_to_string(&paths.config_file).unwrap();
        view.update(cx, |v, cx| v.show(Page::detail(&c.display().to_string()), cx));
        click(cx, "remove-account");
        assert!(config().contains("acct3"));
        click(cx, "remove-account");
        assert!(config().contains("device_account = ~/acct2\n"), "{}", config());
        view.update(cx, |v, cx| v.show(Page::detail(&b.display().to_string()), cx));
        click(cx, "remove-account");
        click(cx, "remove-account");
        assert!(!config().contains("device_account"), "{}", config());
        let _ = std::fs::remove_dir_all(&paths.home);
    }
}
