//! A reset can start only from the Board page. The command is bound to the
//! snapshot the user reviewed. Only a matching receipt means success.
use super::*;
use gpui::{anchored, deferred, FontWeight};
use std::time::Instant;
pub(super) enum Sheet {
    Confirm(String),
    Pending(String, Instant),
    Done,
    Failed,
}
impl SettingsView {
    pub(super) fn pair_again(&mut self, cx: &mut Context<Self>) {
        self.reset_sheet = None;
        let _ = std::fs::remove_file(self.paths.state_dir.join("pair-again"));
        let _ = ipc::send_command(&self.paths, &AppCommand::Reconnect);
        cx.notify();
    }
    pub(super) fn poll_reset(&mut self) {
        let Some(Sheet::Pending(id, started)) = &self.reset_sheet else { return };
        let reply = std::fs::read_to_string(self.paths.state_dir.join("reset-result")).unwrap_or_default();
        if reply == format!("{id} done") {
            self.reset_sheet = Some(Sheet::Done);
        } else if reply.starts_with(&format!("{id} ")) || started.elapsed().as_secs() > 37 {
            self.reset_sheet = Some(Sheet::Failed);
        }
    }
    pub(super) fn reset_modal(&self, t: &Theme, w: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = w.viewport_size();
        let (title,body)=match self.reset_sheet.as_ref().unwrap(){
            Sheet::Confirm(_)=>("Reset the board to factory settings?","This erases its Wi-Fi network, pairing, brightness, sounds, buttons and display settings. The board restarts and waits to pair again. Your accounts and usage history on this Mac stay."),
            Sheet::Pending(..)=>("Resetting…","If the board asks, tap its screen to confirm within 30 seconds."),
            Sheet::Done=>("Board reset. It's ready to pair again.","If Mini Display is still listed in System Settings → Bluetooth, remove it there first."),
            Sheet::Failed=>("Reset wasn’t confirmed","Check your connection and try again.")
        };
        let mut actions = div().flex().justify_end().gap(px(12.)).items_center();
        if matches!(self.reset_sheet, Some(Sheet::Done)) {
            actions = actions.child(button(
                t,
                "pair-again",
                "Pair again",
                ButtonKind::Primary,
                true,
                cx.listener(|v, _, _, cx| v.pair_again(cx)),
            ));
        } else if !matches!(self.reset_sheet, Some(Sheet::Pending(..))) {
            actions = actions.child(button(
                t,
                "cancel-reset",
                "Cancel",
                ButtonKind::Normal,
                true,
                cx.listener(|v, _, _, cx| {
                    v.reset_sheet = None;
                    cx.notify()
                }),
            ));
        }
        if let Some(Sheet::Confirm(id)) = &self.reset_sheet {
            let target = id.clone();
            actions = actions.child(button(
                t,
                "confirm-reset",
                "Reset board",
                ButtonKind::Destructive,
                true,
                cx.listener(move |v, _, _, cx| {
                    if !matches!(v.reset_sheet, Some(Sheet::Confirm(_))) {
                        return;
                    }
                    let _ = std::fs::remove_file(v.paths.state_dir.join("reset-result"));
                    v.reset_sheet = Some(
                        if v.snap.as_ref().and_then(|s| s.board_id.as_ref()) == Some(&target)
                            && ipc::send_command(&v.paths, &AppCommand::FactoryReset(target.clone())).is_ok()
                        {
                            Sheet::Pending(target.clone(), Instant::now())
                        } else {
                            Sheet::Failed
                        },
                    );
                    cx.notify()
                }),
            ));
        }
        let card = mini::panel(t)
            .w(px(430.))
            .p(px(22.))
            .gap(px(16.))
            .child(div().font_weight(FontWeight(650.)).text_size(px(17.)).child(title))
            .child(div().text_color(t.dim).child(body))
            .child(actions);
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .id("factory-sheet")
                    .occlude()
                    .track_focus(&self.reset_focus)
                    .on_key_down(cx.listener(|v, e: &KeyDownEvent, w, cx| {
                        if v.sheet_key(e, w, cx) {
                            return;
                        }
                        if matches!(e.keystroke.key.as_str(), "escape" | "enter")
                            && !matches!(v.reset_sheet, Some(Sheet::Pending(..)))
                        {
                            v.reset_sheet = None;
                            cx.notify()
                        }
                        cx.stop_propagation()
                    }))
                    .w(view.width)
                    .h(view.height)
                    .bg(with_alpha(t.surface, 0.76))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(card),
            ),
        )
        .with_priority(4)
    }
}
