//! Native regression test for the panel's AppKit object lifetime. No daemon,
//! settings, system shortcuts, board or visible panel are needed.
use mini_display_app::{
    ipc::{AccountRowSnap, ChatSnap, StatusSnapshot},
    tray::{
        header::Header,
        mac_menu::{self, Action, MenuHeader},
    },
    ui::overview::RefreshState,
    Page,
};
use objc2::{
    msg_send,
    rc::{autoreleasepool, Retained},
    sel, MainThreadMarker,
};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSButton, NSTextField, NSView};
use tray_icon::TrayIconBuilder;

fn controls(view: &NSView) -> Vec<usize> {
    let mut ids: Vec<_> = view.subviews().iter().map(|v| Retained::as_ptr(&v) as usize).collect();
    ids.sort_unstable();
    ids
}

fn main() {
    let mtm = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let tray = TrayIconBuilder::new().with_id("tray-lifetime-test").build().unwrap();
    let item = tray.ns_status_item().unwrap();
    item.setVisible(false);
    let mut panel = MenuHeader::install(&tray);
    let target = item.button(mtm).unwrap().target().unwrap();
    // SAFETY: install connects this anchor to MDStatusPanel. The panel owns
    // these two views. Invoke the same first-draw path as a status click.
    let (body, foot): (Retained<NSView>, Retained<NSView>) =
        unsafe { (msg_send![&*target, body], msg_send![&*target, foot]) };
    let prepare = || unsafe {
        let _: () = msg_send![&*body, preparePanel: &*target, footer: &*foot];
    };
    let mut s = StatusSnapshot {
        accounts: vec![AccountRowSnap { folder: "/test".into(), label: "Studio".into(), ..Default::default() }],
        ..Default::default()
    };
    let snapshot = |s: &StatusSnapshot| {
        let mut h = Header::new(s, RefreshState::Ready, 1000, true);
        h.focus_on(Some(h.rows[0].page));
        h
    };
    for i in 1..=50 {
        s.accounts[0].pct = Some(i);
        panel.update(&snapshot(&s));
    }
    assert!(body.subviews().is_empty(), "a closed panel mounted controls");
    prepare();
    assert!(body
        .subviews()
        .iter()
        .any(|v| v.downcast_ref::<NSTextField>().is_some_and(|t| t.stringValue().to_string().contains("50%"))));
    s.chats.push(ChatSnap { title: "Waiting".into(), ..Default::default() });
    s.desk = Some("here".into());
    panel.update(&snapshot(&s));
    prepare();
    let slots = (controls(&body), controls(&foot));
    // Warm both layouts. A stable control count alone would miss the leak
    // if every update discarded the old controls and allocated new ones.
    for n in 0..24 {
        autoreleasepool(|_| {
            let waiting = n % 2 != 0;
            s.chats[0].hidden = !waiting;
            s.accounts[0].pct = Some(n + 2);
            s.desk = waiting.then(|| "phone".to_owned());
            panel.update(&snapshot(&s));
            prepare();
            assert_eq!((controls(&body), controls(&foot)), slots);
            let mut actions = Vec::new();
            for v in body.subviews().iter() {
                if let Some(button) = v.downcast_ref::<NSButton>() {
                    if v.isHidden() {
                        assert!(!button.isEnabled() && button.action().is_none());
                    } else {
                        actions.push(button.action().unwrap());
                        if n == 0 {
                            // SAFETY: the visible control still targets its live parent.
                            unsafe { button.performClick(None) };
                        }
                    }
                }
            }
            let profile = sel!(profile:);
            assert_eq!(actions, if waiting { vec![sel!(orca:), profile] } else { vec![profile] });
        });
    }
    assert_eq!(mac_menu::take_actions(), [Action::Profile(Page::detail("/test"))]);

    // A hidden launch still receives status item clicks. AppKit can give a
    // suppressed panel keyboard focus, so check visibility, not just focus.
    // Keep this test's window transparent and dismiss it in the same turn.
    app.hide(None);
    assert!(app.isHidden());
    let button = item.button(mtm).unwrap();
    // SAFETY: the button targets our live MDStatusPanel on the main thread.
    unsafe {
        let _: () = msg_send![&*target, setAlphaValue: 0.0_f64];
        button.performClick(None);
        let visible: bool = msg_send![&*target, isVisible];
        assert!(visible, "a hidden launch suppressed the menu panel");
        assert!(app.isHidden(), "opening a menu must not unhide the app");
        button.performClick(None);
        let visible: bool = msg_send![&*target, isVisible];
        assert!(!visible, "the second click must dismiss the panel");
    }
    println!("Tray panel passed first draw, control reuse, rebound click and hidden launch checks.");
}
