//! Atomic delivery outbox. Reaching a threshold and handing its banner to
//! Notification Center are separate events. Neither waits for the board.
use mini_display_core::{attention::ALERT_TTL, warnings::Warnings, Engine};
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSData, NSString};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::{collections::VecDeque, path::PathBuf, time::SystemTime};
use tokio::task::JoinHandle;

unsafe extern "C" {
    fn md_notifications_start();
    fn md_sync_chats(ids: *const NSArray<NSString>);
    fn md_chat_active(id: *const NSString) -> bool;
    fn md_attach_project(content: *const AnyObject, png: *const NSData) -> *mut AnyObject;
    fn md_release_project(url: *mut AnyObject);
}

fn bundled() -> bool {
    std::env::current_exe()
        .is_ok_and(|p| p.ancestors().nth(3).is_some_and(|a| a.extension().is_some_and(|x| x == "app")))
}

pub(crate) fn install_delegate() {
    if bundled() {
        // SAFETY: the tray calls this once from AppKit's main thread.
        unsafe { md_notifications_start() }
    }
}

fn sync_chats(visible: &HashSet<String>) {
    if !bundled() {
        return;
    }
    objc2::rc::autoreleasepool(|_| {
        let ids = visible.iter().map(|e| NSString::from_str(&format!("chat-{e}"))).collect::<Vec<_>>();
        // SAFETY: the bridge copies the identifier set before returning.
        unsafe { md_sync_chats(&*NSArray::from_retained_slice(&ids)) };
    });
}

#[derive(Debug, PartialEq, Clone, Serialize, Deserialize)]
struct Banner {
    #[serde(default)]
    folder: Option<PathBuf>,
    #[serde(default)]
    back: bool,
    #[serde(default)]
    episode: Option<String>,
    at: i64,
    id: String,
    title: String,
    #[serde(default)]
    subtitle: String,
    #[serde(default)]
    thread: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    body: String,
}
impl Banner {
    fn chat(c: mini_display_core::engine::ChatRow, now: i64) -> Self {
        let minutes = (now - c.since).max(0) / 60;
        let wait = if minutes == 0 { "less than a minute".into() } else { format!("{minutes} min") };
        Self {
            folder: None,
            back: false,
            id: format!("chat-{}", c.episode),
            episode: Some(c.episode),
            at: now,
            title: mini_display_core::orca::project_label(&c.project, &c.workspace),
            subtitle: if c.title.is_empty() { "Waiting for you".into() } else { c.title },
            thread: c.project,
            icon: c.icon_png,
            body: format!("{} · waiting {wait}", c.activity),
        }
    }
}
type Pending = VecDeque<Banner>;
pub(crate) struct Delivery {
    file: PathBuf,
    saved: Vec<u8>,
    queue: Pending,
    task: Option<JoinHandle<(String, bool)>>,
    seen: HashSet<String>,
    active: Option<HashSet<String>>,
    after: i64,
    question: Option<Question>,
}
struct Question {
    session: String,
    raised: SystemTime,
}
/// Goes up when the current question ends.
static QUESTIONS: AtomicU64 = AtomicU64::new(0);
impl Delivery {
    pub(crate) fn load(file: PathBuf, engine: &mut Engine) -> Self {
        let saved = std::fs::read(&file).unwrap_or_default();
        let (warnings, queue) = serde_json::from_slice::<(Warnings, Pending)>(&saved)
            .unwrap_or_else(|_| (serde_json::from_slice(&saved).unwrap_or_default(), Pending::new()));
        engine.warnings = warnings;
        Self { file, saved, queue, task: None, seen: Default::default(), active: None, after: 0, question: None }
    }
    /// A chat asks. A newer question takes the place of the one before.
    pub(crate) fn ask(&mut self, session: String, raised: SystemTime, body: &str, now: i64) {
        self.withdraw_question();
        self.question = Some(Question { session, raised });
        self.direct("question", "An agent needs you", body, now);
        if let Some(b) = self.queue.back_mut() {
            b.id = format!("question-{now}-{}", QUESTIONS.load(Ordering::Acquire));
        }
    }
    /// `clears`: the chats that went on, and when.
    pub(crate) fn answered(&mut self, clears: &HashMap<String, SystemTime>) {
        let done = |q: &Question| !q.session.is_empty() && clears.get(&q.session).is_some_and(|t| *t > q.raised);
        if self.question.as_ref().is_some_and(done) {
            self.withdraw_question();
        }
    }
    pub(crate) fn dismissed(&mut self, session: &str, raised: SystemTime) {
        if self.question.as_ref().is_some_and(|q| q.session == session && q.raised == raised) {
            self.withdraw_question();
        }
    }
    /// Answered, dismissed, replaced or run out: a banner that still waits,
    /// even behind the permission dialog, would be old news. The link to the
    /// board has no say in this.
    fn withdraw_question(&mut self) {
        QUESTIONS.fetch_add(1, Ordering::AcqRel);
        self.question = None;
        self.queue.retain(|b| !b.id.starts_with("question-"));
    }
    pub(crate) fn direct(&mut self, kind: &str, title: &str, body: &str, now: i64) {
        let id = format!("{kind}-{now}");
        if !self.queue.iter().any(|b| b.id == id) {
            self.queue.push_back(Banner {
                folder: None,
                back: false,
                episode: None,
                at: now,
                id,
                subtitle: String::new(),
                thread: kind.into(),
                icon: None,
                title: title.into(),
                body: body.into(),
            });
        }
    }
    fn checkpoint(&mut self, warnings: &Warnings) -> std::io::Result<()> {
        let bytes = serde_json::to_vec(&(warnings, &self.queue))?;
        if bytes != self.saved {
            let temp = self.file.with_extension("tmp");
            std::fs::write(&temp, &bytes)?;
            std::fs::rename(temp, &self.file)?;
            self.saved = bytes;
        }
        Ok(())
    }
    fn settle(&mut self, result: Option<(String, bool)>, now: i64) {
        match result {
            Some((id, true)) => self.queue.retain(|b| b.id != id),
            _ => self.after = now + 60,
        }
    }
    pub(crate) async fn tick(&mut self, engine: &mut Engine, now: i64) {
        let mut completed_chat = false;
        if let Some(job) = self.task.take_if(|j| j.is_finished()) {
            let result = job.await.ok();
            completed_chat = result.as_ref().is_some_and(|(id, _)| id.starts_with("chat-"));
            self.settle(result, now);
        }
        while let Some(e) = engine.notices.pop_front() {
            if let Some((title, subtitle, body)) = engine.notification(&e) {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                e.folder.hash(&mut h);
                let id = format!("{}-{}-{}-{:?}", h.finish(), e.lane, e.at, e.notice);
                let id = if e.notice == mini_display_core::warnings::Notice::Threshold(100) {
                    format!("limit-{id}")
                } else {
                    id
                };
                self.queue.push_back(Banner {
                    thread: format!("account-{}", h.finish()),
                    subtitle,
                    icon: None,
                    folder: Some(e.folder),
                    back: e.notice == mini_display_core::warnings::Notice::Back,
                    episode: None,
                    at: e.at,
                    id,
                    title,
                    body,
                });
            }
        }
        let ran_out = |q: &Question| q.raised.elapsed().is_ok_and(|t| t >= ALERT_TTL);
        if self.question.as_ref().is_some_and(ran_out)
            || self.question.is_none() && self.queue.iter().any(|b| b.id.starts_with("question-"))
        {
            self.withdraw_question();
        }
        let cfg = engine.settings();
        let chats = engine.waiting_episodes();
        let visible: HashSet<_> = chats.iter().filter(|c| !c.hidden).map(|c| c.episode.clone()).collect();
        let active = if cfg.notify_chats { visible.clone() } else { HashSet::new() };
        if (completed_chat || self.active.as_ref() != Some(&active))
            && (!cfg.notify_chats || engine.v2().tracker.ever_answered() || self.active.is_some())
        {
            sync_chats(&active);
            self.active = Some(active);
        }
        self.queue.retain(|b| {
            now.abs_diff(b.at) < 1800
                && match (&b.folder, &b.episode) {
                    (Some(folder), _) if b.id.starts_with("limit-") => {
                        cfg.notify_limit && !cfg.warnings_off.contains(folder)
                    }
                    (Some(folder), _) => cfg.banner_enabled(folder, b.back),
                    (_, Some(id)) => cfg.notify_chats && visible.contains(id),
                    _ => {
                        (cfg.copilot
                            && !cfg.copilot_muted
                            && match b.thread.as_str() {
                                "copilot-limit" => cfg.notify_limit,
                                "copilot-back" => cfg.notify_back,
                                "copilot-forecast" => cfg.notify_running_out,
                                _ => false,
                            })
                            || (b.id.starts_with("weather-") && cfg.notify_weather && cfg.weather_enabled)
                            || (b.id.starts_with("question-") && cfg.notify_questions)
                    }
                }
        });
        for chat in chats {
            if cfg.notify_chats
                && !chat.hidden
                && !self.seen.contains(&chat.episode)
                && !self.queue.iter().any(|b| b.episode.as_ref() == Some(&chat.episode))
            {
                self.queue.push_back(Banner::chat(chat, now));
            }
        }
        // A failed poll parks episode IDs. Expiry must not turn the
        // first successful poll after an outage into a duplicate banner.
        if !cfg.notify_chats {
            self.seen.clear();
        } else if engine.v2().tracker.last_ok().is_some() {
            self.seen = visible;
        }
        while self.queue.len() > 64 {
            self.queue.pop_front();
        }
        if self.checkpoint(&engine.warnings).is_err() || self.task.is_some() || now < self.after {
            return;
        }
        // The icon fetch runs independently of the Orca snapshot. Allow up
        // to two seconds for a thumbnail, then deliver without one.
        if let Some(b) = self.queue.front_mut() {
            if let Some(episode) = &b.episode {
                if b.icon.is_none() && cfg.project_icons {
                    b.icon =
                        engine.waiting_episodes().into_iter().find(|c| &c.episode == episode).and_then(|c| c.icon_png);
                    if b.icon.is_none() && now - b.at < 2 {
                        return;
                    }
                }
            }
        }
        if let Some(b) = self.queue.front().cloned() {
            let question = b.id.starts_with("question-").then(|| QUESTIONS.load(Ordering::Acquire));
            self.task = Some(tokio::task::spawn_blocking(move || {
                let ok = notify(&b, question);
                (b.id, ok)
            }));
        }
    }
}

fn notify(b: &Banner, question: Option<u64>) -> bool {
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_foundation::{NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest, UNUserNotificationCenter,
    };
    use std::{sync::mpsc, time::Duration};
    // UserNotifications requires a real application bundle. A standalone
    // daemon or development executable must never construct this singleton.
    if !bundled() {
        return true;
    }
    objc2::rc::autoreleasepool(|_| {
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let (tx, rx) = mpsc::channel();
        let answer = RcBlock::new(move |allowed: Bool, err: *mut NSError| {
            let _ = tx.send((allowed.as_bool(), err.is_null()));
        });
        center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert, &answer);
        match rx.recv_timeout(Duration::from_secs(90)) {
            Ok((true, true)) => {}
            Ok((false, true)) => return true, // Respect a deliberate refusal.
            _ => return false,
        }
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&b.title));
        content.setSubtitle(&NSString::from_str(&b.subtitle));
        content.setThreadIdentifier(&NSString::from_str(&b.thread));
        content.setBody(&NSString::from_str(&b.body));
        // Authorization may have been open when the user hid or answered.
        if b.episode.is_some() && !unsafe { md_chat_active(&*NSString::from_str(&b.id)) } {
            return true;
        }
        if question.is_some_and(|q| q != QUESTIONS.load(Ordering::Acquire)) {
            return true;
        }
        let mut file = std::ptr::null_mut();
        if let Some(png) = b.icon.as_deref().and_then(mini_display_core::icon::b64_decode) {
            // SAFETY: the URL is retained across asynchronous submission.
            file =
                unsafe { md_attach_project(objc2::rc::Retained::as_ptr(&content).cast(), &*NSData::with_bytes(&png)) };
        }
        let req =
            UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(&b.id), &content, None);
        let (tx, rx) = mpsc::channel();
        let sent = RcBlock::new(move |err: *mut NSError| {
            let _ = tx.send(err.is_null());
        });
        center.addNotificationRequest_withCompletionHandler(&req, Some(&sent));
        let result = rx.recv_timeout(Duration::from_secs(15)).unwrap_or(false);
        // SAFETY: consumes the retained URL, or nil if there was no image.
        unsafe { md_release_project(file) };
        result
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_first_banners_group_across_workspaces() {
        let chat = |w: &str| mini_display_core::engine::ChatRow {
            agent: "claude".into(),
            icon_png: Some("png".into()),
            episode: "1".into(),
            project: "Mini Display".into(),
            workspace: w.into(),
            activity: "Claude asked a question".into(),
            title: "Layout".into(),
            since: 30,
            hidden: false,
        };
        let a = Banner::chat(chat("main"), 90);
        assert_eq!(a.title, "Mini Display / main");
        assert_eq!(a.subtitle, "Layout");
        assert_eq!(a.body, "Claude asked a question · waiting 1 min");
        assert_eq!(a.icon.as_deref(), Some("png"));
        assert_eq!(a.thread, Banner::chat(chat("dev"), 90).thread);
    }
    #[tokio::test]
    async fn hide_and_answer_retract_only_the_matching_episodes() {
        use mini_display_core::orca::{parse_agents, Snapshot};
        let path = std::env::temp_dir().join(format!("mini-chat-receipts-{}", std::process::id()));
        let mut cfg = mini_display_core::Settings::from_config(
            &Default::default(),
            &mini_display_core::Paths::under(&path),
            None,
        );
        cfg.notify_chats = true;
        cfg.orca_chats = true;
        cfg.notify_questions = true;
        let mut e = Engine::new(cfg);
        let mut d = Delivery::load(path.clone(), &mut e);
        d.after = 1000;
        let agents = serde_json::json!({"result":{"agents":[
            {"repo":"A","workspace":"main","orcaSessionId":"1","state":"waiting","agent":"claude","lastAssistantMessage":"Proceed?"},
            {"repo":"A","workspace":"dev","orcaSessionId":"2","state":"blocked","agent":"codex"}
        ]}});
        e.on_orca(Snapshot::Ok(parse_agents(&agents.to_string()).unwrap()), 1, 0);
        d.tick(&mut e, 1).await;
        assert_eq!(d.active.as_ref().unwrap().len(), 2);
        assert_eq!(d.queue.front().unwrap().body, "Claude asked a question · waiting less than a minute");
        let id = d.queue.front().unwrap().episode.clone().unwrap();
        e.hide_chats(std::slice::from_ref(&id));
        d.tick(&mut e, 2).await;
        assert_eq!(d.queue.len(), 1);
        assert!(!d.active.as_ref().unwrap().contains(&id));
        assert_eq!(d.queue[0].thread, "A");
        e.on_orca(Snapshot::Ok(vec![]), 3, 0);
        d.tick(&mut e, 3).await;
        assert!(d.queue.is_empty() && d.active.as_ref().unwrap().is_empty());
        // A question answered before its banner went out, whether it still
        // waits here or behind the permission dialog.
        let t = SystemTime::now();
        d.ask("a".into(), t, "Question for you", 4);
        let shown = QUESTIONS.load(Ordering::Acquire);
        // Another route to the board changes nothing for the Mac.
        e.on_connected();
        d.tick(&mut e, 4).await;
        assert_eq!((d.queue.len(), QUESTIONS.load(Ordering::Acquire)), (1, shown));
        // A second chat asks in the same second: only its own banner is left.
        let first = d.queue[0].id.clone();
        d.ask("b".into(), t, "Question for you", 4);
        assert_eq!(d.queue.len(), 1);
        assert!(d.queue[0].id != first && QUESTIONS.load(Ordering::Acquire) != shown);
        let later = t + std::time::Duration::from_secs(1);
        d.answered(&HashMap::from([("a".into(), later)]));
        d.dismissed("a", t);
        assert_eq!(d.queue.len(), 1, "someone else's answer");
        d.answered(&HashMap::from([("b".into(), later)]));
        assert!(d.queue.is_empty());
        d.ask("c".into(), t - ALERT_TTL, "Question for you", 5);
        d.tick(&mut e, 5).await;
        assert!(d.queue.is_empty(), "ran out");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn failures_survive_restart_and_settle_only_after_ack() {
        let path = std::env::temp_dir().join(format!("mini-receipts-{}", std::process::id()));
        let mut e = Engine::new(mini_display_core::Settings::from_config(
            &Default::default(),
            &mini_display_core::Paths::under(&path),
            None,
        ));
        let mut d = Delivery::load(path.clone(), &mut e);
        let item = Banner {
            folder: None,
            back: false,
            episode: None,
            at: 2,
            id: "id".into(),
            subtitle: String::new(),
            thread: String::new(),
            icon: None,
            title: "account".into(),
            body: "back".into(),
        };
        d.queue = VecDeque::from([item.clone()]);
        d.settle(Some(("id".into(), false)), 3);
        assert_eq!(d.after, 63);
        d.checkpoint(&e.warnings).unwrap();
        let mut d = Delivery::load(path.clone(), &mut e);
        assert_eq!(d.queue.front(), Some(&item));
        d.settle(Some(("id".into(), true)), 64);
        d.checkpoint(&e.warnings).unwrap();
        assert!(Delivery::load(path.clone(), &mut e).queue.is_empty());
        std::fs::remove_file(path).unwrap();
    }
}
