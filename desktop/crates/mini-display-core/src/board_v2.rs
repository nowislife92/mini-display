//! Board v2's writes (`docs/protocol.md` "Board v2"): waiting chats (`wc`),
//! Desk Status (`dk`), the night clock (`nc`), brightness levels (`br`) and
//! project icons (`ic`), each a write of its own, for a board whose INFO says
//! `"v2":1` on this connection. The engine schedules them beside the usage
//! payload and the account list (`Engine::next_outgoing`); this file holds
//! their state and their bytes.

use std::collections::{HashMap, HashSet, VecDeque};

use serde_json::{json, Value};

use crate::desk::{Desk, DeskView};
use crate::icon;
use crate::orca::{initials, RepoBadge, WaitingTracker};

/// The chats write's byte budget (the board's slot is 512; the app caps
/// writes at 500).
pub const WC_BUDGET: usize = 480;
/// Cards the board draws.
pub const WC_MAX: usize = 4;
/// A chats list goes out again this often while chats wait (the board drops
/// one it hasn't heard about for 90 s).
pub const WC_REFRESH_SECS: i64 = 30;
/// Field caps before the budget (the firmware's `CHAT_*_MAX`).
const PROJ_MAX: usize = 16;
const WS_MAX: usize = 12;
const TITLE_MAX: usize = 28;

/// One card's fields, as sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatEntry {
    /// The episode id (8 hex).
    pub id: String,
    /// Project.
    pub project: String,
    /// Workspace ("" when it is the project's name).
    pub workspace: String,
    /// Title.
    pub title: String,
    /// Icon key (6 hex) or "".
    pub icon: String,
    /// Initials.
    pub badge: String,
    /// Badge colour, 6 hex, or "".
    pub color: String,
}

fn ascii(s: &str, max: usize) -> String {
    s.chars().map(|c| if (' '..='~').contains(&c) { c } else { '?' }).take(max).collect()
}

fn serialized_len(s: &str) -> usize {
    serde_json::to_string(s).map_or(0, |j| j.len())
}

/// The chats write: `{"wc":{"r":…,"n":…,"d":…,"c":[[id,proj,ws,title,icon,badge,rgb],…]}}`,
/// cut to [`WC_BUDGET`] bytes by the shared rule (`docs/fixtures/README.md`):
/// while over, one character off the end of the longest serialized title
/// (the first on a tie), then workspaces, then projects. Ids, keys, the
/// count and the revision are never cut.
pub fn encode_wc(rev: u16, total: usize, ding: bool, entries: &[ChatEntry]) -> Vec<u8> {
    let mut rows: Vec<[String; 7]> = entries
        .iter()
        .take(WC_MAX)
        .map(|e| {
            [
                e.id.clone(),
                ascii(&e.project, PROJ_MAX),
                ascii(&e.workspace, WS_MAX),
                ascii(&e.title, TITLE_MAX),
                e.icon.clone(),
                ascii(&e.badge, 2),
                e.color.clone(),
            ]
        })
        .collect();
    let encode = |rows: &[[String; 7]]| -> String {
        // Built by hand: the field order is part of the shared fixture.
        let c: Vec<String> = rows
            .iter()
            .map(|r| {
                format!(
                    "[{}]",
                    r.iter().map(|f| serde_json::to_string(f).unwrap_or_default()).collect::<Vec<_>>().join(",")
                )
            })
            .collect();
        format!(r#"{{"wc":{{"r":{rev},"n":{},"d":{},"c":[{}]}}}}"#, total.min(255), u8::from(ding), c.join(","))
    };
    for field in [3usize, 2, 1] {
        loop {
            let len = encode(&rows).len();
            if len <= WC_BUDGET {
                break;
            }
            let lens: Vec<usize> = rows.iter().map(|r| serialized_len(&r[field])).collect();
            let Some((i, &m)) = lens.iter().enumerate().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(&a.0))) else { break };
            if m <= 2 {
                break;
            }
            rows[i][field].pop();
        }
    }
    encode(&rows).into_bytes()
}

/// The Desk Status write for what's shown.
pub fn encode_dk(view: DeskView, enabled: bool) -> Vec<u8> {
    let (word, p, f) = match (enabled, view) {
        (false, _) | (true, DeskView::Unknown) => ("", false, false),
        (true, DeskView::Known(d)) => (d.word(), false, false),
        (true, DeskView::Pending(d)) => (d.word(), true, false),
        (true, DeskView::Failed(d)) => (d.map_or("", Desk::word), false, true),
    };
    let mut v = json!({ "dk": word });
    if p {
        v["p"] = Value::from(1);
    }
    if f {
        v["f"] = Value::from(1);
    }
    serde_json::to_vec(&v).expect("dk serializes")
}

/// What the night clock needs from the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NightClock {
    /// Unix seconds now.
    pub epoch: i64,
    /// The host's UTC offset in minutes.
    pub utc_offset_min: i32,
    /// 12 or 24.
    pub hour_format: u8,
    /// `nc.s`.
    pub style: u8,
    /// `nc.q`.
    pub signals: bool,
    /// Daily local minutes. Equal endpoints disable quiet hours.
    pub quiet: [u16; 2],
}

/// The night clock write: on or off, always with its time, format and
/// signals, so one turned on by hand on the board has them.
pub fn encode_nc(on: bool, c: NightClock) -> Vec<u8> {
    let v = json!({ "nc": { "on": u8::from(on), "t": c.epoch, "z": c.utc_offset_min, "f": c.hour_format,
                             "s": c.style, "q": u8::from(c.signals), "hours": c.quiet } });
    serde_json::to_vec(&v).expect("nc serializes")
}

/// What an `nc` says, bar the time: a change of any of it is sent again.
type NcSent = (bool, i32, u8, u8, bool, [u16; 2]);

fn nc_sent(on: bool, c: &NightClock) -> NcSent {
    (on, c.utc_offset_min, c.hour_format, c.style, c.signals, c.quiet)
}

/// The brightness levels write.
pub fn encode_br(day: u8, night: u8) -> Vec<u8> {
    let top = crate::config::BRIGHT_STEPS - 1;
    serde_json::to_vec(&json!({ "br": { "d": day.min(top), "n": night.min(top) } })).expect("br serializes")
}

/// Which v2 write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum V2Kind {
    /// Waiting chats.
    Chats,
    /// Desk Status.
    Desk,
    /// Night clock.
    Night,
    /// Brightness levels.
    Bright,
    /// One icon chunk.
    Icon,
}

/// A v2 write to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct V2Write {
    /// What it is.
    pub kind: V2Kind,
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// For chats: the revision it carries; for icons: the key and chunk.
    tag: Tag,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tag {
    None,
    Chats { rev: u16, ding: bool, empty: bool },
    Night(NcSent),
    Bright(u8, u8, u8, Option<u8>),
    Icon { key: String, n: usize, of: usize },
}

/// An icon the app has made for a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardIcon {
    /// Its key.
    pub key: String,
    /// Its 3888 bytes.
    pub bytes: Vec<u8>,
    /// Encoded PNG of the same 36px thumbnail for the desktop views.
    pub thumbnail: String,
}

/// Board v2's side of the engine.
#[derive(Debug, Default)]
pub struct BoardV2 {
    /// This connection's board takes v2 writes.
    pub enabled: bool,
    /// Waiting chats.
    pub tracker: WaitingTracker,
    repos: Vec<RepoBadge>,
    icons: HashMap<String, BoardIcon>, // by repo id
    desk: DeskView,
    locked: bool,
    // What the board has (this connection).
    sent_wc: Option<(u16, bool)>, // revision, was empty
    sent_wc_at: i64,
    ding_pending: bool,
    sent_dk: Option<Vec<u8>>,
    sent_nc: Option<NcSent>,
    /// Bumped when what the chat entries show changes outside the tracker
    /// (a repo's name or colour, an icon made): the chats go again.
    meta_rev: u16,
    nc_resend: bool,
    saved_revision: u32,
    sent_br: Option<(u8, u8, u8, Option<u8>)>,
    icons_sent: HashSet<String>,
    icon_queue: VecDeque<(String, usize)>, // key, next chunk
    icons_wanted: VecDeque<String>,
}

/// The settings the v2 writes read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct V2Settings {
    /// Chats on the board.
    pub orca_chats: bool,
    /// Desk Status pill.
    pub desk_status: bool,
    /// The night clock while locked.
    pub night_clock: bool,
    /// Night style code.
    pub night_style: u8,
    /// Quiet signals.
    pub night_signals: bool,
    /// Brightness levels.
    pub brightness: (u8, u8, u8, Option<u8>),
    /// The ding is on (`alert_chime`).
    pub ding: bool,
}

impl BoardV2 {
    /// A new connection (or a new board): it has nothing yet.
    pub fn on_connected(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.sent_wc = None;
        self.sent_dk = None;
        self.sent_nc = None;
        self.nc_resend = false;
        self.sent_br = None;
        self.saved_revision = 0;
        self.icons_sent.clear();
        self.icon_queue.clear();
        self.icons_wanted.clear();
    }

    /// The repos Orca listed (names, colours, icon sources).
    pub fn set_repos(&mut self, repos: Vec<RepoBadge>) {
        if repos != self.repos {
            self.meta_rev = self.meta_rev.wrapping_add(1);
        }
        self.icons.retain(|id, _| {
            let old = self.repos.iter().find(|r| r.id == *id);
            repos.iter().any(|r| r.id == *id && old.is_some_and(|prev| prev.icon == r.icon))
        });
        self.repos = repos;
    }

    /// The current image source also identifies stale results of in-flight fetches.
    pub fn icon_source(&self, repo_id: &str) -> Option<&str> {
        self.repos.iter().find(|r| r.id == repo_id)?.icon.as_deref()
    }

    pub(crate) fn thumbnail(&self, repo_id: &str) -> Option<&str> {
        self.icons.get(repo_id).map(|i| i.thumbnail.as_str()).filter(|s| !s.is_empty())
    }

    /// A waiting project can appear after the last successful repository scan.
    pub fn missing_repo(&self) -> bool {
        self.tracker
            .visible()
            .into_iter()
            .any(|w| !w.chat.repo_id.is_empty() && !self.repos.iter().any(|r| r.id == w.chat.repo_id))
    }

    /// The repos whose icons the app should fetch: listed with a source and
    /// not made yet.
    pub fn icons_to_fetch(&self) -> Vec<(String, String)> {
        let wanted: HashSet<&str> = self.tracker.visible().into_iter().map(|w| w.chat.repo_id.as_str()).collect();
        self.repos
            .iter()
            .filter(|r| wanted.contains(r.id.as_str()) && !self.icons.contains_key(&r.id))
            .filter_map(|r| Some((r.id.clone(), r.icon.clone()?)))
            .collect()
    }

    /// The app made a project's icon (or couldn't: it stays on initials).
    pub fn set_icon(&mut self, repo_id: &str, bytes: Vec<u8>, thumbnail: String) {
        let key = icon::key(&bytes);
        if self.icons.get(repo_id).is_none_or(|i| i.key != key) {
            // The cards name the icon by its key: send them again with it.
            self.meta_rev = self.meta_rev.wrapping_add(1);
        }
        self.icons.insert(repo_id.to_owned(), BoardIcon { key, bytes, thumbnail });
    }

    /// The board asked for an icon it lacks (`{"need":key}`).
    pub fn icon_needed(&mut self, key: &str) {
        if self.icon_queue.iter().any(|(queued, _)| queued == key) {
            return;
        }
        self.icons_sent.remove(key);
        if !self.icons_wanted.iter().any(|k| k == key) {
            self.icons_wanted.push_back(key.to_owned());
        }
    }

    /// Desk Status as the app shows it.
    pub fn set_desk(&mut self, view: DeskView) {
        self.desk = view;
    }

    /// The computer locked (night clock on) or unlocked.
    pub fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    /// The computer woke, or the link came back: say the night clock again.
    pub fn resend_night(&mut self) {
        self.nc_resend = true;
    }

    /// Whether the computer is locked.
    pub fn locked(&self) -> bool {
        self.locked
    }

    /// Desk Status as last set.
    pub fn desk_view(&self) -> DeskView {
        self.desk
    }

    /// A new waiting episode should ding (asked after each Orca update).
    pub fn note_ding(&mut self, now: i64, quiet: bool, s: &V2Settings) -> bool {
        let quiet = quiet || (s.night_clock && self.locked) || !s.orca_chats;
        let fresh = self.tracker.take_ding(now, quiet);
        if fresh && s.ding {
            self.ding_pending = true;
        }
        // Nothing left to ring for (hidden, ended): no ding goes out.
        if self.tracker.visible().is_empty() {
            self.ding_pending = false;
        }
        fresh
    }

    /// A ding waiting for chats that are gone (expired, or chats turned off)
    /// is dropped: it never rings later for them.
    pub fn settle_ding(&mut self, s: &V2Settings) {
        if !s.orca_chats || self.tracker.visible().is_empty() {
            self.ding_pending = false;
        }
    }

    pub(crate) fn clear_icons(&mut self) {
        self.stop_icons();
        if !self.icons.is_empty() {
            self.icons.clear();
            self.meta_rev = self.meta_rev.wrapping_add(1);
        }
    }
    pub(crate) fn stop_icons(&mut self) {
        self.icons_wanted.clear();
        self.icon_queue.clear();
    }

    /// The owner hid these chats: if nothing is left, no ding is due.
    pub fn hide(&mut self, ids: &[String]) {
        self.tracker.hide(ids);
        if self.tracker.visible().is_empty() {
            self.ding_pending = false;
        }
    }

    fn entries(&self) -> Vec<ChatEntry> {
        self.tracker
            .visible()
            .iter()
            .take(WC_MAX)
            .map(|w| {
                let repo = self.repos.iter().find(|r| r.id == w.chat.repo_id);
                let project = repo.map_or(w.chat.project.as_str(), |r| r.project.as_str());
                let project = if project.is_empty() { w.chat.project.as_str() } else { project };
                ChatEntry {
                    id: w.id.clone(),
                    project: project.to_owned(),
                    workspace: if w.chat.workspace == project { String::new() } else { w.chat.workspace.clone() },
                    title: w.chat.title.clone(),
                    icon: self.icons.get(&w.chat.repo_id).map(|i| i.key.clone()).unwrap_or_default(),
                    badge: initials(project),
                    color: repo
                        .and_then(|r| r.badge_color.as_deref())
                        .map(|c| c.trim_start_matches('#').to_owned())
                        .unwrap_or_default(),
                }
            })
            .collect()
    }

    fn chats_write(&self, s: &V2Settings) -> V2Write {
        let entries = if s.orca_chats { self.entries() } else { Vec::new() };
        let total = if s.orca_chats { self.tracker.visible().len() } else { 0 };
        // With chats off the list is empty and stays one write: the tracker's
        // own changes don't count.
        let rev = if s.orca_chats { self.tracker.revision().wrapping_add(self.meta_rev) } else { 0 };
        // A ding only rings with something to show.
        let ding = self.ding_pending && !entries.is_empty();
        V2Write {
            kind: V2Kind::Chats,
            bytes: encode_wc(rev, total, ding, &entries),
            tag: Tag::Chats { rev, ding, empty: entries.is_empty() },
        }
    }

    fn night_on(&self, s: &V2Settings) -> bool {
        s.night_clock && self.locked
    }

    /// The urgent v2 write, if any: the night clock changing, the chats
    /// going away, Desk Status changing. These go before usage numbers.
    pub fn next_urgent(&self, s: &V2Settings, clock: NightClock) -> Option<V2Write> {
        if !self.enabled {
            return None;
        }
        let night = self.night_on(s);
        let sent = nc_sent(night, &clock);
        if self.sent_nc != Some(sent) || self.nc_resend {
            let bytes = encode_nc(night, clock);
            return Some(V2Write { kind: V2Kind::Night, bytes, tag: Tag::Night(sent) });
        }
        let w = self.chats_write(s);
        if let Tag::Chats { empty: true, .. } = w.tag {
            if matches!(self.sent_wc, Some((_, false))) {
                return Some(w);
            }
        }
        let dk = encode_dk(self.desk, s.desk_status);
        if self.sent_dk.as_ref() != Some(&dk) {
            return Some(V2Write { kind: V2Kind::Desk, bytes: dk, tag: Tag::None });
        }
        None
    }

    /// The chats, when they changed or are due their refresh.
    pub fn next_chats(&self, now: i64, s: &V2Settings) -> Option<V2Write> {
        if !self.enabled {
            return None;
        }
        let w = self.chats_write(s);
        let Tag::Chats { rev, empty, ding } = w.tag else { return None };
        let due = match self.sent_wc {
            None => true,
            Some((sent_rev, sent_empty)) => {
                sent_rev != rev
                    || sent_empty != empty
                    // A ding this write would carry (one with nothing to
                    // show carries none, so it doesn't make a write due).
                    || ding
                    // The refresh renews the board's 90 s only from a newer
                    // successful Orca answer, never a replay.
                    || (!empty
                        && now - self.sent_wc_at >= WC_REFRESH_SECS
                        && self.tracker.last_ok().is_some_and(|t| t > self.sent_wc_at))
            }
        };
        due.then_some(w)
    }

    /// Retried events can arrive on another transport. Never replay a
    /// previously saved edit over a later change in the Mac settings.
    pub fn new_brightness(&self, revision: u32) -> bool {
        self.saved_revision == 0 || revision == 0 || (revision.wrapping_sub(self.saved_revision) as i32) > 0
    }

    pub(crate) fn brightness_saved(&mut self, revision: u32) {
        if self.new_brightness(revision) {
            self.saved_revision = revision;
        }
        // Even an identical value needs a receipt after a lost write.
        self.sent_br = None;
    }

    /// Brightness levels, when they changed (or on a new connection).
    pub fn next_bright(&self, s: &V2Settings) -> Option<V2Write> {
        if !self.enabled || self.sent_br == Some(s.brightness) {
            return None;
        }
        let (d, n, mode, mac) = s.brightness;
        let bytes = if self.saved_revision != 0 {
            serde_json::to_vec(&json!({"br":{"d":d,"n":n,"mode":mode,"mac":mac,"ack":self.saved_revision}}))
                .expect("levels")
        } else if mode == 2 {
            encode_br(d, n)
        } else {
            serde_json::to_vec(&json!({"br":{"d":d,"n":n,"mode":mode,"mac":mac}})).expect("levels")
        };
        Some(V2Write { kind: V2Kind::Bright, bytes, tag: Tag::Bright(d, n, mode, mac) })
    }

    /// The next icon chunk: icons of chats on the board, each once a
    /// connection (or again when the board asks), and only when nothing
    /// else is due.
    pub fn next_icon(&mut self) -> Option<V2Write> {
        if !self.enabled {
            return None;
        }
        // C2 shows at most three rows. Stop an in-progress transfer when the
        // question is hidden, answered, or displaced by a new one.
        let shown: Vec<String> = self.entries().into_iter().take(3).map(|e| e.icon).filter(|k| !k.is_empty()).collect();
        self.icon_queue.retain(|(key, _)| shown.contains(key));
        self.icons_wanted.retain(|key| shown.contains(key));
        if self.icon_queue.is_empty() {
            let next = self
                .icons_wanted
                .iter()
                .find(|k| self.icons.values().any(|i| &i.key == *k))
                .cloned()
                .or_else(|| shown.into_iter().find(|k| !self.icons_sent.contains(k)));
            self.icons_wanted.retain(|k| Some(k) != next.as_ref());
            self.icon_queue.push_back((next?, 0));
        }
        let (key, n) = self.icon_queue.front()?.clone();
        let bytes = &self.icons.values().find(|i| i.key == key)?.bytes;
        let chunks = icon::chunks(&key, bytes);
        let of = chunks.len();
        let chunk = chunks.into_iter().nth(n)?;
        Some(V2Write { kind: V2Kind::Icon, bytes: chunk.into_bytes(), tag: Tag::Icon { key, n, of } })
    }

    /// `w` reached the board.
    pub fn mark_written(&mut self, now: i64, w: &V2Write) {
        match &w.tag {
            Tag::Chats { rev, empty, ding } => {
                if *ding {
                    self.tracker.note_board_ding(now);
                }
                self.sent_wc = Some((*rev, *empty));
                self.sent_wc_at = now;
                // Rung, or obsolete (nothing to show it for): done either way.
                self.ding_pending = false;
            }
            Tag::Night(sent) => {
                self.sent_nc = Some(*sent);
                self.nc_resend = false;
            }
            Tag::Bright(d, n, m, s) => self.sent_br = Some((*d, *n, *m, *s)),
            Tag::Icon { key, n, of } => {
                if n + 1 >= *of {
                    self.icon_queue.pop_front();
                    self.icons_sent.insert(key.clone());
                } else if let Some(front) = self.icon_queue.front_mut() {
                    front.1 = n + 1;
                }
            }
            Tag::None => {
                if w.kind == V2Kind::Desk {
                    self.sent_dk = Some(w.bytes.clone());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orca::{OrcaChat, Snapshot};

    const WORST: &str = include_str!("../../../../docs/fixtures/wc-worst.json");

    fn s() -> V2Settings {
        V2Settings {
            orca_chats: true,
            desk_status: true,
            night_clock: true,
            night_style: 0,
            night_signals: true,
            brightness: (2, 0, 2, None),
            ding: true,
        }
    }

    fn clock() -> NightClock {
        NightClock {
            epoch: 1_797_296_640,
            utc_offset_min: -300,
            hour_format: 12,
            style: 0,
            signals: true,
            quiet: [1320, 360],
        }
    }

    fn chat(session: &str, title: &str, repo: &str) -> OrcaChat {
        OrcaChat {
            session: session.into(),
            title: title.into(),
            project: "Folder".into(),
            workspace: "dev".into(),
            agent: "claude".into(),
            activity: "Claude asked a question".into(),
            repo_id: repo.into(),
        }
    }

    fn entry(id: &str, project: &str, ws: &str, title: &str, icon: &str, badge: &str, color: &str) -> ChatEntry {
        ChatEntry {
            id: id.into(),
            project: project.into(),
            workspace: ws.into(),
            title: title.into(),
            icon: icon.into(),
            badge: badge.into(),
            color: color.into(),
        }
    }

    #[test]
    fn wc_matches_shared_fixture() {
        let t = "\"\\".repeat(14);
        let entries = [
            entry("a1b2c3d4", "Project_Alpha_01", "workspace_01", &t, "3f9a1c", "PA", "0055ff"),
            entry("e5f6a7b8", "Project_Beta__02", "workspace_02", &t, "", "PB", "cc0000"),
            entry("c9d0e1f2", "Project_Gamma_03", "", "Long title with \"quotes\" ok", "7d2e4b", "PG", "ffc400"),
            entry("a3b4c5d6", "Project_Delta_04", "workspace_04", &t, "", "PD", "8a8a8a"),
        ];
        let out = encode_wc(65535, 255, true, &entries);
        assert_eq!(String::from_utf8(out).unwrap(), WORST.trim_end());
    }

    #[test]
    fn chats_write_budget_under_480() {
        let long = "\\\"".repeat(40);
        let entries: Vec<ChatEntry> =
            (0..6).map(|i| entry(&format!("{i:08x}"), &long, &long, &long, "abcdef", "ZZZ", "123456")).collect();
        let out = encode_wc(9, 6, false, &entries);
        assert!(out.len() <= WC_BUDGET, "{} bytes", out.len());
        let v: Value = serde_json::from_slice(&out).unwrap();
        let c = v["wc"]["c"].as_array().unwrap();
        assert_eq!(c.len(), 4);
        assert_eq!(v["wc"]["n"], 6);
        for (i, row) in c.iter().enumerate() {
            assert_eq!(row[0], format!("{i:08x}"), "ids survive");
            assert_eq!(row[4], "abcdef", "keys survive");
        }
    }

    #[test]
    fn non_ascii_becomes_one_question_mark() {
        let out = encode_wc(1, 1, false, &[entry("a1b2c3d4", "Café", "", "Ünïcode ✓", "", "CA", "")]);
        let v: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(v["wc"]["c"][0][1], "Caf?");
        assert_eq!(v["wc"]["c"][0][3], "?n?code ?");
    }

    #[test]
    fn dk_states() {
        assert_eq!(encode_dk(DeskView::Unknown, true), br#"{"dk":""}"#);
        assert_eq!(encode_dk(DeskView::Known(Desk::Phone), true), br#"{"dk":"phone"}"#);
        assert_eq!(encode_dk(DeskView::Pending(Desk::Away), true), br#"{"dk":"away","p":1}"#);
        assert_eq!(encode_dk(DeskView::Failed(Some(Desk::Here)), true), br#"{"dk":"here","f":1}"#);
        assert_eq!(encode_dk(DeskView::Known(Desk::Phone), false), br#"{"dk":""}"#);
    }

    #[test]
    fn nc_and_br_bytes() {
        let on = String::from_utf8(encode_nc(true, clock())).unwrap();
        let v: Value = serde_json::from_str(&on).unwrap();
        assert_eq!(v["nc"]["on"], 1);
        assert_eq!(v["nc"]["t"], 1_797_296_640i64);
        assert_eq!(v["nc"]["z"], -300);
        assert_eq!(v["nc"]["f"], 12);
        assert_eq!(v["nc"]["hours"], json!([1320, 360]));
        let off: Value = serde_json::from_slice(&encode_nc(false, clock())).unwrap();
        assert_eq!(
            (off["nc"]["on"].as_u64(), off["nc"]["t"].as_i64()),
            (Some(0), Some(1_797_296_640)),
            "off seeds the time"
        );
        assert_eq!(encode_br(3, 12), br#"{"br":{"d":3,"n":9}}"#);
    }

    #[test]
    fn brightness_receipt_requires_save_and_retries_on_duplicate() {
        let mut b = BoardV2::default();
        b.on_connected(true);
        assert!(!String::from_utf8(b.next_bright(&s()).unwrap().bytes).unwrap().contains("ack"));
        b.brightness_saved(31);
        assert!(!b.new_brightness(30));
        assert!(!b.new_brightness(31));
        assert!(b.new_brightness(32));
        let w = b.next_bright(&s()).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&w.bytes).unwrap()["br"]["ack"], 31);
        b.on_connected(true);
        assert!(b.new_brightness(31));
    }

    #[test]
    fn nothing_without_the_flag() {
        let mut b = BoardV2::default();
        b.on_connected(false);
        assert!(b.next_urgent(&s(), clock()).is_none());
        assert!(b.next_chats(0, &s()).is_none());
        assert!(b.next_bright(&s()).is_none());
        assert!(b.next_icon().is_none());
    }

    #[test]
    fn first_writes_on_connect() {
        let mut b = BoardV2::default();
        b.on_connected(true);
        let w = b.next_urgent(&s(), clock()).unwrap();
        assert_eq!(w.kind, V2Kind::Night, "the night clock's state first");
        assert_eq!(w.bytes, encode_nc(false, clock()));
        b.mark_written(0, &w);
        let w = b.next_urgent(&s(), clock()).unwrap();
        assert_eq!(w.kind, V2Kind::Desk);
        b.mark_written(0, &w);
        assert!(b.next_urgent(&s(), clock()).is_none());
        let w = b.next_chats(0, &s()).unwrap();
        b.mark_written(0, &w);
        assert!(b.next_chats(1000, &s()).is_none(), "an empty list isn't refreshed");
        let w = b.next_bright(&s()).unwrap();
        b.mark_written(0, &w);
        assert!(b.next_bright(&s()).is_none());
    }

    #[test]
    fn night_write_on_change_and_resend() {
        let mut b = BoardV2::default();
        b.on_connected(true);
        let w = b.next_urgent(&s(), clock()).unwrap();
        b.mark_written(0, &w);
        b.set_locked(true);
        let w = b.next_urgent(&s(), clock()).unwrap();
        assert_eq!(w.kind, V2Kind::Night);
        assert_eq!(serde_json::from_slice::<Value>(&w.bytes).unwrap()["nc"]["on"], 1);
        b.mark_written(0, &w);
        assert!(b.next_urgent(&s(), clock()).is_none_or(|w| w.kind != V2Kind::Night));
        b.resend_night();
        assert_eq!(b.next_urgent(&s(), clock()).unwrap().kind, V2Kind::Night, "resent on wake");
        let mut off = s();
        off.night_clock = false;
        let w = b.next_urgent(&off, clock()).unwrap();
        assert_eq!(w.bytes, encode_nc(false, clock()), "the setting off: no clock even when locked");
        b.mark_written(0, &w);
        // Locked with the clock on: a change of its signals goes out again.
        let w = b.next_urgent(&s(), clock()).unwrap();
        b.mark_written(0, &w);
        let quiet = NightClock { signals: false, ..clock() };
        assert_eq!(b.next_urgent(&s(), quiet).map(|w| w.kind), Some(V2Kind::Night), "signals changed while locked");
        let later = NightClock { epoch: clock().epoch + 60, ..clock() };
        assert!(b.next_urgent(&s(), later).is_none_or(|w| w.kind != V2Kind::Night), "the time alone isn't a change");
    }

    #[test]
    fn chats_cleared_sends_empty_urgently() {
        let mut b = BoardV2::default();
        b.on_connected(true);
        for _ in 0..2 {
            let w = b.next_urgent(&s(), clock()).unwrap();
            b.mark_written(0, &w);
        }
        b.tracker.update(Snapshot::Ok(vec![chat("a", "A", "r")]), 10);
        let w = b.next_chats(10, &s()).unwrap();
        b.mark_written(10, &w);
        b.tracker.update(Snapshot::Ok(vec![]), 20);
        let w = b.next_urgent(&s(), clock()).unwrap();
        assert_eq!(w.kind, V2Kind::Chats);
        let v: Value = serde_json::from_slice(&w.bytes).unwrap();
        assert_eq!(v["wc"]["c"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn wc_refreshed_every_30s_only_from_new_answers() {
        let mut b = BoardV2::default();
        b.on_connected(true);
        b.tracker.update(Snapshot::Ok(vec![chat("a", "A", "r")]), 10);
        let w = b.next_chats(10, &s()).unwrap();
        b.mark_written(10, &w);
        assert!(b.next_chats(39, &s()).is_none());
        assert!(b.next_chats(40, &s()).is_none(), "no newer answer: no replay");
        b.tracker.update(Snapshot::Ok(vec![chat("a", "A", "r")]), 35);
        assert!(b.next_chats(40, &s()).is_some(), "30 s later, from a newer answer");
        b.tracker.tick(35 + crate::orca::STALE_AFTER_SECS + 1);
        let w = b.next_urgent(&s(), clock()).unwrap();
        assert_eq!(w.kind, V2Kind::Night);
        b.mark_written(200, &w);
        let w = b.next_urgent(&s(), clock()).unwrap();
        assert_eq!(w.kind, V2Kind::Chats, "stale: the board is told they're gone");
    }

    #[test]
    fn ding_rides_the_next_chats_write_once() {
        let mut b = BoardV2::default();
        b.on_connected(true);
        b.tracker.update(Snapshot::Ok(vec![chat("a", "A", "r")]), 10);
        b.note_ding(10, false, &s());
        let w = b.next_chats(10, &s()).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&w.bytes).unwrap()["wc"]["d"], 1);
        b.mark_written(10, &w);
        b.tracker.update(Snapshot::Ok(vec![chat("a", "A", "r")]), 45);
        let w = b.next_chats(50, &s()).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&w.bytes).unwrap()["wc"]["d"], 0);
    }

    #[test]
    fn no_ding_while_locked_or_quiet() {
        let mut b = BoardV2::default();
        b.on_connected(true);
        b.set_locked(true);
        b.tracker.update(Snapshot::Ok(vec![chat("a", "A", "r")]), 10);
        b.note_ding(10, false, &s());
        let w = b.next_chats(10, &s()).unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&w.bytes).unwrap()["wc"]["d"], 0);
        let mut b = BoardV2::default();
        b.on_connected(true);
        b.tracker.update(Snapshot::Ok(vec![chat("a", "A", "r")]), 10);
        b.note_ding(10, true, &s());
        assert_eq!(serde_json::from_slice::<Value>(&b.next_chats(10, &s()).unwrap().bytes).unwrap()["wc"]["d"], 0);
    }

    #[test]
    fn entries_use_repo_names_colours_and_icons() {
        let mut b = BoardV2::default();
        b.on_connected(true);
        b.set_repos(vec![RepoBadge {
            id: "r".into(),
            project: "Mini Display".into(),
            badge_color: Some("#737373".into()),
            icon: Some("https://x/y.png".into()),
        }]);
        b.tracker.update(Snapshot::Ok(vec![chat("a", "Display", "r")]), 10);
        assert_eq!(b.icons_to_fetch(), vec![("r".to_owned(), "https://x/y.png".to_owned())]);
        let e = &b.entries()[0];
        assert_eq!(
            (e.project.as_str(), e.badge.as_str(), e.color.as_str(), e.icon.as_str()),
            ("Mini Display", "MD", "737373", "")
        );
        b.set_icon("r", vec![7; icon::ICON_BYTES], String::new());
        assert!(b.icons_to_fetch().is_empty());
        assert_eq!(b.entries()[0].icon.len(), 6);
    }

    #[test]
    fn changed_or_removed_project_art_cannot_stall_the_next_transfer() {
        let mut b = BoardV2::default();
        b.on_connected(true);
        let repo =
            |src: &str| RepoBadge { id: "r".into(), project: "P".into(), badge_color: None, icon: Some(src.into()) };
        b.set_repos(vec![repo("one")]);
        b.tracker.update(Snapshot::Ok(vec![chat("a", "A", "r")]), 10);
        b.set_icon("r", vec![7; icon::ICON_BYTES], String::new());
        let w = b.next_icon().unwrap();
        b.mark_written(10, &w);
        b.set_repos(vec![repo("two")]);
        assert_eq!(b.icons_to_fetch(), vec![("r".to_owned(), "two".to_owned())]);
        b.set_icon("r", vec![4; icon::ICON_BYTES], String::new());
        let chunk: Value = serde_json::from_slice(&b.next_icon().unwrap().bytes).unwrap();
        assert_eq!(chunk["n"], 0);
        assert_eq!(chunk["ic"], b.entries()[0].icon);
        b.set_repos(vec![]);
        assert!(b.entries()[0].icon.is_empty());
        assert!(b.next_icon().is_none());
    }

    #[test]
    fn hidden_icons_stop_and_in_flight_requests_are_coalesced() {
        let mut b = BoardV2::default();
        b.on_connected(true);
        b.tracker.update(Snapshot::Ok(vec![chat("a", "A", "r")]), 10);
        b.set_icon("r", vec![7; icon::ICON_BYTES], String::new());
        assert!(b.missing_repo());
        let entry = b.entries()[0].clone();
        let first = b.next_icon().unwrap();
        b.mark_written(10, &first);
        b.icon_needed(&entry.icon);
        assert!(b.icons_wanted.is_empty());
        b.hide(&[entry.id]);
        assert!(b.next_icon().is_none());
    }

    #[test]
    fn disabled_chat_transfer_must_restart_at_chunk_zero() {
        let mut b = BoardV2::default();
        b.on_connected(true);
        b.tracker.update(Snapshot::Ok(vec![chat("a", "A", "r")]), 10);
        b.set_icon("r", vec![7; icon::ICON_BYTES], String::new());
        let first = b.next_icon().unwrap();
        b.mark_written(10, &first);
        b.stop_icons();
        let next = b.next_icon().unwrap();
        assert_eq!(first.bytes, next.bytes);
    }

    #[test]
    fn icons_sent_once_per_connection() {
        let mut b = BoardV2::default();
        b.on_connected(true);
        b.set_repos(vec![RepoBadge { id: "r".into(), project: "P".into(), badge_color: None, icon: None }]);
        b.tracker.update(Snapshot::Ok(vec![chat("a", "A", "r")]), 10);
        b.set_icon("r", vec![7; icon::ICON_BYTES], String::new());
        let mut n = 0;
        while let Some(w) = b.next_icon() {
            assert_eq!(w.kind, V2Kind::Icon);
            assert!(w.bytes.len() <= 500);
            b.mark_written(0, &w);
            n += 1;
            assert!(n <= 15);
        }
        assert_eq!(n, 15);
        assert!(b.next_icon().is_none(), "once a connection");
    }

    #[test]
    fn icons_resent_after_reconnect_and_need() {
        let mut b = BoardV2::default();
        b.on_connected(true);
        b.set_repos(vec![RepoBadge { id: "r".into(), project: "P".into(), badge_color: None, icon: None }]);
        b.tracker.update(Snapshot::Ok(vec![chat("a", "A", "r")]), 10);
        b.set_icon("r", vec![7; icon::ICON_BYTES], String::new());
        while let Some(w) = b.next_icon() {
            b.mark_written(0, &w);
        }
        let key = b.entries()[0].icon.clone();
        b.icon_needed(&key);
        assert!(b.next_icon().is_some(), "the board asked for it");
        while let Some(w) = b.next_icon() {
            b.mark_written(0, &w);
        }
        b.on_connected(true);
        assert!(b.next_icon().is_some(), "a new connection: sent again");
    }
}
