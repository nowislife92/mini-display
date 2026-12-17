//! One action installs the verified factory image linked into this application.
//! Never open a serial port merely because the window is showing.
use super::theme::Theme;
use super::widgets::{bar, button, card, para, ButtonKind};
use super::{command, Navigate};
use crate::{
    board_software,
    ipc::{self, AppCommand, FirmwareRecord},
    Page,
};
use futures::StreamExt as _;
use gpui::{div, prelude::*, px, Context, EventEmitter, Window};
use mini_display_core::Paths;
use mini_display_flash::device::{self, FlashProgress};

enum Message {
    Progress(FlashProgress),
    Finished(Result<(), String>),
}

#[derive(Default, PartialEq)]
enum Phase {
    #[default]
    Ready,
    Installing,
    Failed,
    Done,
}

/// One-action installer for the bundled Mini Display firmware.
pub struct FlasherView {
    paths: Paths,
    phase: Phase,
    progress: f32,
    message: String,
}
impl EventEmitter<Navigate> for FlasherView {}
impl FlasherView {
    /// Build the page without touching any serial ports.
    pub fn new(paths: Paths, _: &mut Context<Self>) -> Self {
        Self { paths, phase: Phase::Ready, progress: 0., message: String::new() }
    }
    /// Whether the user has an installation in progress.
    pub fn flashing(&self) -> bool {
        self.phase == Phase::Installing
    }
    /// Whether the build includes a verified image.
    pub fn image_ready(&self) -> bool {
        board_software::bundled().is_some()
    }
    /// Start a fresh installation review.
    pub fn activate(&mut self, cx: &mut Context<Self>) {
        if !self.flashing() {
            self.phase = Phase::Ready;
            self.message.clear();
            self.progress = 0.;
            cx.notify();
        }
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let Some(bundle) = board_software::bundled() else { return };
        if self.flashing() {
            return;
        }
        let Some(expected) = super::live_status(&self.paths)
            .and_then(|s| s.board_id)
            .or_else(|| std::fs::read_to_string(self.paths.state_dir.join("board-id")).ok())
            .filter(|id| crate::ipc::valid_board_id(id))
        else {
            self.message = "Connect your Mini Display first so its identity can be checked.".into();
            cx.notify();
            return;
        };
        self.phase = Phase::Installing;
        self.progress = 0.;
        self.message = "Checking the USB cable…".into();
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        cx.background_executor()
            .spawn(async move {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let ports = device::list_ports();
                    let port = match ports.as_slice() {
                        [] => return Err("Plug the board into this Mac with a USB data cable.".to_string()),
                        [p] => &p.path,
                        _ => return Err("Connect only one board, then try again.".to_string()),
                    };
                    crate::usb_install::install(port, bundle, &expected, &mut |p| {
                        let _ = tx.unbounded_send(Message::Progress(p));
                    })
                    .map_err(|e| e.to_string())
                }))
                .unwrap_or_else(|_| Err("The installer stopped unexpectedly.".into()));
                let _ = tx.unbounded_send(Message::Finished(r));
            })
            .detach();
        cx.spawn(async move |this, cx| {
            let mut bytes = bundle.merged().len().max(1);
            while let Some(msg) = rx.next().await {
                if this
                    .update(cx, |v, cx| {
                        match msg {
                            Message::Progress(FlashProgress::Start { total }) => {
                                bytes = total.max(1);
                                v.message = "Installing board software…".into()
                            }
                            Message::Progress(FlashProgress::Write { done }) => {
                                v.progress = (done as f32 / bytes as f32).min(1.)
                            }
                            Message::Progress(FlashProgress::Verify) => v.message = "Checking the installation…".into(),
                            Message::Progress(FlashProgress::Done) => v.message = "Restarting your board…".into(),
                            Message::Finished(Err(error)) => {
                                v.phase = Phase::Failed;
                                v.message = error
                            }
                            Message::Finished(Ok(())) => {
                                v.progress = 1.;
                                v.phase = Phase::Done;
                                v.message = format!("Installed {}. Your board is restarting.", bundle.version());
                                let _ = ipc::save_firmware_record(
                                    &v.paths,
                                    &FirmwareRecord { env: bundle.env().into(), ver: bundle.version().into() },
                                );
                                command(&v.paths, AppCommand::Reconnect);
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }
}
impl Render for FlasherView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::for_appearance(window.appearance());
        let hint = board_software::bundled()
            .map(|fw| {
                format!(
                    "Connect your AMOLED 2.16 with a USB data cable and leave it connected until {} is installed.",
                    fw.version()
                )
            })
            .unwrap_or_else(|| board_software::MISSING.to_string());
        let done = self.phase == Phase::Done;
        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(div().text_size(px(22.)).font_weight(gpui::FontWeight::BOLD).child("Reinstall over USB"))
            .child(
                card(&t)
                    .child(para(&t, hint))
                    .when(self.flashing(), |d| d.child(bar(&t, self.progress, t.accent)))
                    .child(
                        div()
                            .text_size(px(14.))
                            .text_color(if self.phase == Phase::Failed { t.bad } else { t.text })
                            .child(self.message.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(10.))
                            .when(done, |d| {
                                d.child(button(
                                    &t,
                                    "return-board",
                                    "Done",
                                    ButtonKind::Normal,
                                    true,
                                    cx.listener(|_, _, _, cx| cx.emit(Navigate(Page::Device))),
                                ))
                            })
                            .when(!done, |d| {
                                d.child(button(
                                    &t,
                                    "install-usb",
                                    if self.phase == Phase::Failed { "Try again" } else { "Reinstall over USB" },
                                    ButtonKind::Primary,
                                    self.image_ready() && !self.flashing(),
                                    cx.listener(|v, _, _, cx| v.start(cx)),
                                ))
                            }),
                    ),
            )
    }
}
