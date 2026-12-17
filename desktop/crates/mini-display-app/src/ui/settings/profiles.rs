use super::super::overview::usage;
use super::*;
use crate::tray::menubar;
use gpui::{Div, FontWeight};
use mini::{heading_group, line, panel, title};

pub(super) fn chip(t: &Theme, text: impl Into<SharedString>, _color: gpui::Rgba) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .rounded_full()
        .px(px(8.))
        .h(px(20.))
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .bg(t.selected)
        .text_color(t.dim)
        .child(text.into())
}
fn avatar(t: &Theme, codex: bool, large: bool) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .bg(t.selected)
        .size(px(if large { 44. } else { 30. }))
        .rounded(px(if large { 11. } else { 8. }))
        .child(usage::glyph(t, codex, if large { 20. } else { 15. }))
}
fn membership(list: &mut Vec<PathBuf>, dir: &Path, enable: bool) {
    list.retain(|d| d != dir);
    if enable {
        list.push(dir.to_owned());
    }
}
impl SettingsView {
    fn live(&self, t: &Theme, folder: &Path, short: bool) -> Div {
        let (word, color) = match self.hooks.iter().find(|h| h.dir == folder).map(|h| &h.status) {
            Some(HookStatus::Installed) if !short => return div(),
            Some(HookStatus::Installed) => ("On", t.ok),
            Some(HookStatus::Missing) => ("Off", t.dim),
            Some(HookStatus::Unreadable(_)) => ("Unreadable", t.bad),
            _ => ("Needs setup", t.warn),
        };
        let label = if short {
            word.into()
        } else if word == "Needs setup" {
            "Live updates need setup".into()
        } else {
            format!("Live updates {}", word.to_lowercase())
        };
        chip(t, label, color)
    }
    pub(super) fn account(&self, dir: &PathBuf, codex: bool) -> ipc::AccountRowSnap {
        let folder = dir.display().to_string();
        let mut r =
            self.snap.as_ref().and_then(|s| s.accounts.iter().find(|a| a.folder == folder)).cloned().unwrap_or_else(
                || ipc::AccountRowSnap {
                    folder: folder.clone(),
                    codex,
                    label: tilde(&folder, &self.paths.home),
                    ..Default::default()
                },
            );
        if let Some(name) = self.settings.mac_label(dir) {
            r.label = name.into();
        }
        r
    }
    pub(super) fn toggle_account(
        &self,
        t: &Theme,
        i: usize,
        d: &Path,
        warning: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let dir = d.to_owned();
        let on =
            if warning { !self.settings.warnings_off.contains(&dir) } else { self.settings.menu_also.contains(&dir) };
        let key = if warning { "account-warnings" } else { "menu-also" };
        toggle(
            t,
            (key, i),
            on,
            true,
            cx.listener(move |v, _, _, cx| {
                v.save(|s, _| {
                    if warning {
                        membership(&mut s.warnings_off, &dir, on)
                    } else {
                        membership(&mut s.menu_also, &dir, !on)
                    }
                });
                cx.notify();
            }),
        )
        .into_any_element()
    }
    pub(super) fn accounts_pane(&mut self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let mut pane = div().w_full().min_w_0().flex().flex_col().child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    title(t, "Accounts", "The Claude and Codex accounts whose usage you follow")
                        .w_0()
                        .flex_grow()
                        .min_w_0(),
                )
                .child(button(
                    t,
                    "add-dir",
                    "+  Add account",
                    ButtonKind::Normal,
                    true,
                    cx.listener(|v, _, window, cx| {
                        v.adding = Some(add::Sheet::default());
                        window.focus(&v.reset_focus);
                        cx.notify()
                    }),
                )),
        );
        let mut list = panel(t);
        for (i, (dir, codex)) in self.settings.accounts_in_order().into_iter().enumerate() {
            let account = self.account(dir, codex);
            let page = Page::detail(&account.folder);
            let info = self.snap.as_ref().map_or_else(|| usage::kind(codex).into(), |s| usage::info(s, &account));
            let pct = if account.pct.is_some() {
                format!("{} {}", usage::number(t, account.pct), usage::unit(t))
            } else {
                "Waiting for usage".into()
            };
            let info = if info.is_empty() { info } else { format!("{info} · ") };
            let sub = format!("{info}{pct}{}", if account.stale { " · Last reading" } else { "" });
            let row = div()
                .id(("profile", i))
                .debug_selector(move || format!("profile-{i}"))
                .flex()
                .items_center()
                .gap(px(16.))
                .min_h(px(60.))
                .mx(px(-14.))
                .px(px(14.))
                .when(i > 0, |d| d.child(crate::ui::widgets::hairline(t)))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Navigate(page))))
                .child(avatar(t, codex, false))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .font_weight(FontWeight(550.))
                                .text_size(px(13.5))
                                .child(div().min_w_0().truncate().child(account.label))
                                .when(account.in_use, |d| d.child(chip(t, "In use", t.ok))),
                        )
                        .child(div().text_size(px(12.5)).text_color(t.dim).truncate().child(sub)),
                )
                .child(if codex { div() } else { self.live(t, dir, false) })
                .respond(t, Kind::Row);
            list = list.child(row);
        }
        pane = pane.child(list.mt(px(22.)));
        if let Some((tone, msg)) = &self.hook_msg {
            pane = pane.child(notice(t, *tone, msg.clone()));
        }
        let mut selection = panel(t);
        if !self.settings.config_dirs.is_empty() {
            selection = selection.child(line(
                t,
                "Claude",
                if self.settings.follow_orca {
                    "Marked with a dot on the board."
                } else {
                    "The account whose usage rose most recently, even if it reached its limit."
                },
                Self::select(
                    t,
                    "use-orca",
                    &[(true, "Same as Orca"), (false, "Most recent")],
                    self.settings.follow_orca,
                    cx,
                    |s, v| {
                        s.follow_orca = v;
                    },
                ),
            ));
        }
        if !self.settings.codex_dirs.is_empty() {
            let current = self
                .snap
                .as_ref()
                .and_then(|s| s.accounts.iter().find(|a| a.in_use && a.codex))
                .map(|a| a.label.to_owned())
                .unwrap_or_else(|| "Codex".into());
            selection = selection.child(line(
                t,
                "Codex",
                if self.settings.codex_dirs.len() == 1 {
                    "Codex has one account, so it’s always the one in use"
                } else {
                    "The most recent Codex account is in use"
                },
                div().text_color(t.dim).child(if self.settings.codex_dirs.len() == 1 {
                    "Always".to_owned()
                } else {
                    current
                }),
            ));
        }
        pane.child(heading_group(t, "Which accounts are in use")).child(selection)
    }

    pub(super) fn detail_pane(&mut self, t: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let Some((dir, codex)) = self
            .settings
            .accounts()
            .find(|(p, _)| Page::detail(&p.display().to_string()) == self.page)
            .map(|(p, b)| (p.clone(), b))
        else {
            return div().child("This account is no longer followed.");
        };
        let account = self.account(&dir, codex);
        let empty = StatusSnapshot::default();
        let snap = self.snap.as_ref().unwrap_or(&empty);
        let review_name = account.label.clone();
        let mut content = div()
            .flex()
            .flex_col()
            .child(
                div().flex().items_center().gap(px(14.)).child(avatar(t, codex, true)).child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(22.))
                                .font_weight(FontWeight(680.))
                                .child(account.label.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_color(t.dim)
                                .text_size(px(13.))
                                .child(usage::info(snap, &account))
                                .when(account.in_use, |d| d.child(chip(t, "In use", t.ok))),
                        ),
                ),
            )
            .child(usage::details(t, snap, &account, window.viewport_size().width < px(900.)))
            .child(heading_group(t, "Account preferences"))
            .child(
                panel(t)
                    .child(line(t, "Name", "On this Mac", self.name_field(t, 1, &dir, None, cx)))
                    .child(line(t, "Name on the board", "Up to 12 letters", self.name_field(t, 0, &dir, None, cx)))
                    .child(line(
                        t,
                        "Menu bar",
                        "Choose extra accounts and labels.",
                        button(
                            t,
                            "menu-settings-link",
                            "Menu bar settings…",
                            ButtonKind::Small,
                            true,
                            cx.listener(|_, _, _, cx| {
                                cx.emit(Navigate(Page::MenuBar));
                            }),
                        ),
                    ))
                    .child(line(
                        t,
                        "Warnings",
                        "Choose which accounts warn you.",
                        button(
                            t,
                            "warnings-link",
                            "Notifications…",
                            ButtonKind::Small,
                            true,
                            cx.listener(|_, _, _, cx| cx.emit(Navigate(Page::Notifications))),
                        ),
                    )),
            );
        if !codex {
            let state = self.hooks.iter().find(|h| h.dir == dir).map(|h| &h.status);
            let installed = matches!(state, Some(HookStatus::Installed));
            let readable = !matches!(state, Some(HookStatus::Unreadable(_)));
            let folder = dir.clone();
            let review = button(
                t,
                "review-live",
                if installed { "Turn off…" } else { "Set up…" },
                ButtonKind::Normal,
                readable,
                cx.listener(move |v, _, w, cx| {
                    w.focus(&v.reset_focus);
                    v.plan_hooks(
                        if installed { HookAction::Remove } else { HookAction::Install },
                        vec![folder.clone()],
                    );
                    cx.notify()
                }),
            );
            let text=match state{
                Some(HookStatus::Unreadable(_))=>"Can’t read this account’s Claude Code settings. Check the file in its folder.",
                Some(HookStatus::Stale(_)|HookStatus::Partial|HookStatus::Legacy)=>"Review and update the entry in Claude Code settings to use this copy of Mini Display.",
                _=>"The board reacts the moment a chat starts, finishes or needs you. Mini Display adds a small entry to this account’s Claude Code settings.",
            };
            let show = dir.clone();
            content = content.child(div().mt(px(12.))).child(
                panel(t).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .py(px(10.))
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .flex_col()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .font_weight(FontWeight(550.))
                                        .child("Live updates")
                                        .child(self.live(t, &dir, true)),
                                )
                                .child(div().text_size(px(12.5)).text_color(t.dim).child(text)),
                        )
                        .when(installed, |d| {
                            d.child(button(
                                t,
                                "review-installed",
                                "Review change",
                                ButtonKind::Normal,
                                true,
                                cx.listener(move |v, _, w, cx| {
                                    match review::Sheet::hooks(&show, &review_name) {
                                        Ok(sheet) => {
                                            v.review = Some(sheet);
                                            w.focus(&v.reset_focus);
                                        }
                                        Err(e) => v.hook_msg = Some((Tone::Bad, e)),
                                    }
                                    cx.notify()
                                }),
                            ))
                        })
                        .child(review),
                ),
            );
            if let Some((tone, msg)) = &self.hook_msg {
                content = content.child(notice(t, *tone, msg.clone()));
            }
        }
        if let Some(error) = snap.errors.iter().find(|e| e.dir == account.folder) {
            content = content.child(notice(t, Tone::Warn, error.message.clone()));
        }
        let show = dir.clone();
        let confirm = self.account_options.as_ref() == Some(&dir);
        let enough = self.settings.accounts().count() > 1;
        let mut buttons = div().flex().gap(px(8.)).when(confirm, |d| {
            d.child(button(
                t,
                "cancel-remove",
                "Cancel",
                ButtonKind::Normal,
                true,
                cx.listener(|v, _, _, cx| {
                    v.account_options = None;
                    cx.notify()
                }),
            ))
        });
        buttons = buttons.child(button(
            t,
            "remove-account",
            if confirm { "Confirm removal" } else { "Remove…" },
            ButtonKind::Destructive,
            enough,
            cx.listener(move |v, _, _, cx| {
                if !confirm {
                    v.account_options = Some(dir.clone());
                    cx.notify();
                    return;
                }
                v.save(|s, _| {
                    if s.accounts().count() <= 1 {
                        return;
                    }
                    for list in [
                        &mut s.config_dirs,
                        &mut s.codex_dirs,
                        &mut s.menu_order,
                        &mut s.menu_also,
                        &mut s.warnings_off,
                        &mut s.account_order,
                    ] {
                        list.retain(|x| x != &dir);
                    }
                    for labels in [&mut s.menu_labels, &mut s.account_labels, &mut s.mac_labels] {
                        labels.retain(|(x, _)| x != &dir);
                    }
                    if s.device_account.as_ref() == Some(&dir) {
                        s.device_account = None;
                    }
                });
                v.account_options = None;
                if v.notice.is_none() {
                    cx.emit(Navigate(Page::Accounts))
                }
                cx.notify();
            }),
        ));
        content.child(heading_group(t, "Details")).child(
            panel(t)
                .child(line(
                    t,
                    "Folder",
                    display_path(&account.folder, &self.paths.home),
                    button(t, "show-folder", "Show in Finder", ButtonKind::Normal, true, move |_, _, cx| {
                        cx.reveal_path(&show)
                    }),
                ))
                .child(line(
                    t,
                    "Remove this account",
                    if enough {
                        "Stops following this account. Files stay in place. Turn off live updates first to remove hooks."
                    } else {
                        "Add another account before removing the last one."
                    },
                    buttons,
                )),
        )
    }

    pub(super) fn menu_settings(&self, t: &Theme, cx: &mut Context<Self>) -> Div {
        let s = &self.settings;
        let mut preview = div()
            .flex()
            .items_center()
            .justify_end()
            .flex_wrap()
            .gap(px(25.))
            .px(px(14.))
            .min_h(px(24.))
            .rounded(px(7.))
            .bg(rgb(if t.dark { 0x1e1e20 } else { 0xececec }))
            .text_size(px(13.));
        let items =
            self.snap.as_ref().map(|snap| menubar::items(s, snap, mini_display_core::unix_now())).unwrap_or_default();
        let dot = || {
            div()
                .absolute()
                .right(px(1.))
                .top(px(1.))
                .size(px(6.))
                .rounded_full()
                .border_1()
                .border_color(t.panel)
                .bg(t.text)
        };
        if items.is_empty() {
            let waiting = self.snap.as_ref().is_some_and(|s| crate::tray::header::glyph_state(s).1);
            preview = preview
                .child(div().relative().child(super::super::mark().size(px(18.))).when(waiting, |m| m.child(dot())));
        }
        for item in items {
            let ink = if item.stale { t.dim } else { t.text };
            preview = preview.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(menubar::NUMBER_SIZE))
                    .text_color(ink)
                    .child(
                        div()
                            .relative()
                            .child(usage::glyph(t, item.codex, menubar::MARK_SIZE).text_color(ink))
                            .when(item.waiting, |m| m.child(dot())),
                    )
                    .child(item.title),
            );
        }
        preview = preview.child(div().text_color(t.dim).child(chrono::Local::now().format("%a %-I:%M").to_string()));
        let mut menu = panel(t)
            .child(
                div()
                    .py(px(14.))
                    .border_b_1()
                    .border_color(t.line)
                    .child(div().text_size(px(12.)).text_color(t.dim).mb(px(8.)).child("Preview"))
                    .child(preview),
            )
            .child(line(
                t,
                "The accounts in use",
                "One item for each kind in use: your Claude account and Codex",
                Self::flip(t, "menu-in-use", s.menu_in_use, cx, |s, on| s.menu_in_use = on),
            ));
        let automatic = self.snap.as_ref().map(|snap| menubar::automatic(s, snap)).unwrap_or_default();
        let accounts = s.menu_accounts();
        if !accounts.is_empty() {
            menu = div().flex().flex_col().child(menu).child(heading_group(t, "Always show")).child(div());
        }
        let mut extras = panel(t);
        for (i, (dir, codex)) in accounts.into_iter().enumerate() {
            let account = self.account(dir, codex);
            let by_default = automatic.iter().any(|r| r.folder == account.folder);
            extras = extras.child(
                div()
                    .flex()
                    .items_center()
                    .min_h(px(52.))
                    .gap(px(8.))
                    .border_b_1()
                    .border_color(t.line)
                    .child(usage::glyph(t, codex, 14.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().truncate().font_weight(FontWeight(550.)).child(account.label.clone()))
                            .when(by_default, |d| {
                                d.child(div().text_size(px(12.5)).text_color(t.dim).child("Shown while in use"))
                            }),
                    )
                    .child(self.name_field(t, i, dir, Some(menubar::initials(&account.label, codex)), cx))
                    .when(by_default, |d| d.child(toggle(t, ("menu-also", i), true, false, |_, _, _| {})))
                    .when(!by_default, |d| d.child(self.toggle_account(t, i, dir, false, cx))),
            );
        }
        menu.child(extras.child(line(
            t,
            "Number",
            "",
            Self::select(t, "menu-used", &[(false, "% left"), (true, "% used")], s.menu_used, cx, |s, v| {
                s.menu_used = v
            }),
        )))
    }
}
