//! Only test a provider that actually failed. A successful connectivity
//! check wakes the normal usage poll once, even if the local IP never changed.
use mini_display_core::usage::{NetworkCheck, Provider};
use mini_display_core::Engine;
use tokio::task::JoinHandle;

#[derive(Default)]
pub(super) struct Recovery {
    claude: Watch,
    codex: Watch,
}

impl Recovery {
    pub(super) async fn tick(&mut self, engine: &mut Engine, now: i64) {
        self.tick_with(engine, now, |kind, provider| kind.succeeds(provider)).await;
    }

    async fn tick_with(
        &mut self,
        engine: &mut Engine,
        now: i64,
        run: impl Fn(NetworkCheck, Provider) -> bool + Copy + Send + 'static,
    ) {
        let mut restored = false;
        for (provider, watch) in [(Provider::Claude, &mut self.claude), (Provider::Codex, &mut self.codex)] {
            let check = engine.network_check(provider);
            if watch.tick(check, now, move |kind| run(kind, provider)).await {
                log::info!("{provider:?} connectivity restored, checking usage");
                restored = true;
            }
        }
        if restored {
            engine.network_changed(now);
        }
    }
}

#[derive(Default)]
struct Watch {
    check: Option<NetworkCheck>,
    next: i64,
    notified: bool,
    job: Option<JoinHandle<bool>>,
}

impl Watch {
    async fn tick(
        &mut self,
        check: Option<NetworkCheck>,
        now: i64,
        run: impl FnOnce(NetworkCheck) -> bool + Send + 'static,
    ) -> bool {
        if self.check != check {
            // Results that belong to a previous outage cannot prompt a new poll.
            if let Some(old) = self.job.take() {
                old.abort();
            }
            *self = Self { check, ..Self::default() };
        }
        let Some(kind) = check else { return false };
        if let Some(done) = self.job.take_if(|job| job.is_finished()) {
            if done.await.unwrap_or(false) {
                self.notified = true;
                return true;
            }
        }
        if !self.notified && self.job.is_none() && now >= self.next {
            self.next = now + 5;
            self.job = Some(tokio::task::spawn_blocking(move || run(kind)));
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn same_ip_recovery_wakes_every_account_once_without_a_route_change() {
        use mini_display_core::{ConfigFile, Paths, Settings, UsageError};
        for (message, kind) in [
            ("failed to lookup address information", NetworkCheck::Dns),
            ("received fatal alert: HandshakeFailure", NetworkCheck::Tls),
        ] {
            let cfg = ConfigFile::parse("config_dirs = ~/one, ~/two\ncodex_dirs = ~/three");
            let mut e = Engine::new(Settings::from_config(&cfg, &Paths::under(std::path::Path::new("/h")), None));
            let dirs = e.begin_poll(1000).unwrap().accounts;
            e.begin_codex_poll(1000).unwrap();
            e.on_poll_results(1000, dirs.into_iter().map(|d| (d, Err(UsageError::Offline(message.into())))).collect());
            let mut recovery = Recovery::default();
            recovery.tick_with(&mut e, 1001, move |k, provider| k == kind && provider == Provider::Claude).await;
            while !recovery.claude.job.as_ref().unwrap().is_finished() {
                tokio::task::yield_now().await;
            }
            assert!(e.begin_poll(1002).is_none());
            recovery.tick_with(&mut e, 1002, |_, _| false).await;
            assert_eq!(e.begin_poll(1002).unwrap().accounts.len(), 2);
            assert_eq!(e.begin_codex_poll(1002).unwrap().len(), 1);
            recovery.tick_with(&mut e, 1003, |_, _| true).await;
            assert!(e.begin_poll(1003).is_none());
        }
    }

    #[tokio::test]
    async fn recovery_is_once_per_outage_and_ignores_late_checks() {
        let mut w = Watch::default();
        for kind in [NetworkCheck::Dns, NetworkCheck::Tls] {
            assert!(!w.tick(Some(kind), 0, |_| false).await);
            while !w.job.as_ref().unwrap().is_finished() {
                tokio::task::yield_now().await;
            }
            assert!(!w.tick(Some(kind), 1, |_| panic!("too soon")).await);
            assert!(!w.tick(Some(kind), 5, |_| true).await);
            while !w.job.as_ref().unwrap().is_finished() {
                tokio::task::yield_now().await;
            }
            assert!(w.tick(Some(kind), 6, |_| false).await);
            assert!(!w.tick(Some(kind), 120, |_| panic!("duplicate")).await);
            assert!(w.job.is_none());
            assert!(!w.tick(None, 121, |_| false).await);
        }
        w.tick(Some(NetworkCheck::Tls), 130, |_| true).await;
        assert!(!w.tick(None, 131, |_| false).await);
        assert!(w.job.is_none());
    }
}
