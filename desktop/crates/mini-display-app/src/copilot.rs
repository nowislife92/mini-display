//! GitHub CLI is the only authentication boundary. Only the fields consumed
//! below are projected by gh. Never echo command output or an error body.
use crate::{
    ipc::{AccountError, AccountRowSnap, StatusSnapshot},
    notifications::Delivery,
};
use mini_display_core::{
    copilot::{Reading, ID},
    runs_out::{self, RunsOut},
    usage::Provider,
    warnings::Notice,
    Engine, Settings,
};
use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::task::JoinHandle;

const INTERVAL: i64 = 300;
const FILTER: &str = r#"{copilot_plan,access_type_sku,quota_reset_date_utc,quota_snapshots:(.quota_snapshots | map_values(if .unlimited == true then {unlimited} else {unlimited,percent_remaining,entitlement,remaining,credits_used} end))}"#;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failure {
    Missing,
    SignedOut,
    Timeout,
    Limited,
    Unreadable,
}
impl Failure {
    pub fn message(self) -> &'static str {
        match self {
            Self::Missing => "Install the GitHub CLI to add Copilot.",
            Self::SignedOut => "Sign in with gh auth login, then try again.",
            Self::Timeout => "GitHub took too long to respond.",
            Self::Limited => "GitHub asked us to wait. We’ll try again later.",
            Self::Unreadable => "Can’t read usage",
        }
    }
    fn from_stderr(bytes: &[u8]) -> Self {
        let has = |needle: &[u8]| bytes.windows(needle.len()).any(|s| s.eq_ignore_ascii_case(needle));
        if has(b"HTTP 429") || has(b"rate limit") {
            Self::Limited
        } else if has(b"gh auth login") || has(b"HTTP 401") || has(b"not logged in") || has(b"bad credentials") {
            Self::SignedOut
        } else {
            Self::Unreadable
        }
    }
}
fn find_gh() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    [PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")]
        .into_iter()
        .chain(std::env::split_paths(&path))
        .filter(|p| p.is_absolute())
        .map(|p| p.join("gh"))
        .find(|p| p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}
async fn request(program: Option<&Path>, limit: Duration) -> Result<Reading, Failure> {
    let mut cmd = tokio::process::Command::new(program.ok_or(Failure::Missing)?);
    cmd.args(["api", "/copilot_internal/user", "--hostname", "github.com", "--jq", FILTER])
        .env_remove("GH_DEBUG")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    let out =
        tokio::time::timeout(limit, cmd.output()).await.map_err(|_| Failure::Timeout)?.map_err(|_| Failure::Missing)?;
    if !out.status.success() {
        return Err(Failure::from_stderr(&out.stderr));
    }
    Reading::parse(&out.stdout, mini_display_core::unix_now()).ok_or(Failure::Unreadable)
}
async fn fetch() -> Result<Reading, Failure> {
    request(find_gh().as_deref(), Duration::from_secs(10)).await
}
/// Only called from the Add account sheet's background worker.
pub(crate) fn check() -> Result<(), Failure> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Failure::Unreadable)?
        .block_on(fetch())
        .map(|_| ())
}

#[derive(Default, Debug, Clone)]
pub(crate) struct Snapshot {
    last: Option<(Reading, i64)>,
    error: Option<Failure>,
    pending: bool,
}

impl Snapshot {
    pub(crate) fn add_to(&self, s: &mut StatusSnapshot, cfg: &Settings, now: i64, previous: Option<&StatusSnapshot>) {
        if !cfg.copilot {
            return;
        }
        s.polling |= self.pending;
        let mut row = AccountRowSnap {
            folder: ID.into(),
            label: cfg.copilot_title().into(),
            provider: Provider::Copilot,
            ..Default::default()
        };
        if let Some((r, at)) = &self.last {
            row.read_at = Some(*at);
            row.stale = self.error.is_some();
            row.copilot = Some(r.clone());
            if let Some(m) = &r.monthly {
                row.pct = Some(m.pct);
                row.resets_at = Some(m.reset);
                if let Some(period) = m.duration() {
                    let metrics = runs_out::metrics(m.pct, Some(m.reset), now, period);
                    row.expected = metrics.expected;
                    row.runs_out = metrics.forecast.map(runs_out::label);
                }
            }
        } else if let Some(old) =
            previous.and_then(|s| s.accounts.iter().find(|a| a.provider == Provider::Copilot && a.copilot.is_some()))
        {
            row.copilot = old.copilot.clone();
            row.pct = old.pct;
            row.read_at = old.read_at;
            row.resets_at = old.resets_at;
            row.stale = true;
        }
        if let Some(error) = self.error {
            s.errors.push(AccountError { dir: ID.into(), message: error.message().into(), retrying: true });
        }
        s.accounts.insert(cfg.copilot_index(s.accounts.len()), row);
    }
}

#[derive(Default)]
pub(crate) struct Poller {
    task: Option<JoinHandle<Result<Reading, Failure>>>,
    data: Snapshot,
    due: i64,
    failures: u32,
    manual: bool,
}
impl Poller {
    pub fn refresh(&mut self) {
        if self.task.is_none() {
            self.manual = true
        }
    }
    fn should_poll(&self, now: i64) -> bool {
        self.task.is_none() && (self.manual || now >= self.due)
    }
    pub fn snapshot(&self) -> Snapshot {
        let mut s = self.data.clone();
        s.pending = self.task.is_some();
        s
    }
    fn finish(&mut self, result: Result<Reading, Failure>, now: i64) {
        match result {
            Ok(r) => {
                self.failures = 0;
                self.data.error = None;
                self.data.last = Some((r, now));
                self.due = now + INTERVAL
            }
            Err(e) => {
                self.failures = self.failures.saturating_add(1);
                let base = if e == Failure::Limited { 600 } else { 60 };
                self.due = now + (base << self.failures.saturating_sub(1).min(6)).min(3600);
                self.data.error = Some(e);
            }
        }
    }
    pub async fn tick(&mut self, engine: &mut Engine, alerts: &mut Delivery, now: i64) {
        if !engine.settings().copilot {
            if let Some(task) = self.task.take() {
                task.abort()
            }
            if self.due != 0 || self.manual {
                *self = Self::default()
            }
            return;
        }
        if self.task.as_ref().is_some_and(JoinHandle::is_finished) {
            let result = self.task.take().expect("complete").await.unwrap_or(Err(Failure::Unreadable));
            if let Some(m) = result.as_ref().ok().and_then(|r| r.monthly.as_ref()) {
                if let Some(notice) = engine.warnings.observe_copilot(m, now) {
                    let name = engine.settings().copilot_title();
                    match notice {
                        Notice::Threshold(100) => {
                            alerts.direct("copilot-limit", &format!("{name} reached its limit"), &m.reset_label(), now)
                        }
                        Notice::Back => alerts.direct(
                            "copilot-back",
                            &format!("{name} is back"),
                            &format!("Monthly credits reset. {}% left.", 100 - m.pct),
                            now,
                        ),
                        Notice::Forecast => {
                            if let Some(RunsOut::In(t)) =
                                m.duration().and_then(|len| runs_out::metrics(m.pct, Some(m.reset), now, len).forecast)
                            {
                                alerts.direct(
                                    "copilot-forecast",
                                    &format!("{name} runs out in {}", crate::countdown(t)),
                                    &format!("At this pace, before it resets in {}.", crate::countdown(m.reset - now)),
                                    now,
                                )
                            }
                        }
                        _ => {}
                    }
                }
            }
            self.finish(result, now);
        }
        if self.should_poll(now) {
            self.manual = false;
            self.task = Some(tokio::spawn(fetch()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mini_display_core::{config::ConfigFile, copilot::Monthly, Paths};
    fn settings() -> Settings {
        Settings::from_config(&ConfigFile::parse("copilot = on\n"), &Paths::under(Path::new("/test")), None)
    }
    #[tokio::test]
    async fn missing_gh_signed_out_rate_limit_and_timeout() {
        let timeout = Duration::from_secs(1);
        assert_eq!(request(None, timeout).await, Err(Failure::Missing));
        let dir = std::env::temp_dir().join(format!("md-gh-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let exe = dir.join("gh");
        for (body, delay, expected) in [
            ("echo 'Please run gh auth login' >&2; exit 1", timeout, Failure::SignedOut),
            ("echo 'HTTP 429' >&2; exit 1", timeout, Failure::Limited),
            ("exec /bin/sleep 10", Duration::from_millis(50), Failure::Timeout),
        ] {
            std::fs::write(&exe, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
            assert_eq!(request(Some(&exe), delay).await, Err(expected));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn polls_back_off_and_retain_the_display_value() {
        let mut p = Poller::default();
        let now = 1_800_000_000;
        p.finish(
            Ok(Reading { plan: None, monthly: Some(Monthly { pct: 31, reset: now + 86400, credits: None }) }),
            now,
        );
        assert_eq!(p.due, now + 300);
        assert!(!p.should_poll(now + 299));
        assert!(p.should_poll(now + 300));
        p.finish(Err(Failure::Limited), now + 300);
        assert_eq!(p.due, now + 900);
        p.finish(Err(Failure::Limited), now + 900);
        assert_eq!(p.due, now + 2100);
        assert!(!p.should_poll(now + 901));
        p.refresh();
        assert!(p.should_poll(now + 901));
        let cfg = settings();
        let mut s = StatusSnapshot::default();
        p.snapshot().add_to(&mut s, &cfg, now + 905, None);
        assert_eq!(s.accounts[0].pct, Some(31));
        assert!(s.accounts[0].stale);
        let mut restarted = StatusSnapshot::default();
        Snapshot::default().add_to(&mut restarted, &cfg, now + 906, Some(&s));
        assert!(restarted.accounts[0].stale);
        assert_eq!(restarted.accounts[0].pct, Some(31));
        let mut cfg = cfg;
        cfg.copilot = false;
        let mut off = StatusSnapshot::default();
        Snapshot::default().add_to(&mut off, &cfg, now + 907, Some(&s));
        assert!(off.accounts.is_empty());
    }
    #[test]
    fn copilot_monthly_panel_is_in_order_and_legacy_rows_still_load() {
        use crate::tray::header::Header;
        use crate::ui::overview::RefreshState;
        let mut cfg = settings();
        cfg.copilot_position = Some(1);
        let reset = 1_798_761_600;
        let now = reset - 31 * 43200;
        let row = AccountRowSnap { folder: "/test/a".into(), ..Default::default() };
        let mut old = serde_json::to_value(&row).unwrap();
        old.as_object_mut().unwrap().remove("provider");
        old["codex"] = serde_json::json!(true);
        let codex: AccountRowSnap = serde_json::from_value(old).unwrap();
        assert_eq!(codex.provider, Provider::Codex);
        let mut s = StatusSnapshot { accounts: vec![row, codex], ..Default::default() };
        let snapshot = Snapshot {
            last: Some((Reading { plan: None, monthly: Some(Monthly { pct: 22, reset, credits: None }) }, now)),
            ..Default::default()
        };
        snapshot.add_to(&mut s, &cfg, now, None);
        let h = Header::new(&s, RefreshState::Ready, now, true);
        assert_eq!(h.rows[1].provider, Provider::Copilot);
        assert_eq!(h.rows[1].reset, "Resets Jan 1");
        assert_eq!(h.rows[1].value, "22% used");
        assert_eq!(h.rows[1].metrics.expected, Some(50));
    }
    #[tokio::test]
    #[ignore = "manual comparison with the signed-in GitHub CLI, prints only the meter"]
    async fn compare_live_meter() {
        let r = fetch().await.expect("GitHub CLI usage");
        if let Some(m) = r.monthly {
            println!("Copilot {}% used", m.pct)
        } else {
            println!("Copilot unlimited")
        }
    }
}
