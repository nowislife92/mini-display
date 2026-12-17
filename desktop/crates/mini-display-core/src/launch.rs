//! Stable paths for login and live updates.
use std::{
    io,
    path::{Path, PathBuf},
};
/// Why a launch path won't work later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unstable {
    /// On a mounted disk image (`/Volumes/…`): gone once it is ejected.
    DiskImage,
    /// macOS App Translocation: a downloaded app runs from a random,
    /// read-only copy that changes every launch.
    Translocated,
}

impl Unstable {
    /// Where the path is, for "Runs <path>, <where>."
    pub fn location(self) -> &'static str {
        match self {
            Unstable::DiskImage => "which is on a disk image",
            Unstable::Translocated => "a temporary copy macOS made",
        }
    }

    /// Where it runs from, for "Mini Display is running from <noun>."
    pub fn location_noun(self) -> &'static str {
        match self {
            Unstable::DiskImage => "its disk image",
            Unstable::Translocated => "a temporary copy macOS made",
        }
    }

    /// What to do about it.
    pub fn advice(self) -> &'static str {
        match self {
            Unstable::DiskImage | Unstable::Translocated => {
                "Move Mini Display to Applications first, then open it from there."
            }
        }
    }
}

/// [`unstable`] with the environment injected: `macos` turns on the disk
/// image and translocation checks, `temp_dirs` lists the temporary folders
/// (compared without case when `ignore_case`).
pub fn unstable(path: &Path) -> Option<Unstable> {
    let check = |p: &Path| {
        if p.components().any(|n| n.as_os_str() == "AppTranslocation") {
            Some(Unstable::Translocated)
        } else if p.starts_with("/Volumes") {
            Some(Unstable::DiskImage)
        } else {
            None
        }
    };
    check(path).or_else(|| std::fs::canonicalize(path).ok().and_then(|p| check(&p)))
}
/// The installed binary that owns this window.
pub fn stable_launch_path() -> io::Result<PathBuf> {
    std::env::current_exe()
}
/// Live updates point directly at the app.
pub fn hook_binary(_: &Path, _: &str) -> io::Result<PathBuf> {
    stable_launch_path()
}
