//! Mini Display's per-user launchd job. Only our own property list is managed.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// How the app is launched at login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchMode {
    /// The tray app (desktop sessions).
    Tray,
    /// Headless `--daemon` (servers, no tray).
    Daemon,
}

impl LaunchMode {
    fn args(self) -> &'static [&'static str] {
        match self {
            LaunchMode::Tray => &[],
            LaunchMode::Daemon => &["--daemon"],
        }
    }
}

/// LaunchAgent label.
pub const LAUNCH_AGENT_LABEL: &str = "com.minidisplay.app";
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The LaunchAgent plist.
pub fn launch_agent_plist(exe: &Path, mode: LaunchMode, log_path: &Path) -> String {
    let mut args = format!("        <string>{}</string>\n", xml_escape(&exe.to_string_lossy()));
    for a in mode.args() {
        args.push_str(&format!("        <string>{a}</string>\n"));
    }
    let log = xml_escape(&log_path.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LAUNCH_AGENT_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
{args}    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <dict>
        <key>SuccessfulExit</key>
        <false/>
    </dict>
    <key>ThrottleInterval</key>
    <integer>10</integer>
    <key>StandardOutPath</key>
    <string>{log}</string>
    <key>StandardErrorPath</key>
    <string>{log}</string>
</dict>
</plist>
"#
    )
}
/// `ProgramArguments` string.
pub fn exe_from_plist(text: &str) -> Option<PathBuf> {
    let args = &text[text.find("<key>ProgramArguments</key>")?..];
    let start = args.find("<string>")? + "<string>".len();
    let end = start + args[start..].find("</string>")?;
    let s = args[start..end].replace("&quot;", "\"").replace("&gt;", ">").replace("&lt;", "<").replace("&amp;", "&");
    Some(PathBuf::from(s))
}

/// Only this app's entry belongs to us.
pub fn entry_path(home: &Path) -> PathBuf {
    home.join("Library/LaunchAgents").join(format!("{LAUNCH_AGENT_LABEL}.plist"))
}
/// Save the job for the next login. The running app already has the board.
pub fn enable(home: &Path, exe: &Path, mode: LaunchMode) -> io::Result<()> {
    let path = entry_path(home);
    let log = home.join("Library/Logs/mini-display.log");
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, launch_agent_plist(exe, mode, &log))
}
/// Removing the job must not terminate a running session.
pub fn disable(home: &Path, _mode: LaunchMode) -> io::Result<()> {
    match fs::remove_file(entry_path(home)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
/// Whether the next login should start this app.
pub fn is_enabled(home: &Path, _mode: LaunchMode) -> bool {
    entry_path(home).is_file()
}
/// Read the installed executable.
pub fn entry_exe(home: &Path, _mode: LaunchMode) -> Option<PathBuf> {
    exe_from_plist(&fs::read_to_string(entry_path(home)).ok()?)
}
/// Is the entry for a missing or different installation?
pub fn is_stale(home: &Path, mode: LaunchMode, want: &Path) -> bool {
    if !is_enabled(home, mode) {
        return false;
    }
    match entry_exe(home, mode) {
        // A copy on a disk image or in a temp folder won't be there later.
        Some(exe) => exe != want || !exe.exists() || crate::launch::unstable(&exe).is_some(),
        None => true,
    }
}

/// Update only the already enabled job for this bundle after a binary rename.
pub fn migrate_enabled(home: &Path, exe: &Path) -> io::Result<()> {
    let old = exe.with_file_name("clawdmeter");
    if entry_exe(home, LaunchMode::Tray).as_deref() == Some(old.as_path()) {
        enable(home, exe, LaunchMode::Tray)?;
    }
    Ok(())
}

/// Offer login by default on the first launch of the installed application.
/// The marker keeps an explicit opt-out through app upgrades.
pub fn first_run(home: &Path, root: &Path, exe: &Path) -> io::Result<()> {
    let marker = root.join(".login-reviewed");
    if marker.exists() {
        return Ok(());
    }
    if !entry_path(home).exists() {
        enable(home, exe, LaunchMode::Tray)?;
    }
    fs::create_dir_all(root)?;
    fs::write(marker, b"1")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_login_respects_opt_out_and_never_changes_another_job() {
        let home = std::env::temp_dir().join(format!("mini-login-{}", std::process::id()));
        let exe = home.join("a & b.app/Contents/MacOS/mini-display");
        let other = entry_path(&home).with_file_name("com.clawdmeter.app.plist");
        fs::create_dir_all(other.parent().unwrap()).unwrap();
        fs::write(&other, "fallback").unwrap();
        first_run(&home, &home, &exe).unwrap();
        assert_eq!(entry_exe(&home, LaunchMode::Tray), Some(exe.clone()));
        enable(&home, &exe.with_file_name("clawdmeter"), LaunchMode::Tray).unwrap();
        migrate_enabled(&home, &exe).unwrap();
        assert_eq!(entry_exe(&home, LaunchMode::Tray).as_deref(), Some(exe.as_path()));
        disable(&home, LaunchMode::Tray).unwrap();
        migrate_enabled(&home, &exe).unwrap();
        first_run(&home, &home, &exe).unwrap();
        assert!(!is_enabled(&home, LaunchMode::Tray));
        assert_eq!(fs::read_to_string(&other).unwrap(), "fallback");
        fs::remove_dir_all(home).unwrap();
    }
}
