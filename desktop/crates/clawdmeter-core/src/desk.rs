//! Desk Status (board v2): the owner's here / phone / away, from a small
//! local server. `GET <url>/state` answers the word as plain text; `POST
//! <url>/set` with the form `state=<word>` changes it (and the server tells
//! the PM chat). A change is only ever asked for by the owner, once: a failed
//! one is reported, never retried, and nothing claims it happened until a
//! `GET` agrees.

use std::time::Duration;

/// How long one request may take.
pub const DESK_TIMEOUT: Duration = Duration::from_secs(2);

/// The owner's Desk Status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Desk {
    /// At the computer.
    Here,
    /// Reachable by phone only.
    Phone,
    /// Away.
    Away,
}

impl Desk {
    /// The wire word (`here`, `phone`, `away`).
    pub fn word(self) -> &'static str {
        match self {
            Desk::Here => "here",
            Desk::Phone => "phone",
            Desk::Away => "away",
        }
    }

    /// One of the words, any case.
    pub fn parse(word: &str) -> Option<Desk> {
        match word.trim().to_ascii_lowercase().as_str() {
            "here" => Some(Desk::Here),
            "phone" => Some(Desk::Phone),
            "away" => Some(Desk::Away),
            _ => None,
        }
    }
}

/// The server's `/state` answer: its first word, when it's one of the three.
pub fn parse_state(body: &str) -> Option<Desk> {
    Desk::parse(body.split_whitespace().next().unwrap_or(""))
}

/// The state after `d`: Here → Phone → Away → Here.
pub fn next(d: Desk) -> Desk {
    match d {
        Desk::Here => Desk::Phone,
        Desk::Phone => Desk::Away,
        Desk::Away => Desk::Here,
    }
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .max_redirects(0)
        .build()
        .into()
}

/// `GET <url>/state` (blocking). `Ok(None)`: the server answered something
/// that isn't a state. `Err`: no answer.
pub fn get_state(url: &str, timeout: Duration) -> Result<Option<Desk>, String> {
    let mut resp = agent(timeout).get(&format!("{url}/state")).call().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    Ok(parse_state(&body))
}

/// `POST <url>/set` with `state=<word>` (blocking), once. The server answers
/// with a redirect to its page; any 2xx or 3xx is success.
pub fn set_state(url: &str, d: Desk, timeout: Duration) -> Result<(), String> {
    let resp = agent(timeout)
        .post(&format!("{url}/set"))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(format!("state={}", d.word()))
        .map_err(|e| e.to_string())?;
    let status = resp.status();
    if status.is_success() || status.is_redirection() {
        Ok(())
    } else {
        Err(format!("HTTP {}", status.as_u16()))
    }
}

/// What the app and board show for Desk Status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeskView {
    /// No answer yet, or the server is down: no pill.
    #[default]
    Unknown,
    /// The server's state.
    Known(Desk),
    /// The owner asked for this one; not confirmed yet.
    Pending(Desk),
    /// The last request failed; the state as last known, if any.
    Failed(Option<Desk>),
}

impl DeskView {
    /// The state to draw (the asked-for one while pending).
    pub fn shown(self) -> Option<Desk> {
        match self {
            DeskView::Unknown => None,
            DeskView::Known(d) | DeskView::Pending(d) => Some(d),
            DeskView::Failed(d) => d,
        }
    }
}

/// The owner's change requests, one at a time. A change is taken only from a
/// state the server confirmed, with nothing of ours still pending, and only
/// when it differs from that state (a press on the state already set tells
/// the PM chat nothing). It remembers the state it started from, and goes
/// out only once a `GET` begun after it still finds the server there: an
/// answer that differs (someone chose elsewhere), can't be read, or fails
/// drops it unsent, so the owner chooses again. After a POST, the state
/// stays pending until a `GET` agrees (or says otherwise).
#[derive(Debug, Default)]
pub struct DeskQueue {
    known: Option<Desk>,
    waiting: Option<Ask>,
    in_flight: Option<Desk>,
    confirming: Option<Desk>,
    failed: bool,
    reachable: bool,
    /// `GET`s begun ([`DeskQueue::begin_poll`]).
    polls: u64,
}

/// A change asked for and not sent yet.
#[derive(Debug, Clone, Copy)]
struct Ask {
    to: Desk,
    from: Desk,
    /// `GET`s begun before it: only a later one can check it.
    after: u64,
    /// A later `GET` found the server still at `from`.
    checked: bool,
}

impl DeskQueue {
    /// The state a change can start from: the server's, confirmed, with no
    /// request of ours waiting, in flight or unconfirmed. `None` otherwise.
    pub fn confirmed(&self) -> Option<Desk> {
        if !self.reachable || self.waiting.is_some() || self.in_flight.is_some() || self.confirming.is_some() {
            return None;
        }
        self.known
    }

    /// The owner asked for `d`. Taken (true) only from a confirmed state and
    /// only as a change from it.
    pub fn request_change(&mut self, d: Desk) -> bool {
        match self.confirmed() {
            Some(from) if from != d => {
                self.waiting = Some(Ask { to: d, from, after: self.polls, checked: false });
                self.failed = false;
                true
            }
            _ => false,
        }
    }

    /// The owner asked for the next state after the confirmed one (the
    /// board's button). `None`: no confirmed state, nothing asked.
    pub fn request_next(&mut self) -> Option<Desk> {
        let d = next(self.confirmed()?);
        self.request_change(d).then_some(d)
    }

    /// A request is waiting for a `GET` to check it before it can go.
    pub fn needs_check(&self) -> bool {
        self.waiting.is_some_and(|a| !a.checked)
    }

    /// Forget a request not sent yet (the computer slept).
    pub fn cancel_waiting(&mut self) {
        self.waiting = None;
    }

    /// The request to send now, if any (it's then in flight): only one a
    /// later `GET` checked.
    pub fn take(&mut self) -> Option<Desk> {
        if self.in_flight.is_some() || !self.waiting.is_some_and(|a| a.checked) {
            return None;
        }
        let d = self.waiting.take()?.to;
        self.in_flight = Some(d);
        Some(d)
    }

    /// The POST for the request in flight finished.
    pub fn finished(&mut self, ok: bool) {
        let Some(d) = self.in_flight.take() else { return };
        if ok {
            self.confirming = Some(d);
        } else if self.waiting.is_none() {
            self.failed = true;
        }
    }

    /// A `GET` is starting: its number, for [`DeskQueue::polled_from`].
    pub fn begin_poll(&mut self) -> u64 {
        self.polls += 1;
        self.polls
    }

    /// A `GET` begun now answered (`Ok`: the state, `None` when it couldn't
    /// be read), or didn't (`Err`).
    pub fn polled(&mut self, answer: Result<Option<Desk>, String>) {
        let n = self.begin_poll();
        self.polled_from(n, answer);
    }

    /// `GET` number `n` answered.
    pub fn polled_from(&mut self, n: u64, answer: Result<Option<Desk>, String>) {
        // A request waiting to go: still where it started (checked, if this
        // GET began after it), or dropped unsent.
        if let Some(ask) = self.waiting.as_mut() {
            match &answer {
                Ok(Some(state)) if *state == ask.from => {
                    if n > ask.after {
                        ask.checked = true;
                    }
                }
                _ => self.waiting = None,
            }
        }
        match answer {
            Ok(state) => {
                self.reachable = true;
                self.known = state;
                if let Some(want) = self.confirming.take() {
                    // The server says otherwise: the change didn't take.
                    if state != Some(want) && self.waiting.is_none() && self.in_flight.is_none() {
                        self.failed = true;
                    }
                }
            }
            Err(_) => {
                self.reachable = false;
                self.known = None;
                if self.confirming.take().is_some() && self.waiting.is_none() && self.in_flight.is_none() {
                    self.failed = true;
                }
            }
        }
    }

    /// Whether a `GET` should go now to confirm a change (sooner than the
    /// regular 10 s).
    pub fn wants_confirm(&self) -> bool {
        self.confirming.is_some()
    }

    /// The owner saw the failure (it was shown once).
    pub fn clear_failure(&mut self) {
        self.failed = false;
    }

    /// What to draw.
    pub fn view(&self) -> DeskView {
        if let Some(d) = self.waiting.map(|a| a.to).or(self.in_flight).or(self.confirming) {
            return DeskView::Pending(d);
        }
        if self.failed {
            return DeskView::Failed(self.known);
        }
        match (self.reachable, self.known) {
            (true, Some(d)) => DeskView::Known(d),
            _ => DeskView::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// A one-thread fake server: answers `/state` with `state` and records
    /// each request line and POST body.
    fn fake(state: &'static str, set_status: u16) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    reader.read_line(&mut h).unwrap();
                    if h.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; len];
                reader.read_exact(&mut body).unwrap();
                log.lock().unwrap().push(format!("{} {}", line.trim(), String::from_utf8_lossy(&body)));
                let mut out = stream;
                let reply = if line.starts_with("GET /state") {
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{state}", state.len())
                } else {
                    format!("HTTP/1.1 {set_status} X\r\nLocation: /\r\nContent-Length: 0\r\n\r\n")
                };
                let _ = out.write_all(reply.as_bytes());
            }
        });
        (url, seen)
    }

    #[test]
    fn get_parses() {
        let (url, _) = fake("phone\n", 303);
        assert_eq!(get_state(&url, DESK_TIMEOUT), Ok(Some(Desk::Phone)));
        let (url, _) = fake("lunch\n", 303);
        assert_eq!(get_state(&url, DESK_TIMEOUT), Ok(None));
    }

    #[test]
    fn desk_down_hides_pill() {
        // Nothing listens on a port we just freed.
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let answer = get_state(&format!("http://127.0.0.1:{port}"), DESK_TIMEOUT);
        assert!(answer.is_err());
        let mut q = DeskQueue::default();
        q.polled(Ok(Some(Desk::Here)));
        q.polled(answer);
        assert_eq!(q.view(), DeskView::Unknown);
    }

    #[test]
    fn set_posts_form() {
        let (url, seen) = fake("here", 303);
        assert_eq!(set_state(&url, Desk::Phone, DESK_TIMEOUT), Ok(()));
        let log = seen.lock().unwrap();
        assert_eq!(log.len(), 1);
        assert!(log[0].starts_with("POST /set"), "{}", log[0]);
        assert!(log[0].ends_with("state=phone"), "{}", log[0]);
    }

    #[test]
    fn set_failure_not_retried() {
        let (url, seen) = fake("here", 500);
        assert!(set_state(&url, Desk::Away, DESK_TIMEOUT).is_err());
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(seen.lock().unwrap().len(), 1, "one request only");
    }

    #[test]
    fn cycle_order() {
        assert_eq!(next(Desk::Here), Desk::Phone);
        assert_eq!(next(Desk::Phone), Desk::Away);
        assert_eq!(next(Desk::Away), Desk::Here);
        assert_eq!(parse_state(" AWAY \n"), Some(Desk::Away));
    }

    #[test]
    fn pending_until_get_confirms() {
        let mut q = DeskQueue::default();
        q.polled(Ok(Some(Desk::Here)));
        assert_eq!(q.view(), DeskView::Known(Desk::Here));
        assert_eq!(q.request_next(), Some(Desk::Phone));
        assert_eq!(q.view(), DeskView::Pending(Desk::Phone));
        assert_eq!(q.request_next(), None, "nothing more while one is pending");
        assert_eq!(q.take(), None, "not before a GET checks it");
        q.polled(Ok(Some(Desk::Here)));
        assert_eq!(q.take(), Some(Desk::Phone));
        q.finished(true);
        assert!(q.wants_confirm());
        assert_eq!(q.view(), DeskView::Pending(Desk::Phone), "posted, not confirmed");
        q.polled(Ok(Some(Desk::Phone)));
        assert_eq!(q.view(), DeskView::Known(Desk::Phone));
    }

    #[test]
    fn only_a_change_from_a_confirmed_state() {
        let mut q = DeskQueue::default();
        assert!(!q.request_change(Desk::Phone), "nothing known: refused");
        q.polled(Err("down".into()));
        assert!(!q.request_change(Desk::Phone), "unreachable: refused");
        q.polled(Ok(Some(Desk::Here)));
        assert!(!q.request_change(Desk::Here), "the state already set: nothing to send");
        assert!(q.request_change(Desk::Away));
        assert!(!q.request_change(Desk::Phone), "one at a time");
        q.polled(Ok(Some(Desk::Here)));
        assert_eq!(q.take(), Some(Desk::Away));
        assert_eq!(q.take(), None);
    }

    #[test]
    fn a_newer_choice_elsewhere_an_unreadable_answer_or_an_outage_drops_it() {
        for answer in [Ok(Some(Desk::Away)), Ok(None), Err("503".to_owned())] {
            let mut q = DeskQueue::default();
            q.polled(Ok(Some(Desk::Here)));
            assert!(q.request_change(Desk::Phone));
            q.polled(answer.clone());
            assert_eq!(q.take(), None, "{answer:?}: never sent");
            assert!(!q.needs_check());
            // Back (or still elsewhere): nothing goes out on its own.
            q.polled(Ok(Some(Desk::Here)));
            assert_eq!(q.take(), None, "{answer:?}: chosen again or nothing");
        }
    }

    #[test]
    fn only_a_get_begun_after_the_request_checks_it() {
        let mut q = DeskQueue::default();
        q.polled(Ok(Some(Desk::Here)));
        let early = q.begin_poll();
        assert!(q.request_change(Desk::Phone));
        q.polled_from(early, Ok(Some(Desk::Here)));
        assert_eq!(q.take(), None, "that GET began before the press");
        let later = q.begin_poll();
        q.polled_from(later, Ok(Some(Desk::Here)));
        assert_eq!(q.take(), Some(Desk::Phone));
    }

    #[test]
    fn sleep_forgets_a_waiting_request() {
        let mut q = DeskQueue::default();
        q.polled(Ok(Some(Desk::Here)));
        assert!(q.request_change(Desk::Phone));
        q.cancel_waiting();
        q.polled(Ok(Some(Desk::Here)));
        assert_eq!(q.take(), None);
        assert_eq!(q.view(), DeskView::Known(Desk::Here));
    }

    #[test]
    fn a_get_that_finds_it_done_drops_the_request() {
        let mut q = DeskQueue::default();
        q.polled(Ok(Some(Desk::Here)));
        assert!(q.request_change(Desk::Phone));
        q.polled(Ok(Some(Desk::Phone)));
        assert_eq!(q.take(), None, "set elsewhere meanwhile: no POST");
        assert_eq!(q.view(), DeskView::Known(Desk::Phone));
    }

    #[test]
    fn failed_post_shows_failed_not_old_state() {
        let mut q = DeskQueue::default();
        q.polled(Ok(Some(Desk::Here)));
        assert!(q.request_change(Desk::Away));
        q.polled(Ok(Some(Desk::Here)));
        q.take();
        q.finished(false);
        assert_eq!(q.view(), DeskView::Failed(Some(Desk::Here)));
        q.clear_failure();
        assert_eq!(q.view(), DeskView::Known(Desk::Here));
        // A POST that "worked" but the server still says the old state.
        assert!(q.request_change(Desk::Phone));
        q.polled(Ok(Some(Desk::Here)));
        q.take();
        q.finished(true);
        q.polled(Ok(Some(Desk::Here)));
        assert_eq!(q.view(), DeskView::Failed(Some(Desk::Here)));
    }

    #[test]
    fn unknown_press_asks_nothing() {
        let mut q = DeskQueue::default();
        assert_eq!(q.request_next(), None);
        assert_eq!(q.take(), None);
    }
}
