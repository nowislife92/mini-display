//! Review only the entries Mini Display added. Never show unrelated settings.
use super::*;
use gpui::{anchored, deferred, ClipboardItem, FontWeight};
use std::io::{BufRead, BufReader};

pub(super) struct Sheet {
    title: String,
    path: PathBuf,
    text: String,
    hooks: bool,
}

fn additions(before: &str, after: &str) -> Result<String, String> {
    let parse = |s: &str| {
        serde_json::from_str::<serde_json::Value>(s).map_err(|_| "Couldn't read the live updates settings.".to_string())
    };
    let with = parse(before)?;
    let without = parse(after)?;
    let mut changed = serde_json::Map::new();
    if let Some(hooks) = with["hooks"].as_object() {
        for (event, rows) in hooks {
            let kept = without["hooks"][event].as_array();
            let mut added = Vec::new();
            for row in rows.as_array().into_iter().flatten() {
                if kept.is_some_and(|list| list.contains(row)) {
                    continue;
                }
                let mut delta = row.clone();
                // Preserve the matcher's fields, excluding any other commands
                // that share this matcher with a Mini Display entry.
                if let Some(commands) = delta["hooks"].as_array_mut() {
                    commands.retain(|cmd| {
                        !kept
                            .into_iter()
                            .flatten()
                            .any(|item| item["hooks"].as_array().is_some_and(|list| list.contains(cmd)))
                    });
                    if commands.is_empty() {
                        continue;
                    }
                }
                added.push(delta);
            }
            if !added.is_empty() {
                changed.insert(event.clone(), added.into());
            }
        }
    }
    if changed.is_empty() {
        return Err("No Mini Display hooks were found.".into());
    }
    Ok(serde_json::to_string_pretty(&serde_json::json!({"hooks":changed}))
        .unwrap()
        .lines()
        .map(|s| format!("+ {s}"))
        .collect::<Vec<_>>()
        .join("\n"))
}
fn tail(file: impl std::io::Read) -> std::io::Result<String> {
    let mut buf = std::collections::VecDeque::new();
    for line in BufReader::new(file).lines() {
        if buf.len() == 500 {
            buf.pop_front();
        }
        buf.push_back(line?);
    }
    Ok(buf.into_iter().collect::<Vec<_>>().join("\n"))
}
impl Sheet {
    pub(super) fn activity(path: PathBuf) -> Self {
        let text = std::fs::File::open(&path)
            .and_then(tail)
            .unwrap_or_else(|e| format!("Couldn’t read the activity log. {e}"));
        Self { title: "Activity log".into(), path, text, hooks: false }
    }
    pub(super) fn hooks(dir: &Path, name: &str) -> Result<Self, String> {
        let plan = hooks::plan_uninstall(dir).map_err(|e| e.to_string())?;
        let text = additions(plan.before.as_deref().unwrap_or("{}"), &plan.after)?;
        Ok(Self { title: format!("Live updates for {name}"), path: plan.path, text, hooks: true })
    }
}
impl SettingsView {
    pub(super) fn review_modal(
        &self,
        sheet: &Sheet,
        t: &Theme,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let path = sheet.path.clone();
        let view = w.viewport_size();
        let mut actions = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(button(t, "review-reveal", "Show in Finder", ButtonKind::Normal, true, move |_, _, cx| {
                cx.reveal_path(&path)
            }))
            .child(div().flex_1());
        if sheet.hooks {
            let dir = sheet.path.parent().unwrap().to_owned();
            actions = actions.child(button(
                t,
                "review-remove",
                "Turn off",
                ButtonKind::Normal,
                true,
                cx.listener(move |v, _, _, cx| {
                    v.review = None;
                    v.plan_hooks(HookAction::Remove, vec![dir.clone()]);
                    cx.notify()
                }),
            ));
        } else {
            let text = sheet.text.clone();
            actions = actions.child(button(t, "review-copy", "Copy", ButtonKind::Normal, true, move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
            }));
        }
        actions = actions.child(button(
            t,
            "review-done",
            "Done",
            ButtonKind::Primary,
            true,
            cx.listener(|v, _, _, cx| {
                v.review = None;
                cx.notify()
            }),
        ));
        let lines = if sheet.hooks {
            div()
                .flex()
                .flex_col()
                .children(sheet.text.lines().map(|line| {
                    let body = line.strip_prefix("+ ").unwrap_or(line);
                    let punctuation = body.trim().chars().all(|ch| "{}[],".contains(ch));
                    div()
                        .flex()
                        .flex_none()
                        .child(div().w(px(18.)).flex_none().text_color(t.dim).child("+"))
                        .child(div().text_color(if punctuation { t.dim } else { t.ok }).child(body.to_owned()))
                }))
                .into_any_element()
        } else {
            div().text_color(t.text).child(sheet.text.clone()).into_any_element()
        };
        let content=mini::panel(t).p(px(22.)).gap(px(13.)).w(px(620.)).child(div().font_weight(FontWeight(650.)).text_size(px(17.)).child(sheet.title.clone()))
            .child(div().text_size(px(13.)).text_color(t.dim).child(if sheet.hooks{"Mini Display adds a small hook to this account's Claude settings so the board hears about prompts and replies the moment they happen."}else{"The last 500 lines. Review before sharing."}))
            .child(div().id("review-lines").h((view.height-px(260.)).min(px(360.))).overflow_scroll().p(px(12.)).rounded(px(8.)).bg(t.bg).font_family(FONT_MONO).text_size(px(12.)).line_height(px(18.)).child(lines))
            .child(div().truncate().text_color(t.dim).text_size(px(12.)).child(display_path(&sheet.path.display().to_string(),&self.paths.home))).child(actions);
        self.review_sheet(content, t, w, cx)
    }
    pub(super) fn review_sheet(
        &self,
        content: gpui::Div,
        t: &Theme,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let view = w.viewport_size();
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .id("review-modal")
                    .occlude()
                    .track_focus(&self.reset_focus)
                    .on_key_down(cx.listener(|v, e: &KeyDownEvent, w, cx| {
                        if v.sheet_key(e, w, cx) {
                            return;
                        }
                        if e.keystroke.key == "escape" {
                            v.review = None;
                            v.preview = None;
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
                    .child(content),
            ),
        )
        .with_priority(4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn log_is_limited_and_ordered() {
        let words = (0..600).map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(tail(words.join("\n").as_bytes()).unwrap(), words[100..].join("\n"));
    }
    #[test]
    fn review_only_displays_the_installed_command() {
        let text = additions(
            r#"{"env":{"unrelated":"private"},"hooks":{"Stop":[{"hooks":[{"command":"custom"},{"command":"new"}]}]}}"#,
            r#"{"hooks":{"Stop":[{"hooks":[{"command":"custom"}]}]}}"#,
        )
        .unwrap();
        assert!(text.contains("new") && !text.contains("custom") && !text.contains("private"));
        assert!(text.lines().all(|l| l.starts_with("+ ")));
    }
}
