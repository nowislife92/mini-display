//! Renders the macOS tray menu's header for a few made-up states, in light
//! and dark mode, as PNGs (the header is drawn by AppKit, so this is the way
//! to review it without opening the menu). First it builds a muda menu the
//! way the tray does: a few native items and a submenu (like "Show on
//! device") appended, then the panel put in around them, and checks the
//! NSMenu came out as the panel's body, those items, then its footer.
//!
//! `cargo run -p clawdmeter-app --example tray_header -- <out dir>`

#[cfg(target_os = "macos")]
fn main() {
    use clawdmeter_app::ipc::StatusSnapshot;
    use clawdmeter_app::tray::header::Header;
    use clawdmeter_app::tray::mac_menu::MenuHeader;

    let out = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    std::fs::create_dir_all(&out).expect("out dir");
    let mtm = objc2::MainThreadMarker::new().expect("main thread");
    let _app = objc2_app_kit::NSApplication::sharedApplication(mtm);
    {
        use tray_icon::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
        let menu = Menu::new();
        let (a, b, c) = (
            MenuItem::new("Refresh usage", true, None),
            CheckMenuItem::new("Chime on this computer", true, false, None),
            MenuItem::new("Quit Clawdmeter", true, None),
        );
        let device = Submenu::with_id("device", "Show on device", true);
        let auto = CheckMenuItem::with_id("device-auto", "Most recent", true, true, None);
        let one = CheckMenuItem::with_id("device-0", "~/.claude", true, false, None);
        device.append_items(&[&auto, &one]).expect("submenu");
        menu.append_items(&[&a, &b, &PredefinedMenuItem::separator(), &c, &device]).expect("append");
        let _header = MenuHeader::install(&menu);
        let ns = clawdmeter_app::tray::mac_menu::ns_menu(&menu);
        let item = |i| ns.itemAtIndex(i).expect("item");
        assert_eq!(ns.numberOfItems(), 7, "the panel's body, the five appended, its footer");
        assert!(item(0).view().is_some(), "the body is the first item");
        assert_eq!(item(1).title().to_string(), "Refresh usage");
        assert_eq!(item(4).title().to_string(), "Quit Clawdmeter");
        assert_eq!(item(5).title().to_string(), "Show on device");
        assert_eq!(item(5).submenu().expect("a submenu").numberOfItems(), 2);
        assert!(item(6).view().is_some(), "the footer is the last item");
        println!("menu: body, {} items, footer", ns.numberOfItems() - 2);
    }
    use clawdmeter_app::ipc::{AccountRowSnap, ChatSnap};
    let now = clawdmeter_core::unix_now();
    let account = |label: &str, pct, expected, in_use| AccountRowSnap {
        folder: format!("/Users/you/.{}", label.to_lowercase()),
        label: label.into(),
        pct,
        expected,
        in_use,
        ..Default::default()
    };
    let chat = |ep: &str, project: &str, workspace: &str, title: &str, ago: i64| ChatSnap {
        episode: ep.into(),
        project: project.into(),
        workspace: workspace.into(),
        title: title.into(),
        since: now - ago,
        hidden: false,
    };
    let base = StatusSnapshot {
        link: "connected".into(),
        tray: "Connected".into(),
        device_env: Some("waveshare_amoled_216".into()),
        account: Some("/Users/you/.claude".into()),
        read_at: Some(now - 60),
        desk: Some("phone".into()),
        accounts: vec![
            account("Personal", Some(91), Some(80), false),
            account("Work", Some(89), Some(38), false),
            account("Dev", Some(100), Some(52), true),
            account("Codex", Some(0), Some(30), false),
        ],
        ..Default::default()
    };
    let three = vec![
        chat("a1b2c3d4", "Nowislife_Fitness_App", "dev", "Bugs & Testing", 120),
        chat("b2c3d4e5", "Mini Display", "", "Display", 10),
        chat("c3d4e5f6", "Website", "main", "Copy review", 30),
    ];
    let states = [
        ("normal", base.clone()),
        ("waiting", StatusSnapshot { chats: three.clone(), ..base.clone() }),
        (
            "disconnected",
            StatusSnapshot {
                link: "searching".into(),
                tray: "Searching".into(),
                chats: three[..1].to_vec(),
                ..base.clone()
            },
        ),
        ("desk-pending", StatusSnapshot { desk: Some("away".into()), desk_pending: true, ..base.clone() }),
        ("desk-down", StatusSnapshot { desk: None, ..base.clone() }),
        (
            "no-data",
            StatusSnapshot {
                link: "searching".into(),
                tray: "Searching".into(),
                account: None,
                read_at: None,
                ..Default::default()
            },
        ),
    ];
    for (name, snap) in states {
        for dark in [false, true] {
            let menu = tray_icon::menu::Menu::new();
            let header = MenuHeader::install(&menu);
            let refresh = clawdmeter_app::ui::overview::refresh_state(&snap, false, now);
            let mut h = Header::new(&snap, true, refresh, now);
            if name == "waiting" {
                h.update = Some(clawdmeter_app::tray::Update::App("v1.9.0".into()));
            }
            let png = header.preview_png(&h, dark).expect("render");
            let path = out.join(format!("{name}-{}.png", if dark { "dark" } else { "light" }));
            std::fs::write(&path, png).expect("write");
            println!("{}", path.display());
        }
    }
    // The menu bar glyph's four faces, as raw template alpha on white.
    for (connected, waiting) in [(true, false), (true, true), (false, false), (false, true)] {
        let px = clawdmeter_app::tray::mac_menu::GLYPH_PX;
        let rgba = clawdmeter_app::tray::mac_menu::glyph_rgba(connected, waiting);
        let mut on_white = Vec::with_capacity(rgba.len());
        for p in rgba.chunks(4) {
            let v = 255 - p[3];
            on_white.extend_from_slice(&[v, v, v, 255]);
        }
        let path = out.join(format!(
            "glyph-{}-{}.png",
            if connected { "on" } else { "off" },
            if waiting { "dot" } else { "plain" }
        ));
        let file = std::fs::File::create(&path).expect("glyph file");
        let mut enc = png::Encoder::new(file, px, px);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().and_then(|mut w| w.write_image_data(&on_white)).expect("glyph png");
        println!("{}", path.display());
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("The drawn tray header is macOS only.");
}
