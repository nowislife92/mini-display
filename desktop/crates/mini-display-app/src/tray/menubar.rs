//! The Settings preview and the native status items share the same selection.
use crate::ipc::{AccountRowSnap, StatusSnapshot};
use mini_display_core::config::Settings;
use mini_display_core::usage::Provider;
use std::path::Path;

/// Status items and their Settings preview use the same point sizes.
pub(crate) const MARK_SIZE: f32 = 15.;
pub(crate) const NUMBER_SIZE: f32 = 11.;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Item {
    pub page: crate::Page,
    pub provider: Provider,
    pub name: String,
    pub title: String,
    pub stale: bool,
    pub waiting: bool,
}

impl Item {
    /// Staleness changes button opacity. The page selects the panel.
    /// Neither changes the status image or its accessibility label.
    pub(super) fn same_template(&self, other: &Self) -> bool {
        self.provider == other.provider
            && self.title == other.title
            && self.name == other.name
            && self.waiting == other.waiting
    }
}

pub(crate) fn initials(name: &str, provider: Provider) -> String {
    if provider == Provider::Codex {
        return "X".into();
    }
    let short: String = name
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|s| s.chars().next())
        .take(3)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if short.is_empty() {
        "C".into()
    } else {
        short
    }
}

fn number(row: &AccountRowSnap, used: bool) -> String {
    if row.unlimited() {
        return "Unlimited".into();
    }
    match row.pct {
        None => "–".into(),
        Some(p) => format!("{}%", if used { p.min(100) } else { 100u32.saturating_sub(p) }),
    }
}

/// Use the same provider fallback for the status bar and Settings, even
/// before the daemon can identify the active folder of each kind.
pub(crate) fn automatic<'a>(cfg: &Settings, snap: &'a StatusSnapshot) -> Vec<&'a AccountRowSnap> {
    let mut visible = Vec::new();
    let rows = &snap.accounts;
    if cfg.menu_in_use {
        for kind in [Provider::Claude, Provider::Codex] {
            let mut eligible = rows.iter().filter(|r| r.provider == kind);
            if let Some(row) = eligible
                .clone()
                .find(|r| r.in_use)
                .or_else(|| eligible.clone().find(|r| Some(&r.folder) == snap.menu_account.as_ref()))
                .or_else(|| eligible.next())
            {
                visible.push(row);
            }
        }
    }
    visible
}

pub(crate) fn items(cfg: &Settings, snap: &StatusSnapshot, now: i64) -> Vec<Item> {
    let mut visible = automatic(cfg, snap);
    let rows = &snap.accounts;
    for (path, provider) in cfg.mac_accounts(true) {
        let pinned = if provider == Provider::Copilot { cfg.copilot_menu } else { cfg.menu_also.contains(path) };
        if !pinned {
            continue;
        }
        if let Some(row) = rows.iter().find(|r| Path::new(&r.folder) == path) {
            if !visible.iter().any(|v| v.folder == row.folder) {
                visible.push(row);
            }
        }
    }
    // The oldest waiting chat with a known provider owns the single dot.
    // A provider maps to its in-use account, never an arbitrary pinned one.
    // Entries are already in visual order, left to right.
    let mut waiting = None;
    for chat in snap.chats.iter().filter(|chat| !chat.hidden) {
        waiting = Some(0);
        let provider = match chat.agent.as_str() {
            "codex" => Provider::Codex,
            "claude" | "claude-code" => Provider::Claude,
            _ => continue,
        };
        if let Some(index) = visible.iter().position(|row| row.provider == provider && row.in_use) {
            waiting = Some(index);
            break;
        }
    }
    visible
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let row = snap.menu_row(row, now);
            let mut title = number(&row, cfg.menu_used);
            if visible.iter().filter(|r| r.provider == row.provider).count() > 1 {
                let label = cfg
                    .menu_labels
                    .iter()
                    .find(|(d, _)| d == Path::new(&row.folder))
                    .map(|(_, l)| l.chars().take(4).collect())
                    .unwrap_or_else(|| initials(&row.label, row.provider));
                title = format!("{label} {title}");
            }
            Item {
                page: crate::Page::detail(&row.folder),
                provider: row.provider,
                title,
                name: row.label.clone(),
                stale: row.stale,
                waiting: waiting == Some(index),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mini_display_core::{config::ConfigFile, paths::Paths};

    #[test]
    fn copilot_is_pin_only_and_never_steals_an_active_dot() {
        use mini_display_core::copilot::{Reading, ID};
        let mut cfg = Settings::from_config(
            &ConfigFile::parse("copilot = on\nmenu_used = on\npercent_used = off\n"),
            &Paths::under(Path::new("/h")),
            None,
        );
        let mut s = StatusSnapshot::default();
        for provider in [Provider::Claude, Provider::Codex] {
            s.accounts.push(AccountRowSnap {
                folder: provider.name().into(),
                provider,
                in_use: true,
                ..Default::default()
            });
        }
        s.accounts.push(AccountRowSnap {
            folder: ID.into(),
            provider: Provider::Copilot,
            pct: Some(22),
            ..Default::default()
        });
        let before = items(&cfg, &s, 0);
        assert_eq!(before.len(), 2);
        cfg.copilot_menu = true;
        let pinned = items(&cfg, &s, 0);
        assert_eq!(pinned[..2], before);
        assert_eq!(pinned[2].title, "22%");
        cfg.menu_used = false;
        assert_eq!(items(&cfg, &s, 0)[2].title, "78%");
        s.accounts[2].pct = None;
        s.accounts[2].copilot = Some(Reading { plan: None, monthly: None });
        assert_eq!(items(&cfg, &s, 0)[2].title, "Unlimited");
        let panel = crate::tray::header::Header::new(&s, crate::ui::overview::RefreshState::Ready, 0, false);
        assert!(!panel.rows[2].metered);
        assert_eq!(panel.rows[2].value, "Unlimited");
    }

    #[test]
    fn waiting_moves_one_dot_without_changing_titles_or_item_count() {
        let cfg = Settings::from_config(
            &ConfigFile::parse("config_dirs = ~/w\ncodex_dirs = ~/x\n"),
            &Paths::under(Path::new("/h")),
            None,
        );
        let mut s = StatusSnapshot::default();
        for codex in [false, true] {
            s.accounts.push(AccountRowSnap {
                folder: format!("/h/{codex}"),
                provider: if codex { Provider::Codex } else { Provider::Claude },
                pct: Some(36),
                in_use: true,
                ..Default::default()
            });
        }
        let before = items(&cfg, &s, 0);
        let dots = |s: &StatusSnapshot| {
            let after = items(&cfg, s, 0);
            assert_eq!(after.len(), 2);
            for (a, b) in after.iter().zip(&before) {
                assert_eq!(a.title, b.title);
            }
            after.iter().map(|a| a.waiting).collect::<Vec<_>>()
        };
        assert_eq!(dots(&s), [false, false]);
        s.chats.push(crate::ipc::ChatSnap { agent: "codex".into(), ..Default::default() });
        s.chats.push(crate::ipc::ChatSnap { agent: "claude".into(), ..Default::default() });
        assert_eq!(dots(&s), [false, true]);
        s.chats[0].hidden = true;
        assert_eq!(dots(&s), [true, false]);
        s.chats[1].agent.clear();
        assert_eq!(dots(&s), [true, false]);
        s.chats[1].hidden = true;
        assert_eq!(dots(&s), [false, false]);
    }

    #[test]
    fn stale_opacity_and_focus_do_not_replace_the_status_template() {
        let item = Item {
            page: crate::Page::Detail(1),
            provider: Provider::Claude,
            name: "Work".into(),
            title: "70%".into(),
            stale: false,
            waiting: false,
        };
        assert!(item.same_template(&Item { stale: true, page: crate::Page::Detail(2), ..item.clone() }));
        assert!(!item.same_template(&Item { waiting: true, ..item.clone() }));
        assert!(!item.same_template(&Item { title: "71%".into(), ..item.clone() }));
        assert!(!item.same_template(&Item { name: "Other".into(), ..item.clone() }));
        assert!(!item.same_template(&Item { provider: Provider::Codex, ..item.clone() }));
    }

    #[test]
    fn board_used_and_menu_left_are_independent() {
        let mut cfg = Settings::from_config(
            &ConfigFile::parse("config_dirs = ~/w\ncodex_dirs = ~/x\npercent_used = on\n"),
            &Paths::under(Path::new("/h")),
            None,
        );
        let mut s = StatusSnapshot::default();
        for (kind, pct) in [(false, 97), (true, 11)] {
            s.accounts.push(AccountRowSnap {
                folder: format!("/h/{kind}"),
                provider: if kind { Provider::Codex } else { Provider::Claude },
                pct: Some(pct),
                in_use: true,
                ..Default::default()
            });
        }
        let values = |cfg: &Settings| items(cfg, &s, 0).into_iter().map(|a| a.title).collect::<Vec<_>>();
        assert!(cfg.percent_used);
        assert_eq!(values(&cfg), ["3%", "89%"]);
        cfg.menu_used = true;
        assert_eq!(values(&cfg), ["97%", "11%"]);
        cfg.percent_used = false;
        assert_eq!(values(&cfg), ["97%", "11%"]);
    }

    #[test]
    fn follows_orca_before_pin_and_only_labels_duplicates() {
        let mut cfg = Settings::from_config(
            &ConfigFile::parse("config_dirs = ~/w, ~/s\ncodex_dirs = ~/x\n"),
            &Paths::under(Path::new("/h")),
            None,
        );
        let row = |dir: &str, label: &str, pct, codex| AccountRowSnap {
            folder: format!("/h/{dir}"),
            label: label.into(),
            pct,
            provider: if codex { Provider::Codex } else { Provider::Claude },
            in_use: codex,
            resets_at: Some(20 + 3 * 86400),
            ..Default::default()
        };
        let mut s = StatusSnapshot {
            menu_account: Some("/h/w".into()),
            accounts: vec![
                row("w", "Work", Some(93), false),
                row("s", "Side project", Some(100), false),
                row("x", "Codex", Some(4), true),
            ],
            ..Default::default()
        };
        let titles =
            |c: &Settings, s: &StatusSnapshot| items(c, s, 20).into_iter().map(|i| i.title).collect::<Vec<_>>();
        assert_eq!(automatic(&cfg, &s).iter().map(|r| r.folder.as_str()).collect::<Vec<_>>(), ["/h/w", "/h/x"]);
        assert_eq!(titles(&cfg, &s), ["7%", "96%"]);
        cfg.menu_also = vec!["/h/w".into(), "/h/x".into(), "/h/s".into()];
        cfg.menu_order = vec!["/h/x".into(), "/h/s".into()];
        assert_eq!(titles(&cfg, &s), ["W 7%", "96%", "SP 0%"]);
        cfg.menu_labels = vec![("/h/s".into(), "B".into())];
        cfg.menu_used = true;
        cfg.menu_in_use = false;
        assert!(automatic(&cfg, &s).is_empty());
        s.accounts[0].pct = None;
        assert_eq!(titles(&cfg, &s), ["4%", "B 100%", "W –"]);
        cfg.menu_also.clear();
        assert!(items(&cfg, &s, 20).is_empty());
    }
}
