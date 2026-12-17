//! Where the daemon keeps its files.
//!
//! One state dir holds everything (config, hook files, events log, BLE
//! cache, logs, app state): `~/.config/mini-display` on Linux and macOS,
//! `%LOCALAPPDATA%\Clawdmeter` on Windows. The hook (`clawdmeter hook`)
//! resolves the same dir, so the two always agree.

use std::path::{Path, PathBuf};

/// All filesystem locations the daemon touches. Build one with
/// [`Paths::for_user`] in production or [`Paths::under`] in tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// The user's home dir; `~` in config values expands to this.
    pub home: PathBuf,
    /// The state dir: hook files, events log, BLE cache, logs, app state.
    pub state_dir: PathBuf,
    /// The key = value config file (in the state dir).
    pub config_file: PathBuf,
    /// Firmware downloads and update-check state.
    pub cache_dir: PathBuf,
}

impl Paths {
    /// The real per-user locations.
    pub fn for_user() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let state_dir = home.join(".config").join("mini-display");
        let config_file = state_dir.join("config");
        let cache_dir = dirs::cache_dir().unwrap_or_else(|| home.join(".cache")).join("mini-display");
        Paths { home, state_dir, config_file, cache_dir }
    }

    /// Rotating or deleting a log must not re-enable Open at login for
    /// an existing installation. Check before importing a legacy config.
    pub fn first_install(&self) -> bool {
        !self.config_file.exists()
            && !["daemon.log", ".imported", ".login-reviewed"].iter().any(|name| self.state_dir.join(name).exists())
    }

    /// Import durable preferences and state once. Never inherit process
    /// locks, in-flight commands, stale events or a pending attention alert.
    pub fn import_legacy(&self) -> std::io::Result<bool> {
        use std::fs;
        let old = self.home.join(".config/clawdmeter");
        if !old.is_dir() || self.config_file.exists() || self.state_dir.join(".imported").exists() {
            return Ok(false);
        }
        fs::create_dir_all(&self.state_dir)?;
        for item in fs::read_dir(old)? {
            let item = item?;
            let name = item.file_name();
            let short = name.to_string_lossy();
            if !item.file_type()?.is_file()
                || !matches!(
                    short.as_ref(),
                    "config" | "ble-address" | "usage-blocks.json" | "usage-history.json" | "quota-receipts.json"
                ) && !short.starts_with("config.bak")
            {
                continue;
            }
            let dest = self.state_dir.join(name);
            if dest.exists() {
                continue;
            }
            let temp = self.state_dir.join(format!(".import-{}", std::process::id()));
            fs::copy(item.path(), &temp)?;
            if let Err(e) = fs::hard_link(&temp, dest) {
                if e.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(e);
                }
            }
            fs::remove_file(temp)?;
        }
        fs::write(self.state_dir.join(".imported"), b"1")?;
        Ok(true)
    }

    /// Everything under one root (tests, portable installs).
    pub fn under(root: &Path) -> Self {
        let state_dir = root.join("state");
        Paths {
            home: root.to_path_buf(),
            config_file: state_dir.join("config"),
            state_dir,
            cache_dir: root.join("cache"),
        }
    }

    /// `events.log`, appended by the hook in event mode:
    /// `<unix_ts> <HookEventName> <session_id>` per line.
    pub fn events_log(&self) -> PathBuf {
        self.state_dir.join("events.log")
    }

    /// The attention alert file (`{"m": message, "s": session id}`).
    pub fn attention_file(&self) -> PathBuf {
        self.state_dir.join("attention")
    }

    /// Cached device address (one line).
    pub fn ble_address_file(&self) -> PathBuf {
        self.state_dir.join("ble-address")
    }

    /// Each account's usage-endpoint block (backoff), kept across restarts.
    pub fn usage_blocks_file(&self) -> PathBuf {
        self.state_dir.join("usage-blocks.json")
    }

    /// Expand a leading `~` / `~/` against [`Paths::home`].
    pub fn expand_tilde(&self, raw: &str) -> PathBuf {
        expand_tilde(&self.home, raw)
    }
}

/// Expand a leading `~` (alone, `~/x` or `~\x`) and `$HOME` against `home`.
pub fn expand_tilde(home: &Path, raw: &str) -> PathBuf {
    if raw == "~" || raw == "$HOME" {
        return home.to_path_buf();
    }
    for prefix in ["~/", "~\\", "$HOME/"] {
        if let Some(rest) = raw.strip_prefix(prefix) {
            return home.join(rest);
        }
    }
    PathBuf::from(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilde_expansion() {
        let h = Path::new("/home/u");
        assert_eq!(expand_tilde(h, "~"), PathBuf::from("/home/u"));
        assert_eq!(expand_tilde(h, "~/.claude-work"), PathBuf::from("/home/u/.claude-work"));
        assert_eq!(expand_tilde(h, "$HOME/.claude"), PathBuf::from("/home/u/.claude"));
        assert_eq!(expand_tilde(h, "/abs/dir"), PathBuf::from("/abs/dir"));
        assert_eq!(expand_tilde(h, "~other"), PathBuf::from("~other"));
    }

    #[test]
    fn under_layout() {
        let p = Paths::under(Path::new("/t"));
        assert_eq!(p.events_log(), PathBuf::from("/t/state/events.log"));
        assert_eq!(p.config_file, PathBuf::from("/t/state/config"));
        assert_eq!(p.ble_address_file(), PathBuf::from("/t/state/ble-address"));
    }

    #[test]
    fn user_layout_is_one_dir() {
        let p = Paths::for_user();
        assert!(p.state_dir.ends_with(".config/mini-display"));
        assert_eq!(p.config_file, p.state_dir.join("config"));
    }
}

#[test]
fn imports_once_and_skips_live_ipc() {
    let root = std::env::temp_dir().join(format!("mini-import-{}", std::process::id()));
    let paths = Paths::under(&root);
    let old = paths.home.join(".config/clawdmeter");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("config"), "first").unwrap();
    std::fs::write(old.join("app-commands"), "quit").unwrap();
    assert!(paths.import_legacy().unwrap());
    assert!(!paths.state_dir.join("app-commands").exists());
    std::fs::write(&paths.config_file, "own").unwrap();
    assert!(!paths.import_legacy().unwrap());
    assert_eq!(std::fs::read_to_string(old.join("config")).unwrap(), "first");
    assert_eq!(std::fs::read_to_string(paths.config_file).unwrap(), "own");
    let _ = std::fs::remove_dir_all(root);
}
