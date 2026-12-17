//! The main-thread loop the tray icon needs, calling `tick` about every
//! 200 ms until it returns false, then `on_quit`.
//!
//! The accessory application has no Dock icon. A GCD timer dispatches to the main queue.

use std::time::Duration;

pub(super) type Tick = Box<dyn FnMut() -> bool>;
pub(super) type OnQuit = Box<dyn FnOnce()>;

const INTERVAL: Duration = Duration::from_millis(200);

pub(super) fn run(tick: Tick, on_quit: OnQuit) {
    use std::cell::RefCell;

    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

    thread_local! {
        static STATE: RefCell<Option<(Tick, OnQuit)>> = const { RefCell::new(None) };
    }

    fn step() {
        let quit = STATE.with(|s| {
            let mut s = s.borrow_mut();
            let keep_going = match s.as_mut() {
                Some((tick, _)) => tick(),
                None => return None,
            };
            if keep_going {
                None
            } else {
                s.take().map(|(_, q)| q)
            }
        });
        if let Some(q) = quit {
            q();
            std::process::exit(0);
        }
    }

    let mtm = MainThreadMarker::new().expect("tray runs on the main thread");
    STATE.with(|s| *s.borrow_mut() = Some((tick, on_quit)));
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    std::thread::spawn(|| loop {
        std::thread::sleep(INTERVAL);
        dispatch2::DispatchQueue::main().exec_async(step);
    });
    app.run();
}
