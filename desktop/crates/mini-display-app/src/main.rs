//! `mini-display`: the desktop companion.
//!
//! - no arguments: the tray app (daemon + tray icon; the app window runs as
//!   a `--window` child process).
//! - `--daemon`: headless (no window, no tray) for servers and CI.
//! - `--window [PAGE]`: the app window (one per user; a second call switches
//!   the open one to PAGE).
//! - `keep-awake-guard`: the tray app's own child, never run by hand
//!   (`keep_awake::guard_main`).

use mini_display_app::{daemon, logger, tray, ui, Page};
use mini_display_core::Paths;

const USAGE: &str = "\
Mini Display — Claude and Codex usage on your desk

USAGE:
    mini-display [OPTIONS]

With no options, runs the tray app: usage updates plus a tray icon (or the app
window on desktops without a tray).

OPTIONS:
    --daemon          Run headless: poll usage, follow hooks, send updates to the board
    --window [PAGE]   Open the app window on a page: waiting, overview (default), device,
                      accounts or settings
    --board-software  Show the verified board software bundled with this build
    wifi-scan         Count Wi-Fi networks visible to the board over Bluetooth
    wifi-setup SSID POSIX_TZ    Send Wi-Fi setup via the tray app (password on stdin)
    wifi-forget       Remove Wi-Fi from the board and Mac
    wifi-update IMAGE.bin mini-X.Y.Z   Install a local build on the paired Wi-Fi board
    preview-sound N   Preview sound 1–9 on the Mac and connected board
    --once            Poll /usage for every account once, print the payload, exit (no BLE)
    --ports           List attached Espressif USB ports
    --info PORT       Ask the firmware on PORT for its env/version
    hook MODE [event] Claude Code hook (MODE: alert, clear or event); reads the
                      hook JSON on stdin, prints nothing, always exits 0
    -V, --version
    -h, --help

ENVIRONMENT:
    MINI_DISPLAY_LOG       error|warn|info|debug (default info)
    MINI_DISPLAY_NO_TRAY   1 = show the app window instead of a tray icon
    POLL_INTERVAL        default poll interval (the config file overrides it)
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Claude Code runs this on every hook event: no console, no logger, no
    // GPUI, no tray; read stdin, write a file, exit 0.
    if args.first().map(String::as_str) == Some("hook") {
        std::process::exit(mini_display_app::hooks::main(&args[1..]));
    }
    if let [cmd, port] = args.as_slice() {
        if cmd == "--install-worker" {
            std::process::exit(mini_display_app::usb_install::worker(port));
        }
    }
    let paths = Paths::for_user();
    // The tray app's own child (keep_awake's guard): no console, no logger;
    // it waits on stdin and exits.
    if args.first().map(String::as_str) == Some(mini_display_app::keep_awake::GUARD_ARG) {
        std::process::exit(mini_display_app::keep_awake::guard_main(&paths, args.get(1).map(String::as_str)));
    }
    let fresh_install = paths.first_install();
    if let Err(err) = paths.import_legacy() {
        eprintln!("Could not import old settings: {err}");
    }
    if args.is_empty() {
        logger::init_with_file(&paths.state_dir.join("daemon.log"));
        if let Ok(exe) = mini_display_core::launch::stable_launch_path() {
            if exe.starts_with("/Applications/Mini Display.app/Contents/MacOS") {
                if let Err(e) = mini_display_core::autostart::migrate_enabled(&paths.home, &exe) {
                    log::warn!("Couldn’t refresh the existing login entry. {e}");
                }
                if fresh_install {
                    if let Err(e) = mini_display_core::autostart::first_run(&paths.home, &paths.state_dir, &exe) {
                        log::warn!("Couldn't save Open at login. {e}");
                    }
                }
            }
        }
        std::process::exit(tray::run(paths));
    }
    logger::init();
    let code = match args[0].as_str() {
        "--daemon" => run_daemon(paths),
        "--window" => {
            let opt = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
            // `--tab` is the old settings-window flag; it names a page too.
            let name = opt("--tab").or_else(|| args.get(1).filter(|a| !a.starts_with("--")).cloned());
            match name.as_deref().map(Page::parse) {
                Some(None) => {
                    eprintln!("--window needs a page such as waiting, overview, device, accounts or settings");
                    2
                }
                page => ui::run(page.flatten(), paths),
            }
        }
        "wifi-update" => match mini_display_app::wifi_update::command(&paths, &args) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        },
        "preview-sound" => match args
            .get(1)
            .and_then(|s| s.parse::<u8>().ok())
            .filter(|n| (1..=mini_display_core::config::SOUND_LAST).contains(n))
        {
            Some(n) if mini_display_app::preview::play(&paths.state_dir, n, None).is_ok() => 0,
            _ => {
                eprintln!("Choose a sound from 1 through 9 with the tray app running");
                2
            }
        },
        "wifi-scan" | "wifi-setup" | "wifi-forget" => match mini_display_ble::wifi::command(&paths.state_dir, &args) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        },
        "--once" => daemon::once(&paths),
        "--ports" => {
            for p in mini_display_flash::device::list_ports() {
                println!("{}  {:04x}:{:04x}  {}", p.path, p.vid, p.pid, p.serial_number.unwrap_or_default());
            }
            0
        }
        "--info" => match args.get(1) {
            Some(port)
                if mini_display_app::usb_install::selected_port(
                    mini_display_app::ipc::read_status(&paths).and_then(|s| s.board_id).as_deref(),
                )
                .is_none_or(|p| p.path != *port) =>
            {
                eprintln!("Cannot identify this port as your Mini Display.");
                1
            }
            Some(port) => match mini_display_flash::device::probe_info(port, std::time::Duration::from_secs(2)) {
                Ok(Some(i)) => {
                    println!("env={} ver={} rev={} link={}", i.env, i.ver, i.rev, i.link);
                    0
                }
                Ok(None) => {
                    eprintln!("No firmware reply. Check USB and whether the board supports the info command.");
                    1
                }
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            },
            None => {
                eprintln!("--info needs a port");
                2
            }
        },
        "--board-software" => {
            if let Some(image) = mini_display_app::board_software::bundled() {
                println!(
                    "{} {} {} bytes sha256 {}",
                    image.env(),
                    image.version(),
                    image.merged().len(),
                    image.sha256()
                );
                0
            } else {
                eprintln!("{}", mini_display_app::board_software::MISSING);
                1
            }
        }
        "-V" | "--version" => {
            println!("Mini Display {}", mini_display_app::version());
            0
        }
        "-h" | "--help" => {
            print!("{USAGE}");
            0
        }
        other => {
            eprintln!("unknown option {other}\n\n{USAGE}");
            2
        }
    };
    std::process::exit(code);
}

fn run_daemon(paths: Paths) -> i32 {
    let _lock = match mini_display_app::ipc::acquire_instance_lock(&paths) {
        Ok(Some(f)) => Some(f),
        Ok(None) => {
            eprintln!("Mini Display is already running (tray app or --daemon); not starting a second daemon");
            return 1;
        }
        Err(e) => {
            log::warn!("instance lock unavailable ({e}); continuing");
            None
        }
    };
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("runtime: {e}");
            return 1;
        }
    };
    rt.block_on(async move {
        log::info!("=== Mini Display daemon {} ===", mini_display_app::version());
        let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let (st_tx, _st_rx) = tokio::sync::watch::channel(daemon::Status::default());
        tokio::spawn(async move {
            shutdown_signal().await;
            let _ = cmd_tx.send(daemon::Command::Shutdown);
        });
        daemon::run(paths, cmd_rx, st_tx).await;
    });
    0
}

async fn shutdown_signal() {
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = match signal(SignalKind::terminate()) {
            Ok(s) => s,
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
                return;
            }
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
}
