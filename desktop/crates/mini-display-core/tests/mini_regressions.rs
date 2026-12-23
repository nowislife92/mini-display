use mini_display_core::{engine::Engine, ConfigFile, Paths, Settings};
#[test]
fn offline_then_expired_codex() {
    use mini_display_core::usage::UsageError;
    let paths = Paths::under(Path::new("/tmp/mini-display-fixture"));
    let folder = paths.home.join("x");
    let mut settings = Settings::from_config(&ConfigFile::parse("codex_dirs = ~/x\n"), &paths, None);
    settings.mini_defaults();
    let mut e = Engine::new(settings);
    e.set_home(paths.home.clone());
    let t = 1797240000;
    assert!(e.begin_codex_poll(t).is_some());
    e.on_codex_results(t, vec![(folder.clone(), Err(UsageError::Offline("dns".into())).into())]);
    assert_eq!(e.status(t).retry_at, Some(t + 10));
    assert!(e.begin_codex_poll(t + 10).is_some());
    e.on_codex_results(t + 10, vec![(folder.clone(), Err(UsageError::TokenExpired).into())]);
    let mut extra = 0;
    for dt in 11..=20 {
        if e.begin_codex_poll(t + dt).is_some() {
            e.on_codex_results(t + dt, vec![(folder.clone(), Err(UsageError::TokenExpired).into())]);
            extra += 1;
        }
    }
    println!("extra retry polls={extra} offline={} retry_at={:?}", e.status(t + 20).offline, e.status(t + 20).retry_at);
    assert_eq!(extra, 0);
    assert!(!e.status(t + 20).offline);
}
use std::path::Path;

use chrono::Local;
use mini_display_core::{cost, engine::AccountRow};
use serde_json::json;
use std::{fs, path::PathBuf};
fn dir(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("mini-review-{}-{}", name, std::process::id()));
    fs::create_dir_all(&p).unwrap();
    p
}
fn row(folder: PathBuf, codex: bool) -> AccountRow {
    AccountRow {
        since: None,
        restarts: Default::default(),
        folder,
        label: "A".into(),
        pct: None,
        expected: None,
        resets_at: Some(Local::now().timestamp() + 86400),
        runs_out: None,
        in_use: true,
        provider: if codex { Provider::Codex } else { Provider::Claude },
        read_at: None,
        stale: false,
    }
}
fn claude(id: &str, n: u64, side: bool) -> String {
    format!(
        "{}\n",
        json!({"type":"assistant","requestId":id,"timestamp": Local::now().to_rfc3339(),"isSidechain":side,"message":{"id":id,"model":"claude-opus-5-5","usage":{"input_tokens":n,"output_tokens":0}}})
    )
}
#[test]
fn deleted_source_plus_fresh_same_day() {
    let d = dir("deleted");
    let p = d.join("projects");
    fs::create_dir_all(&p).unwrap();
    let get = || {
        let (_, rs) = cost::scan_accounts(vec![row(d.clone(), false)], &d.join("cache"), &d.join("usage-history.json"));
        let r = rs.values().next().unwrap();
        (r.month.tokens, r.windows[0].1.tokens)
    };
    fs::write(p.join("one.jsonl"), claude("one", 100, false)).unwrap();
    assert_eq!(get(), (100, 100));
    fs::remove_file(p.join("one.jsonl")).unwrap();
    fs::write(p.join("two.jsonl"), claude("two", 40, false)).unwrap();
    assert_eq!(get(), (140, 140));
    assert_eq!(get(), (140, 140));
    fs::write(p.join("two.jsonl"), claude("two", 31, false)).unwrap();
    assert_eq!(get(), (131, 131));
    fs::remove_dir_all(d).unwrap();
}

use mini_display_core::{
    engine::{HostClock, Outgoing},
    usage::{Provider, UsageReading, Window},
};
fn read(pct: u32, end: i64) -> UsageReading {
    UsageReading {
        week: Some(Window { pct, resets_at: chrono::DateTime::from_timestamp(end, 0) }),
        ..Default::default()
    }
}
fn schedule(mode: &str, both: bool) -> Vec<String> {
    let paths = Paths::under(Path::new("/tmp/mini-display-fixture"));
    let mut settings = Settings::from_config(
        &ConfigFile::parse(&format!("config_dirs = ~/p, ~/w\ncodex_dirs = \ndevice_layout = {mode}\n")),
        &paths,
        None,
    );
    settings.mini_defaults();
    let mut engine = Engine::new(settings);
    engine.set_home(paths.home.clone());
    engine.on_connected();
    engine.set_device_multi(true);
    engine.set_device_v2(true);
    engine.set_device_mini(true);
    let now = 1797240000;
    let mut log = vec![];
    for step in 0..60 {
        let t = now + step;
        if step == 0 || step == 15 {
            let mut r = if step == 0 { read(100, now + 15) } else { read(0, now + 15 + 604800) };
            if both {
                r.session = Some(Window {
                    pct: r.week.as_ref().unwrap().pct,
                    resets_at: chrono::DateTime::from_timestamp(if step == 0 { now + 15 } else { now + 18015 }, 0),
                });
            }
            engine.on_poll_results(t, vec![(paths.home.join("p"), Ok(r))]);
        }
        if let Some(o) = engine.next_outgoing(t, HostClock { utc_offset_secs: 0, prefers_12h: false }) {
            match &o {
                Outgoing::Mini(_, Some(ev)) => log.push(format!("{step}: back {}", ev.lane)),
                Outgoing::List(l) => log.push(format!("{step}: list {:?}", l.ma[0].w)),
                _ => {}
            }
            engine.mark_outgoing(t, &o);
        }
    }
    log
}
#[test]
fn all_reset_alert_once() {
    let log = schedule("all", false);
    println!("{log:?}");
    assert_eq!(log.iter().filter(|s| s.contains("back")).count(), 1);
}
#[test]
fn one_reset_alert_once() {
    let log = schedule("one", false);
    println!("{log:?}");
    assert_eq!(log.iter().filter(|s| s.contains("back")).count(), 1);
}
#[test]
fn session_only_real_wire() {
    let paths = Paths::under(Path::new("/tmp/mini-display-fixture"));
    let folder = paths.home.join("x");
    let mut settings = Settings::from_config(
        &ConfigFile::parse("config_dirs = ~/c\ncodex_dirs = ~/x\ndevice_layout = one\ndevice_account = ~/x\n"),
        &paths,
        None,
    );
    settings.mini_defaults();
    let mut e = Engine::new(settings);
    e.set_home(paths.home.clone());
    let t = 1797240000;
    e.on_connected();
    e.set_device_multi(true);
    e.set_device_v2(true);
    e.set_device_mini(true);
    let r = UsageReading {
        session: Some(Window { pct: 37, resets_at: chrono::DateTime::from_timestamp(t + 5000, 0) }),
        week: None,
        provider: Provider::Codex,
        ..Default::default()
    };
    e.on_codex_results(t, vec![(folder.clone(), Ok(r).into())]);
    let mut list = false;
    for dt in 0..45 {
        if let Some(o) = e.next_outgoing(t + dt, HostClock { utc_offset_secs: 0, prefers_12h: false }) {
            if let Outgoing::List(l) = &o {
                list = l.ma.len() == 1 && l.ma[0].w.is_none() && l.ma[0].s == Some(37) && l.ma[0].cx == Some(1);
            }
            e.mark_outgoing(t + dt, &o);
        }
    }
    assert!(list);
}

use mini_display_core::warnings::{Notice, Warnings};
#[test]
fn no_reset_at_99_percent() {
    let mut w = Warnings::default();
    let p = Path::new("user");
    w.observe(p, &read(100, 10000), 1, false);
    let events = w.observe(p, &read(99, 10000 + 604800), 2, false);
    assert!(!events.iter().any(|e| e.notice == Notice::Back), "{:?}", events);
}
#[test]
fn codex_delayed_reset() {
    for plan in [None, Some("pro".to_owned())] {
        let mut w = Warnings::default();
        let p = Path::new("user");
        let mut r = read(100, 10000);
        r.provider = Provider::Codex;
        r.codex_plan = plan;
        w.observe(p, &r, 1, false);
        r.week.as_mut().unwrap().pct = 4;
        assert!(w.observe(p, &r, 2, false).is_empty());
        let ev = w.observe(p, &r, 65, false);
        assert!(ev.iter().any(|e| e.notice == Notice::Back), "{ev:?}");
        r.week.as_mut().unwrap().pct = 100;
        w.observe(p, &r, 70, false);
        r.week.as_mut().unwrap().pct = 1;
        w.observe(p, &r, 80, false);
        assert!(w.observe(p, &r, 150, false).is_empty());
    }
}

#[test]
fn codex_confirmation_needs_same_plan_boundary_and_age() {
    let mut w = Warnings::default();
    let p = Path::new("user");
    let mut r = read(100, 10000);
    r.provider = Provider::Codex;
    r.codex_plan = Some("pro".into());
    w.observe(p, &r, 1, false);
    r.week.as_mut().unwrap().pct = 2;
    for t in [2, 61, 1803] {
        assert!(w.observe(p, &r, t, false).is_empty());
    }
    r.week.as_mut().unwrap().pct = 100;
    w.observe(p, &r, 1804, false);
    r.week.as_mut().unwrap().pct = 1;
    w.observe(p, &r, 1805, false);
    r.codex_plan = Some("plus".into());
    assert!(w.observe(p, &r, 1866, false).is_empty());
}
#[test]
fn simultaneous_reset_consolidated() {
    let log = schedule("all", true);
    println!("{log:?}");
    assert_eq!(log.iter().filter(|s| s.contains("back")).count(), 1);
}

#[test]
fn quota_alert_matches_new_tile() {
    let log = schedule("all", false);
    let back = log.iter().position(|e| e.contains("back week")).unwrap();
    let fresh = log.iter().position(|e| e.contains("Some(0)")).unwrap();
    assert!(fresh < back, "still showing 100 percent used at reset alert: {log:?}");
}
#[test]
fn invalid_archive_still_shows_known_usage() {
    let d = dir("archive");
    let p = d.join("sessions");
    fs::create_dir_all(&p).unwrap();
    let payload = json!({"type":"event_msg","timestamp":Local::now().to_rfc3339(),"payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":12,"output_tokens":1,"cached_input_tokens":0}}}});
    fs::write(p.join("rollout-1.jsonl"), format!("{payload}\n")).unwrap();
    let get = || cost::scan(&d, true, &d.join("cache"), Local::now(), None).map(|o| o.unwrap().month.tokens);
    assert_eq!(get().unwrap(), 13);
    fs::write(p.join("rollout-2.jsonl.zst"), b"\x28\xb5\x2f\xfd\x01").unwrap();
    assert_eq!(get().unwrap(), 13);
    let partial = cost::scan(&d, true, &d.join("cache"), Local::now(), None).unwrap().unwrap();
    assert!(partial.partial && partial.top_model.is_none());
    fs::remove_file(p.join("rollout-1.jsonl")).unwrap();
    assert!(cost::scan(&d, true, &d.join("cache"), Local::now(), None).unwrap().is_none());
    fs::remove_dir_all(d).unwrap();
}
#[test]
fn independent_stream_reconciliation() {
    let d = dir("stream");
    let p = d.join("projects");
    fs::create_dir_all(&p).unwrap();
    fs::write(p.join("a.jsonl"), claude("r", 10, true)).unwrap();
    fs::write(p.join("b.jsonl"), format!("{}{}", claude("r", 20, false), claude("r", 30, true))).unwrap();
    let r = cost::scan(&d, false, &d.join("cache"), Local::now(), None).unwrap().unwrap();
    assert_eq!(r.month.tokens, 10);
    fs::remove_dir_all(d).unwrap();
}
