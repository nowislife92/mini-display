//! Folder selection shared by the daemon, Settings and the Mac menu bar.
use crate::{account_list::LIST_MAX, config::DeviceLayout, usage::Provider, Settings};
use std::path::{Path, PathBuf};

/// Current Claude and Codex folders, independent of a device pin.
pub type InUse = [Option<PathBuf>; 2];

/// Preserve the menu's provider fallback while a snapshot is starting up.
pub fn in_use<'a>(rows: impl Iterator<Item = (&'a Path, Provider, bool)> + Clone, recent: Option<&Path>) -> InUse {
    [Provider::Claude, Provider::Codex].map(|kind| {
        let mut eligible = rows.clone().filter(|(_, p, _)| *p == kind);
        eligible
            .clone()
            .find(|r| r.2)
            .or_else(|| eligible.clone().find(|r| Some(r.0) == recent))
            .or_else(|| eligible.next())
            .map(|r| r.0.to_owned())
    })
}

impl Settings {
    /// Automatic items first, then extra pins in menu order. Copilot is pin-only.
    pub fn menu_selection(&self, active: &InUse, automatic_only: bool) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        if self.menu_in_use {
            paths.extend(active.iter().flatten().cloned());
        }
        if !automatic_only {
            for (dir, provider) in self.mac_accounts(true) {
                let pinned =
                    if provider == Provider::Copilot { self.copilot_menu } else { self.menu_also.contains(dir) };
                if pinned && !paths.contains(dir) {
                    paths.push(dir.clone());
                }
            }
        }
        paths
    }

    /// The accounts the board may show, in account order and never empty. With
    /// every account on screen at once they stop at four, keeping those in use;
    /// one at a time has room for all of them.
    pub fn board_selection(&self, active: &InUse) -> Vec<(&PathBuf, Provider)> {
        let ordered = self.accounts_in_order();
        let menu = self.board_menu.then(|| self.menu_selection(active, false));
        let mut shown: Vec<_> = ordered
            .iter()
            .copied()
            .filter(|(d, _)| menu.as_ref().map_or_else(|| !self.board_hidden.contains(d), |m| m.contains(d)))
            .collect();
        if shown.is_empty() {
            let fallback =
                if self.board_menu { ordered.iter().find(|(d, _)| Some(*d) == active[0].as_ref()) } else { None };
            shown.extend(fallback.or_else(|| ordered.first()).copied());
        }
        while self.device_layout == DeviceLayout::All && shown.len() > LIST_MAX {
            let i = shown.iter().rposition(|(d, _)| !active.iter().flatten().any(|a| a == *d)).unwrap();
            shown.remove(i);
        }
        shown
    }

    /// No room for another tile. One at a time always has some.
    pub fn board_full(&self, shown: usize) -> bool {
        self.device_layout == DeviceLayout::All && shown >= LIST_MAX
    }

    /// One-at-a-time follows the legacy usage frame within the selection.
    pub fn board_rows(&self, active: &InUse, current: Option<&Path>) -> Vec<(&PathBuf, Provider)> {
        let rows = self.board_selection(active);
        if self.device_layout == DeviceLayout::One {
            let selected = current.or_else(|| self.chosen_account().map(PathBuf::as_path));
            return rows
                .iter()
                .find(|(d, _)| Some(d.as_path()) == selected)
                .or_else(|| rows.first())
                .copied()
                .into_iter()
                .collect();
        }
        rows
    }

    /// On the first edit of an overflowing list, persist the actual checkmarks
    /// so a fifth account doesn't silently take the newly available slot.
    pub fn toggle_board_account(&mut self, active: &InUse, dir: &Path) {
        let rows = self.board_selection(active);
        let checked = |path: &Path| rows.iter().any(|(d, _)| *d == path);
        if self.board_menu
            || !self.accounts().any(|(d, _)| d == dir)
            || (checked(dir) && rows.len() == 1)
            || (!checked(dir) && self.board_full(rows.len()))
        {
            return;
        }
        self.board_hidden =
            self.accounts().filter(|(d, _)| checked(d) == (*d == dir)).map(|(d, _)| d.clone()).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::ConfigFile, paths::Paths};

    fn settings(text: &str) -> Settings {
        Settings::from_config(&ConfigFile::parse(text), &Paths::under(Path::new("/h")), None)
    }
    fn active(claude: &str, codex: &str) -> InUse {
        [claude, codex].map(|d| (!d.is_empty()).then(|| Path::new("/h").join(d)))
    }
    fn names(s: &Settings, active: &InUse) -> String {
        let rows = s.board_selection(active);
        rows.iter().map(|(d, _)| d.file_name().unwrap().to_str().unwrap()).collect::<Vec<_>>().join(" ")
    }
    const FOUR: &str = "config_dirs = ~/a, ~/b, ~/c\ncodex_dirs = ~/x\n";
    const SIX: &str = "config_dirs = ~/a, ~/b, ~/c, ~/d, ~/e\ncodex_dirs = ~/x\n";

    #[test]
    fn choose_starts_with_everything_and_saves_only_changes() {
        let mut cfg = ConfigFile::parse(FOUR);
        let paths = Paths::under(Path::new("/h"));
        let mut s = settings(FOUR);
        assert_eq!(names(&s, &active("a", "x")), "a b c x");
        s.apply_to(&mut cfg, &paths);
        assert!(cfg.get("board_accounts").is_none() && cfg.get("board_hidden").is_none());
        s.toggle_board_account(&active("a", "x"), Path::new("/h/c"));
        s.board_menu = true;
        s.apply_to(&mut cfg, &paths);
        assert_eq!((cfg.get("board_accounts"), cfg.get("board_hidden")), (Some("menu"), Some("~/c")));
        s.board_menu = false;
        s.apply_to(&mut cfg, &paths);
        assert!(cfg.get("board_accounts").is_none());
        let back = Settings::from_config(&cfg, &paths, None);
        assert_eq!(names(&back, &active("a", "x")), "a b x", "switching modes keeps the ticks");
    }

    #[test]
    fn choose_is_exact_and_never_empty() {
        let mut s = settings(FOUR);
        let used = active("a", "x");
        for (dir, left) in [("a", "b c x"), ("x", "b c"), ("b", "c"), ("c", "c")] {
            s.toggle_board_account(&used, &Path::new("/h").join(dir));
            assert_eq!(names(&s, &used), left, "without {dir}, in use or not");
        }
        s.toggle_board_account(&used, Path::new("/h/a"));
        assert_eq!(names(&s, &used), "a c", "in the owner's order");
        s.board_hidden = ["a", "b", "c", "x"].map(|d| Path::new("/h").join(d)).to_vec();
        assert_eq!(names(&s, &used), "a", "a config that hides all");
    }

    #[test]
    fn more_than_four_keeps_those_in_use_and_the_shown_ticks() {
        let mut s = settings(SIX);
        let used = active("e", "x");
        assert_eq!(names(&s, &used), "a b e x");
        s.toggle_board_account(&used, Path::new("/h/c"));
        assert_eq!(names(&s, &used), "a b e x", "no room for a fifth");
        s.toggle_board_account(&used, Path::new("/h/b"));
        assert_eq!(names(&s, &used), "a e x", "an overflowed account doesn't take the free place");
        assert_eq!(names(&s, &active("c", "x")), "a e x", "a hidden account in use stays off");
        s.device_layout = DeviceLayout::One;
        s.board_hidden.clear();
        assert_eq!(names(&s, &used), "a b c d e x", "one at a time goes round them all");
        assert_eq!(s.board_rows(&used, Some(Path::new("/h/d"))).len(), 1);
        for left in ["a c d e x", "a b c d e x"] {
            s.toggle_board_account(&used, Path::new("/h/b"));
            assert_eq!(names(&s, &used), left, "and back on with five");
        }
    }

    #[test]
    fn menu_mode_follows_use_and_pins_without_copilot() {
        let mut s = settings(&format!("{FOUR}board_accounts = menu\nboard_hidden = ~/b\ncopilot = on\n"));
        assert_eq!(names(&s, &active("a", "x")), "a x");
        assert_eq!(names(&s, &active("b", "x")), "b x", "the ticks don't count here");
        s.menu_also = vec!["/h/c".into()];
        assert_eq!(names(&s, &active("b", "x")), "b c x");
        s.menu_in_use = false;
        assert_eq!(names(&s, &active("b", "x")), "c");
        s.menu_also.clear();
        s.copilot_menu = true;
        assert_eq!(s.menu_selection(&active("b", "x"), false).len(), 1, "Copilot only");
        assert_eq!(names(&s, &active("b", "x")), "b", "the Claude account in use");
        assert_eq!(names(&s, &active("", "x")), "a", "or the first");
        let mut many = settings(&format!("{SIX}board_accounts = menu\nmenu_also = ~/a, ~/b, ~/c, ~/d\n"));
        assert_eq!(names(&many, &active("e", "x")), "a b e x");
        many.config_dirs.clear();
        many.codex_dirs.clear();
        assert_eq!(names(&many, &InUse::default()), "");
    }
}
