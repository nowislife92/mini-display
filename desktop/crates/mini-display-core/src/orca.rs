//! Waiting Orca chats for board v2: `orca agent list --json` (every chat and
//! agent, with its state) and `orca repo list --json` (each project's name,
//! badge colour and icon), and the tracker that turns snapshots into
//! waiting *episodes*: when a chat started waiting, whether it was hidden,
//! whether it has already rung the ding.
//!
//! "blocked" and "waiting" both mean the chat needs the owner (Orca says
//! which one appears depends on the agent). A failed poll never clears or
//! renews anything: known chats only go when a successful snapshot no
//! longer lists them, or 90 s after the last successful one.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::usage::{run_cli, UsageError};

/// How long known chats outlive the last successful snapshot.
pub const STALE_AFTER_SECS: i64 = 90;
/// New waiting episodes this close together (or to a hook alert) share one ding.
pub const DING_WINDOW_SECS: i64 = 5;
/// A new Orca episode first seen this soon after a hook question rang is
/// that question: one Orca poll and its nudge's gap.
pub const HOOK_SHARE_SECS: i64 = 20;
/// The CLI's time limit per call.
pub const ORCA_TIMEOUT: Duration = Duration::from_secs(5);

/// The project and its Orca workspace, without duplicate folder names.
pub fn project_label(project: &str, workspace: &str) -> String {
    match (project.trim(), workspace.trim()) {
        ("", "") => "Orca".into(),
        ("", w) => w.into(),
        (p, w) if w.is_empty() || p == w => p.into(),
        (p, w) => format!("{p} / {w}"),
    }
}

/// One chat that needs the owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrcaChat {
    /// Orca's session id (stable across `/clear` for chats).
    pub session: String,
    /// The chat's title ("" when it has none yet).
    pub title: String,
    /// The project (the repo's display name; a folder's name otherwise).
    pub project: String,
    /// The workspace (worktree) name.
    pub workspace: String,
    /// claude, codex, copilot…
    pub agent: String,
    /// Short, non-sensitive action for Mac chat rows and notifications.
    pub activity: String,
    /// The repo id the worktree belongs to (joins the repo list).
    pub repo_id: String,
}

/// Orca's state alone does not identify a question. Keep only the
/// description, never the last message or any of its contents.
fn activity(agent: &str, blocked: bool, question: bool) -> String {
    let who = match agent.to_ascii_lowercase().as_str() {
        "claude" | "claude-code" => "Claude",
        "codex" => "Codex",
        "copilot" => "Copilot",
        _ => "Orca",
    };
    let action = if question {
        "asked a question"
    } else if blocked {
        "needs your input"
    } else {
        "is waiting"
    };
    format!("{who} {action}")
}

/// Every chat in `orca agent list --json` that is waiting or blocked.
pub fn parse_agents(json: &str) -> Result<Vec<OrcaChat>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("agent list: {e}"))?;
    if v.get("ok").and_then(Value::as_bool) == Some(false) {
        return Err("agent list: not ok".into());
    }
    let agents = v
        .pointer("/result/agents")
        .and_then(Value::as_array)
        .ok_or_else(|| "agent list: no result.agents".to_owned())?;
    let s = |a: &Value, k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    Ok(agents
        .iter()
        .filter(|a| matches!(a.get("state").and_then(Value::as_str), Some("waiting" | "blocked")))
        .filter_map(|a| {
            let session = s(a, "orcaSessionId");
            if session.is_empty() {
                return None;
            }
            let worktree = s(a, "worktreeId");
            let (repo_id, path) = worktree.split_once("::").unwrap_or(("", worktree.as_str()));
            let folder = Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let repo = s(a, "repo");
            let workspace = s(a, "workspace");
            // A folder context (`folder:<uuid>`, no repo) is known by its
            // workspace's name, never the id.
            let project = if !repo.is_empty() {
                repo
            } else if worktree.starts_with("folder:") && !workspace.is_empty() {
                workspace.clone()
            } else {
                folder
            };
            Some(OrcaChat {
                session,
                title: s(a, "title"),
                project,
                workspace,
                agent: s(a, "agent"),
                activity: activity(
                    &s(a, "agent"),
                    s(a, "state") == "blocked",
                    a.get("lastAssistantMessage").and_then(Value::as_str).is_some_and(|m| m.trim_end().ends_with('?')),
                ),
                repo_id: repo_id.to_owned(),
            })
        })
        .collect())
}

/// A project's look in Orca.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoBadge {
    /// Orca's repo id.
    pub id: String,
    /// Its display name.
    pub project: String,
    /// `#rrggbb`, when set.
    pub badge_color: Option<String>,
    /// The icon's source: an http(s) favicon URL or a `data:` image.
    pub icon: Option<String>,
}

/// Every repo in `orca repo list --json`.
pub fn parse_repos(json: &str) -> Result<Vec<RepoBadge>, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("repo list: {e}"))?;
    if v.get("ok").and_then(Value::as_bool) == Some(false) {
        return Err("repo list: not ok".into());
    }
    let repos =
        v.pointer("/result/repos").and_then(Value::as_array).ok_or_else(|| "repo list: no result.repos".to_owned())?;
    Ok(repos
        .iter()
        .filter_map(|r| {
            let id = r.get("id")?.as_str()?.to_owned();
            Some(RepoBadge {
                id,
                project: r.get("displayName").and_then(Value::as_str).unwrap_or("").to_owned(),
                badge_color: r
                    .get("badgeColor")
                    .and_then(Value::as_str)
                    .filter(|c| c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit()))
                    .map(str::to_ascii_lowercase),
                icon: r
                    .pointer("/repoIcon/src")
                    .and_then(Value::as_str)
                    .filter(|s| s.starts_with("http://") || s.starts_with("https://") || s.starts_with("data:image/"))
                    .map(str::to_owned),
            })
        })
        .collect())
}

/// A project's initials for its badge: the first letters of its first two
/// words ("Mini Display" → "MD", "Project_A" → "PA"), else its first two
/// letters; ASCII, upper case.
pub fn initials(project: &str) -> String {
    let words: Vec<&str> = project.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let mut out: String = match words.as_slice() {
        [] => String::new(),
        [one] => one.chars().take(2).collect(),
        [a, b, ..] => [a.chars().next(), b.chars().next()].into_iter().flatten().collect(),
    };
    out.make_ascii_uppercase();
    if out.is_empty() {
        "?".into()
    } else {
        out
    }
}

/// The Orca CLI: `ORCA_CLI_COMMAND`, else the app bundle's copy.
pub fn find_orca(home: &Path) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("ORCA_CLI_COMMAND").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    [
        PathBuf::from("/Applications/Orca.app/Contents/Resources/bin/orca"),
        home.join("Applications/Orca.app/Contents/Resources/bin/orca"),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

fn orca_command(orca: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(orca);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd
}

/// One `orca agent list --json` (blocking, at most [`ORCA_TIMEOUT`]).
pub fn poll_agents(orca: &Path) -> Snapshot {
    match run_cli(orca_command(orca, &["agent", "list", "--json"]), ORCA_TIMEOUT) {
        Ok(out) => parse_agents(&out).map_or(Snapshot::Failed, Snapshot::Ok),
        Err(_) => Snapshot::Failed,
    }
}

/// One `orca repo list --json` (blocking, at most [`ORCA_TIMEOUT`]).
pub fn poll_repos(orca: &Path) -> Result<Vec<RepoBadge>, String> {
    let out = run_cli(orca_command(orca, &["repo", "list", "--json"]), ORCA_TIMEOUT)
        .map_err(|e: UsageError| e.to_string())?;
    parse_repos(&out)
}

/// The home folder of the Claude account Orca launches new chats with, from
/// `orca account list --json` (`claude.activeAccountId` among
/// `claude.accounts`). `Ok(None)`: Orca names none.
pub fn parse_active_claude(json: &str) -> Result<Option<PathBuf>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let claude = &v["result"]["claude"];
    if claude.is_null() {
        return Err("no claude accounts in the answer".into());
    }
    let Some(active) = claude["activeAccountId"].as_str() else { return Ok(None) };
    let home = claude["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|a| a["id"].as_str() == Some(active))
        .and_then(|a| a["home"].as_str())
        .map(PathBuf::from);
    Ok(home)
}

/// One `orca account list --json` (blocking, at most [`ORCA_TIMEOUT`]).
pub fn poll_active_claude(orca: &Path) -> Result<Option<PathBuf>, String> {
    let out = run_cli(orca_command(orca, &["account", "list", "--json"]), ORCA_TIMEOUT)
        .map_err(|e: UsageError| e.to_string())?;
    parse_active_claude(&out)
}

/// One poll's result: what Orca listed (possibly nothing), or no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Snapshot {
    /// A successful answer: these chats wait (empty: none do).
    Ok(Vec<OrcaChat>),
    /// Orca didn't answer or the answer didn't parse.
    Failed,
}

/// A chat while it waits: one *episode*, from when it was first seen
/// waiting until a successful snapshot no longer lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    /// 8 hex digits of `sha256(session, since)`: the board's id for it.
    pub id: String,
    /// The chat as last listed.
    pub chat: OrcaChat,
    /// When it was first seen waiting (unix seconds).
    pub since: i64,
}

/// The episode id for a session that started waiting at `since`.
pub fn episode_id(session: &str, since: i64) -> String {
    let digest = Sha256::digest(format!("{session}\n{since}").as_bytes());
    digest.iter().take(4).map(|b| format!("{b:02x}")).collect()
}

/// Waiting chats over time.
#[derive(Debug, Default)]
pub struct WaitingTracker {
    /// Waiting as of the last successful snapshot.
    known: Vec<Waiting>,
    /// Known chats that went stale (no successful snapshot for a while):
    /// not shown, but their episodes resume if the next answer still lists
    /// them, so they neither ring again nor come back unhidden.
    parked: Vec<Waiting>,
    last_ok: Option<i64>,
    hidden: HashSet<String>,
    dinged: HashSet<String>,
    last_ding: Option<i64>,
    // Polling can reserve a Mac sound even when the board is silent.
    last_board_ding: Option<i64>,
    /// When a hook question last rang the board.
    last_hook_ding: Option<i64>,
    rev: u16,
    ever_ok: bool,
}

impl WaitingTracker {
    /// Take a poll's result.
    pub fn update(&mut self, snapshot: Snapshot, now: i64) {
        let Snapshot::Ok(chats) = snapshot else { return };
        self.ever_ok = true;
        self.last_ok = Some(now);
        let before: Vec<String> = self.visible().iter().map(|w| w.id.clone()).collect();
        let before_titles: Vec<(String, String)> =
            self.known.iter().map(|w| (w.id.clone(), w.chat.title.clone())).collect();
        let mut next: Vec<Waiting> = Vec::with_capacity(chats.len());
        for chat in chats {
            if next.iter().any(|w| w.chat.session == chat.session) {
                continue;
            }
            let prior = self
                .known
                .iter()
                .chain(self.parked.iter())
                .find(|w| w.chat.session == chat.session)
                .map(|w| (w.id.clone(), w.since));
            let (id, since) = prior.unwrap_or_else(|| (episode_id(&chat.session, now), now));
            next.push(Waiting { id, chat, since });
        }
        // Episodes no longer listed are over: forget whether they were
        // hidden or rang, so a new one for the same chat starts fresh.
        let live: HashSet<&str> = next.iter().map(|w| w.id.as_str()).collect();
        self.hidden.retain(|id| live.contains(id.as_str()));
        self.dinged.retain(|id| live.contains(id.as_str()));
        next.sort_by(|a, b| a.since.cmp(&b.since).then_with(|| a.chat.session.cmp(&b.chat.session)));
        self.known = next;
        self.parked.clear();
        let after: Vec<String> = self.visible().iter().map(|w| w.id.clone()).collect();
        let after_titles: Vec<(String, String)> =
            self.known.iter().map(|w| (w.id.clone(), w.chat.title.clone())).collect();
        if before != after || before_titles != after_titles {
            self.bump();
        }
    }

    /// Time passing with no answer: 90 s after the last successful
    /// snapshot, known chats stop showing.
    pub fn tick(&mut self, now: i64) {
        let stale = self.last_ok.is_some_and(|t| now - t > STALE_AFTER_SECS);
        if stale && !self.known.is_empty() {
            self.parked.append(&mut self.known);
            self.bump();
        }
    }

    /// The chats to show, oldest waiting first; hidden ones left out.
    pub fn visible(&self) -> Vec<&Waiting> {
        self.known.iter().filter(|w| !self.hidden.contains(&w.id)).collect()
    }

    /// Every waiting chat, hidden ones included (the app lists them all).
    pub fn all(&self) -> &[Waiting] {
        &self.known
    }

    /// When Orca last answered.
    pub fn last_ok(&self) -> Option<i64> {
        self.last_ok
    }

    /// Whether Orca has ever answered (no answer yet: nothing to say).
    pub fn ever_answered(&self) -> bool {
        self.ever_ok
    }

    /// The owner hid these episodes (on the board or in the app).
    pub fn hide(&mut self, ids: &[String]) {
        let mut changed = false;
        for id in ids {
            if self.known.iter().chain(self.parked.iter()).any(|w| &w.id == id) {
                changed |= self.hidden.insert(id.clone());
            }
        }
        if changed {
            self.bump();
        }
    }

    /// Whether a hook question should ring now: not when a ding rang inside
    /// the window. Asking changes nothing (a write that fails is asked again).
    pub fn hook_alert_may_ring(&self, now: i64) -> bool {
        !self.last_board_ding.is_some_and(|t| now - t < DING_WINDOW_SECS)
    }

    /// Only a delivered, audible chat can substitute for a board question.
    pub fn note_board_ding(&mut self, now: i64) {
        self.last_board_ding = Some(now);
    }

    /// A hook question's ding reached the board. An Orca episode first seen
    /// within [`HOOK_SHARE_SECS`] after it is the same question (Orca is
    /// polled every 15 s), and doesn't ring again.
    pub fn note_hook_ding(&mut self, now: i64) {
        self.last_ding = Some(now);
        self.last_hook_ding = Some(now);
        self.note_board_ding(now);
    }

    /// Whether a new waiting episode should ring now. Each episode rings at
    /// most once; several new ones (or one right after a hook alert) within
    /// [`DING_WINDOW_SECS`] ring once. `quiet`: none rings, and the ones
    /// seen now never will.
    pub fn take_ding(&mut self, now: i64, quiet: bool) -> bool {
        let fresh: Vec<String> =
            self.visible().iter().filter(|w| !self.dinged.contains(&w.id)).map(|w| w.id.clone()).collect();
        if fresh.is_empty() {
            return false;
        }
        // New since the hook's ding: the same question, already rung.
        let after_hook = self.last_hook_ding.is_some_and(|h| {
            self.visible()
                .iter()
                .filter(|w| fresh.contains(&w.id))
                .all(|w| w.since >= h && w.since - h <= HOOK_SHARE_SECS)
        });
        self.dinged.extend(fresh);
        if quiet || after_hook || self.last_ding.is_some_and(|t| now - t < DING_WINDOW_SECS) {
            return false;
        }
        self.last_ding = Some(now);
        true
    }

    /// Changes whenever what the board shows changes.
    pub fn revision(&self) -> u16 {
        self.rev
    }

    fn bump(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AGENTS: &str = include_str!("../tests/fixtures/orca-agent-list.json");
    const REPOS: &str = include_str!("../tests/fixtures/orca-repo-list.json");

    fn chat(session: &str, title: &str) -> OrcaChat {
        OrcaChat {
            session: session.into(),
            title: title.into(),
            project: "P".into(),
            workspace: "w".into(),
            agent: "claude".into(),
            activity: "Claude asked a question".into(),
            repo_id: "r".into(),
        }
    }

    #[test]
    fn parses_waiting_and_blocked_only() {
        let chats = parse_agents(AGENTS).unwrap();
        let titles: Vec<&str> = chats.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, ["Bugs & Testing", "Display", "", "Onboarding copy"]);
        assert_eq!(chats[0].project, "Project_A");
        assert_eq!(chats[0].workspace, "dev");
        assert_eq!(chats[0].repo_id, "repo-a");
        assert_eq!(chats[1].agent, "codex");
        assert_eq!(chats[2].project, "Notes", "no repo: the folder's name");
        assert_eq!(chats[3].project, "Product Manager", "a folder context: its workspace's name, not folder:<uuid>");
    }

    #[test]
    fn bad_json_is_an_error() {
        assert!(parse_agents("not json").is_err());
        assert!(parse_agents(r#"{"ok":false,"error":{}}"#).is_err());
        assert!(parse_agents(r#"{"ok":true,"result":{}}"#).is_err());
        assert_eq!(parse_agents(r#"{"ok":true,"result":{"agents":[]}}"#).unwrap(), vec![]);
    }

    #[test]
    fn repo_icon_and_badge() {
        let repos = parse_repos(REPOS).unwrap();
        assert_eq!(repos.len(), 3);
        assert_eq!(repos[0].project, "Project_A");
        assert_eq!(repos[0].badge_color.as_deref(), Some("#0055ff"));
        assert!(repos[0].icon.as_deref().unwrap().starts_with("https://"));
        assert!(repos[1].icon.as_deref().unwrap().starts_with("data:image/png"));
        assert_eq!(repos[2].icon, None);
        assert_eq!(repos[2].badge_color, None);
    }

    #[test]
    fn initials_cases() {
        assert_eq!(initials("Mini Display"), "MD");
        assert_eq!(initials("Project_A"), "PA");
        assert_eq!(initials("Side_Project_App"), "SP");
        assert_eq!(initials("notes"), "NO");
        assert_eq!(initials("x"), "X");
        assert_eq!(initials("—"), "?");
    }

    #[test]
    fn bad_json_keeps_last_known() {
        let mut t = WaitingTracker::default();
        t.update(Snapshot::Ok(vec![chat("a", "A")]), 100);
        let rev = t.revision();
        t.update(Snapshot::Failed, 110);
        t.tick(150);
        assert_eq!(t.visible().len(), 1);
        assert_eq!(t.revision(), rev);
    }

    #[test]
    fn failure_never_renews() {
        let mut t = WaitingTracker::default();
        t.update(Snapshot::Ok(vec![chat("a", "A")]), 100);
        t.update(Snapshot::Failed, 150);
        t.update(Snapshot::Failed, 180);
        t.tick(100 + STALE_AFTER_SECS);
        assert_eq!(t.visible().len(), 1, "90 s exactly: still shown");
        t.tick(100 + STALE_AFTER_SECS + 1);
        assert!(t.visible().is_empty(), "the timer alone clears them");
    }

    #[test]
    fn empty_clears_now() {
        let mut t = WaitingTracker::default();
        t.update(Snapshot::Ok(vec![chat("a", "A")]), 100);
        t.update(Snapshot::Ok(vec![]), 101);
        assert!(t.visible().is_empty());
    }

    #[test]
    fn orca_absent_means_no_chats() {
        let mut t = WaitingTracker::default();
        t.update(Snapshot::Failed, 100);
        t.tick(1000);
        assert!(t.visible().is_empty());
        assert!(!t.ever_answered());
        assert!(!t.take_ding(1000, false));
    }

    #[test]
    fn order_by_first_seen_stable() {
        let mut t = WaitingTracker::default();
        t.update(Snapshot::Ok(vec![chat("b", "B")]), 100);
        t.update(Snapshot::Ok(vec![chat("a", "A"), chat("b", "B")]), 110);
        let ids: Vec<&str> = t.visible().iter().map(|w| w.chat.session.as_str()).collect();
        assert_eq!(ids, ["b", "a"], "oldest waiting first");
        let id_b = t.visible()[0].id.clone();
        t.update(Snapshot::Ok(vec![chat("a", "A"), chat("b", "B2")]), 120);
        assert_eq!(t.visible()[0].id, id_b, "the same episode keeps its id");
        assert_eq!(t.visible()[0].since, 100);
        assert_eq!(t.visible()[0].chat.title, "B2");
    }

    #[test]
    fn hidden_rearms_only_after_leaving() {
        let mut t = WaitingTracker::default();
        t.update(Snapshot::Ok(vec![chat("a", "A")]), 100);
        let id = t.visible()[0].id.clone();
        t.hide(std::slice::from_ref(&id));
        assert!(t.visible().is_empty());
        t.update(Snapshot::Ok(vec![chat("a", "A")]), 115);
        assert!(t.visible().is_empty(), "still the same episode: stays hidden");
        t.update(Snapshot::Ok(vec![]), 130);
        t.update(Snapshot::Ok(vec![chat("a", "A")]), 145);
        assert_eq!(t.visible().len(), 1, "it left and asked again: shows");
        assert_ne!(t.visible()[0].id, id, "a new episode");
    }

    #[test]
    fn ding_once_per_episode_and_coalesced() {
        let mut t = WaitingTracker::default();
        t.update(Snapshot::Ok(vec![chat("a", "A")]), 100);
        assert!(t.take_ding(100, false));
        assert!(!t.take_ding(101, false), "once per episode");
        t.update(Snapshot::Ok(vec![chat("a", "A"), chat("b", "B")]), 103);
        assert!(!t.take_ding(103, false), "within 5 s of the last: shares it");
        t.update(Snapshot::Ok(vec![chat("a", "A"), chat("b", "B"), chat("c", "C")]), 120);
        assert!(t.take_ding(120, false));
    }

    #[test]
    fn the_active_claude_account_is_its_home() {
        let json = r#"{"ok":true,"result":{"claude":{"accounts":[
            {"id":"a1","email":"x","home":"/h/profiles/a1/home"},
            {"id":"b2","email":"y","home":"/h/profiles/b2/home"}],
            "activeAccountId":"b2"},"codex":{"accounts":[]}}}"#;
        assert_eq!(parse_active_claude(json).unwrap(), Some(PathBuf::from("/h/profiles/b2/home")));
        let none = json.replace(r#""activeAccountId":"b2""#, r#""activeAccountId":null"#);
        assert_eq!(parse_active_claude(&none).unwrap(), None);
        assert!(parse_active_claude(r#"{"ok":false}"#).is_err());
    }

    #[test]
    fn no_ding_when_quiet() {
        let mut t = WaitingTracker::default();
        t.update(Snapshot::Ok(vec![chat("a", "A")]), 100);
        assert!(!t.take_ding(100, true));
        assert!(!t.take_ding(200, false), "seen in the quiet: never rings");
    }

    #[test]
    fn hook_first_then_poll_one_ding() {
        let mut t = WaitingTracker::default();
        assert!(t.hook_alert_may_ring(100));
        t.note_hook_ding(100);
        t.update(Snapshot::Ok(vec![chat("a", "A")]), 102);
        assert!(!t.take_ding(102, false));
    }

    #[test]
    fn hook_then_a_late_poll_still_one_ding() {
        // Orca is polled every 15 s: its episode can show up after the window.
        let mut t = WaitingTracker::default();
        t.note_hook_ding(100);
        t.update(Snapshot::Ok(vec![chat("a", "A")]), 106);
        assert!(!t.take_ding(106, false), "the hook's question, seen late");
        t.update(Snapshot::Ok(vec![chat("a", "A"), chat("b", "B")]), 160);
        assert!(t.take_ding(160, false), "a later chat rings");
    }

    #[test]
    fn asking_whether_a_hook_rings_changes_nothing() {
        let t = WaitingTracker::default();
        assert!(t.hook_alert_may_ring(100));
        assert!(t.hook_alert_may_ring(100), "a failed write asks again: same answer");
    }

    #[test]
    fn poll_first_then_hook_one_ding() {
        let mut t = WaitingTracker::default();
        t.update(Snapshot::Ok(vec![chat("a", "A")]), 100);
        assert!(t.take_ding(100, false));
        assert!(t.hook_alert_may_ring(101), "a Mac-only ding or a failed write cannot mute a board alert");
        t.note_board_ding(102);
        assert!(!t.hook_alert_may_ring(103));
        assert!(t.hook_alert_may_ring(110), "a later question rings");
    }

    #[test]
    fn hidden_and_dinged_kept_through_outage() {
        let mut t = WaitingTracker::default();
        t.update(Snapshot::Ok(vec![chat("a", "A"), chat("b", "B")]), 100);
        assert!(t.take_ding(100, false));
        let a = t.visible()[0].id.clone();
        t.hide(std::slice::from_ref(&a));
        t.tick(100 + STALE_AFTER_SECS + 5); // stale: nothing shows
        assert!(t.visible().is_empty());
        t.update(Snapshot::Ok(vec![chat("a", "A"), chat("b", "B")]), 300);
        let ids: Vec<&str> = t.visible().iter().map(|w| w.chat.session.as_str()).collect();
        assert_eq!(ids, ["b"], "a stays hidden");
        assert!(!t.take_ding(300, false), "b already rang");
    }

    #[test]
    fn episode_survives_reconnect_no_second_ding() {
        // The tracker lives in the app, not the link: a reconnect changes nothing.
        let mut t = WaitingTracker::default();
        t.update(Snapshot::Ok(vec![chat("a", "A")]), 100);
        assert!(t.take_ding(100, false));
        t.update(Snapshot::Ok(vec![chat("a", "A")]), 200);
        assert!(!t.take_ding(200, false));
    }

    #[test]
    fn revision_bumps_on_change_only() {
        let mut t = WaitingTracker::default();
        let r0 = t.revision();
        t.update(Snapshot::Ok(vec![]), 100);
        assert_eq!(t.revision(), r0);
        t.update(Snapshot::Ok(vec![chat("a", "A")]), 110);
        let r1 = t.revision();
        assert_ne!(r1, r0);
        t.update(Snapshot::Ok(vec![chat("a", "A")]), 120);
        assert_eq!(t.revision(), r1, "same list");
        t.update(Snapshot::Ok(vec![chat("a", "A again")]), 130);
        assert_ne!(t.revision(), r1, "a new title");
    }

    #[test]
    fn episode_ids_are_eight_hex() {
        let id = episode_id("s", 1);
        assert_eq!(id.len(), 8);
        assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(id, episode_id("s", 2));
    }
}
