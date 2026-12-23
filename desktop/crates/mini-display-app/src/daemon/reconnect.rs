//! A background attempt is neither evidence of a board nor a user action.
//! Keep the feedback window independent of both transport schedulers.
use mini_display_ble::{wifi::Lan, Reconnect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Trigger {
    Wake,
    Network,
    Cable,
    AfterFlash,
    RetryWifi,
    Reconnect,
}

#[derive(Default)]
pub(super) struct Feedback {
    manual: Option<(Trigger, i64)>,
    last_report: Option<i64>,
}

impl Feedback {
    pub(super) fn trigger(&mut self, now: i64, cause: Trigger, lan: &mut Lan, ble: &mut Reconnect) {
        if matches!(cause, Trigger::RetryWifi | Trigger::Reconnect) {
            self.manual = Some((cause, now + 10));
        }
        // Do not tear down a good route or a handshake on a network change.
        if cause == Trigger::Wake {
            lan.restart();
        } else {
            lan.retry_unavailable();
        }
        ble.retry_in(now, 0);
    }

    /// Cancel feedback on success so an immediate drop cannot resurrect it.
    pub(super) fn connecting(&mut self, now: i64, link: Trigger, live: bool, answered: bool) -> bool {
        let requested = self.manual.is_some_and(|(kind, until)| kind == link && now < until);
        if live && requested {
            self.manual = None;
        }
        !live && (answered || requested)
    }

    pub(super) fn report(
        &mut self,
        now: i64,
        online: bool,
        failed: bool,
        wifi: Option<i64>,
        ble: Option<i64>,
    ) -> Option<String> {
        if online {
            return self.last_report.take().map(|_| "Board is back".into());
        }
        match self.last_report {
            None if failed => {
                self.last_report = Some(now);
                Some("Board did not answer, retrying in the background".into())
            }
            Some(last) if now - last >= 300 => {
                self.last_report = Some(now);
                let age = |t: Option<i64>| t.map_or_else(|| "–".into(), |at| format!("{} s ago", (now - at).max(0)));
                Some(format!("Board still away, last tried Wi-Fi {}, Bluetooth {}", age(wifi), age(ble)))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_probes_are_invisible_and_manual_feedback_expires() {
        let mut f = Feedback::default();
        let mut lan = Lan::new(&std::env::temp_dir().join("mini-quiet-fixture"));
        let mut ble = Reconnect::default();
        for cause in [
            Trigger::Wake,
            Trigger::Network,
            Trigger::Cable,
            Trigger::AfterFlash,
            Trigger::RetryWifi,
            Trigger::Reconnect,
        ] {
            ble.retry_in(100, 60);
            f.trigger(101, cause, &mut lan, &mut ble);
            assert!(ble.due(101));
            for link in [Trigger::RetryWifi, Trigger::Reconnect] {
                assert_eq!(f.connecting(110, link, false, false), link == cause);
                assert!(!f.connecting(111, link, false, false));
                assert!(f.connecting(112, link, false, true));
                assert!(!f.connecting(113, link, true, true));
            }
        }
        f.trigger(200, Trigger::RetryWifi, &mut lan, &mut ble);
        assert!(!f.connecting(201, Trigger::RetryWifi, true, false));
        assert!(!f.connecting(202, Trigger::RetryWifi, false, false));
    }

    #[test]
    fn one_report_per_outage_then_every_five_minutes_and_once_on_return() {
        let mut f = Feedback::default();
        assert!(f.report(0, false, false, None, None).is_none());
        let lines: Vec<_> = (1..=602)
            .filter_map(|now| f.report(now, false, true, Some(now - now % 30), Some(now - now % 60)))
            .collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[1].contains("still away, last tried Wi-Fi 1 s ago"));
        assert_eq!(f.report(603, true, false, None, None).as_deref(), Some("Board is back"));
        assert!(f.report(604, true, false, None, None).is_none());
        assert!(f.report(605, false, true, None, None).is_some());
    }
}
