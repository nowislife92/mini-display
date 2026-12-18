//! Choose a provider before resolving its account folder.
use super::*;
use gpui::{anchored, deferred, FontWeight};
use mini_display_core::usage::Provider;
#[derive(Default)]
pub(super) struct Sheet {
    provider: Provider,
    checking: Option<std::sync::Arc<()>>,
    error: Option<String>,
}

fn browse(home: &Path, codex: bool) -> Option<PathBuf> {
    use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
    use objc2_foundation::{NSString, NSURL};
    let panel = NSOpenPanel::openPanel(objc2::MainThreadMarker::new()?);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setCanCreateDirectories(false);
    panel.setAllowsMultipleSelection(false);
    panel.setShowsHiddenFiles(true);
    panel.setPrompt(Some(&NSString::from_str("Add account")));
    panel.setMessage(Some(&NSString::from_str(if codex {
        "Choose the Codex folder containing auth.json."
    } else {
        "Choose the Claude Code settings folder for this account."
    })));
    panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(home.to_str()?))));
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    Some(PathBuf::from(panel.URL()?.path()?.to_string()))
}

fn validate(settings: &Settings, home: &Path, path: &Path, codex: bool) -> Result<(), &'static str> {
    if !path.is_dir() {
        return Err("That folder isn’t on this Mac. Choose another folder.");
    }
    if path == home || home.canonicalize().is_ok_and(|dir| path.canonicalize().as_ref().ok() == Some(&dir)) {
        return Err("Choose the profile folder inside your home folder.");
    }
    if path.to_str().is_none_or(|s| s.contains([',', '#', '\r', '\n'])) {
        return Err("Choose a folder without commas, line breaks or # in its name.");
    }
    if settings
        .accounts()
        .any(|(dir, _)| dir == path || dir.canonicalize().is_ok_and(|d| path.canonicalize().as_ref().ok() == Some(&d)))
    {
        return Err("This account is already in the list.");
    }
    if codex != mini_display_core::codex::is_codex_dir(path) {
        return Err(if codex {
            "Choose the Codex folder that contains auth.json."
        } else {
            "That looks like a Codex folder. Select Codex to add it."
        });
    }
    let known_claude = path == home.join(".claude")
        || path.join(".credentials.json").is_file()
        || path.join(".claude.json").is_file()
        || (path.join("projects").is_dir() && path.join("history.jsonl").is_file());
    if !codex && !known_claude {
        return Err("Choose a Claude Code profile folder, usually ~/.claude. Sign in to Claude Code first.");
    }
    Ok(())
}

impl SettingsView {
    fn add_folder(&mut self, path: PathBuf, codex: bool, cx: &mut Context<Self>) {
        match validate(&self.settings, &self.paths.home, &path, codex) {
            Err(why) => {
                if let Some(sheet) = &mut self.adding {
                    sheet.error = Some(why.into())
                }
            }
            Ok(()) => {
                self.save(|s, _| if codex { s.codex_dirs.push(path) } else { s.config_dirs.push(path) });
                self.adding = None;
            }
        }
        cx.notify();
    }
    fn add_copilot(&mut self, cx: &mut Context<Self>) {
        let Some(sheet) = self.adding.as_mut() else { return };
        let pending = std::sync::Arc::new(());
        sheet.checking = Some(pending.clone());
        sheet.error = None;
        cx.notify();
        crate::ui::run_blocking(cx, crate::copilot::check, move |v, result, cx| {
            // Closing the sheet or choosing a different provider cancels the request.
            let Some(sheet) =
                v.adding.as_mut().filter(|s| s.checking.as_ref().is_some_and(|t| std::sync::Arc::ptr_eq(t, &pending)))
            else {
                return;
            };
            sheet.checking = None;
            match result {
                Ok(()) => {
                    v.save(|s, _| s.copilot = true);
                    v.adding = None;
                }
                Err(e) => sheet.error = Some(e.message().into()),
            }
            cx.notify()
        })
    }
    pub(super) fn add_modal(&self, sheet: &Sheet, t: &Theme, w: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = w.viewport_size();
        let provider = sheet.provider;
        let codex = provider == Provider::Codex;
        let github = provider == Provider::Copilot;
        let folder = if codex { ".codex" } else { ".claude" };
        let path = self.paths.home.join(folder);
        let suggestion = format!("Add ~/{folder}");
        let chooser = segmented(
            t,
            "add-provider",
            &[(Provider::Claude, "Claude Code"), (Provider::Codex, "Codex"), (Provider::Copilot, "GitHub Copilot")],
            &provider,
            true,
            {
                let target = cx.entity().downgrade();
                move |selected, _, cx| {
                    let _ = target.update(cx, |v, cx| {
                        v.adding = Some(Sheet { provider: selected, ..Default::default() });
                        cx.notify()
                    });
                }
            },
        );
        let help = match provider {
            Provider::Copilot if self.settings.copilot => "GitHub Copilot is already in Accounts.",
            Provider::Copilot => "Use your GitHub CLI sign-in. Copilot appears only on this Mac.",
            Provider::Codex => "Choose the account folder containing auth.json, usually ~/.codex. For an Orca profile, choose its own Codex folder.",
            Provider::Claude => "Choose the Claude Code settings folder, usually ~/.claude. For an Orca profile, choose its own Claude folder.",
        };
        let actions = div()
            .flex()
            .gap(px(8.))
            .items_center()
            .child(button(
                t,
                "cancel-add",
                "Cancel",
                ButtonKind::Normal,
                true,
                cx.listener(|v, _, _, cx| {
                    v.adding = None;
                    cx.notify()
                }),
            ))
            .child(div().flex_1());
        let actions = if github {
            actions.child(button(
                t,
                "add-copilot",
                if sheet.checking.is_some() { "Checking…" } else { "Add Copilot" },
                ButtonKind::Primary,
                !self.settings.copilot && sheet.checking.is_none(),
                cx.listener(|v, _, _, cx| v.add_copilot(cx)),
            ))
        } else {
            actions
                .when(path.is_dir() && !self.settings.accounts().any(|(d, _)| d == &path), |d| {
                    d.child(button(
                        t,
                        "add-default",
                        suggestion,
                        ButtonKind::Normal,
                        true,
                        cx.listener(move |v, _, _, cx| v.add_folder(path.clone(), codex, cx)),
                    ))
                })
                .child(button(
                    t,
                    "choose-account",
                    "Choose folder…",
                    ButtonKind::Primary,
                    true,
                    cx.listener(move |v, _, _, cx| {
                        if let Some(p) = browse(&v.paths.home, codex) {
                            v.add_folder(p, codex, cx)
                        }
                    }),
                ))
        };
        let content = div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .w(px(482.))
            .p(px(24.))
            .rounded(px(12.))
            .bg(t.panel)
            .text_color(t.text)
            .child(div().text_size(px(17.)).font_weight(FontWeight(650.)).child("Add account"))
            .child(div().flex().items_center().gap(px(16.)).child("Provider").child(chooser))
            .child(div().text_size(px(14.)).text_color(t.dim).child(help))
            .when_some(sheet.error.clone(), |d, e| d.child(div().text_size(px(13.)).text_color(t.bad).child(e)))
            .child(actions);
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .id("add-modal")
                    .occlude()
                    .track_focus(&self.reset_focus)
                    .on_key_down(cx.listener(|v, e: &KeyDownEvent, w, cx| {
                        if v.sheet_key(e, w, cx) {
                            return;
                        }
                        if e.keystroke.key == "escape" {
                            v.adding = None;
                            cx.stop_propagation();
                            cx.notify()
                        }
                    }))
                    .w(view.width)
                    .h(view.height)
                    .bg(with_alpha(t.surface, 0.74))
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
    fn home_and_project_settings_are_not_profile_folders() {
        let home = std::env::temp_dir().join(format!("mini-home-add-{}", std::process::id()));
        let project = home.join("project/.claude");
        let default = home.join(".claude");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&default).unwrap();
        std::fs::write(home.join(".claude.json"), "{}").unwrap();
        std::fs::write(project.join("settings.json"), "{}").unwrap();
        let settings = Settings::from_config(&Default::default(), &mini_display_core::Paths::for_user(), None);
        assert!(validate(&settings, &home, &home, false).is_err());
        assert!(validate(&settings, &home, &project, false).is_err());
        assert!(validate(&settings, &home, &default, false).is_ok());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn wrong_kind_duplicate_and_unrelated_directories_are_rejected() {
        let root = std::env::temp_dir().join(format!("mini-add-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let paths = mini_display_core::Paths::for_user();
        let mut settings = Settings::from_config(&Default::default(), &paths, None);
        assert!(validate(&settings, &paths.home, &root, false).is_err());
        std::fs::write(root.join("settings.json"), "{}").unwrap();
        assert!(validate(&settings, &paths.home, &root, false).is_err());
        std::fs::create_dir_all(root.join("projects")).unwrap();
        assert!(validate(&settings, &paths.home, &root, false).is_err());
        std::fs::write(root.join("history.jsonl"), "").unwrap();
        assert!(validate(&settings, &paths.home, &root, false).is_ok());
        std::fs::write(root.join("auth.json"), "{}").unwrap();
        assert!(validate(&settings, &paths.home, &root, false).is_err());
        assert!(validate(&settings, &paths.home, &root, true).is_ok());
        settings.codex_dirs.push(root.clone());
        assert!(validate(&settings, &paths.home, &root, true).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
