//! Drive AppKit on its main thread. User actions wake the tray immediately.
//! The periodic tick picks up daemon snapshots and cross-process commands.
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

pub(super) type Tick = Box<dyn FnMut() -> bool>;
pub(super) type OnQuit = Box<dyn FnOnce()>;

static QUEUED: AtomicBool = AtomicBool::new(false);
/// Turns of the main thread, for the watchdog.
static TURNS: AtomicU64 = AtomicU64::new(0);

pub(super) fn turns() -> u64 {
    TURNS.load(Ordering::Relaxed)
}

unsafe extern "C" {
    fn md_listen_commands(wake: extern "C" fn()) -> i32;
    fn md_stop_commands(token: i32);
}

pub(super) extern "C" fn wake() {
    if !QUEUED.swap(true, Ordering::AcqRel) {
        dispatch2::DispatchQueue::main().exec_async(|| {
            QUEUED.store(false, Ordering::Release);
            objc2::rc::autoreleasepool(|_| step());
        });
    }
}

thread_local! {
    static STATE: RefCell<Option<(Tick, OnQuit)>> = const { RefCell::new(None) };
}

fn step() {
    TURNS.fetch_add(1, Ordering::Relaxed);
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

pub(super) fn run(tick: Tick, on_quit: OnQuit) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

    let mtm = MainThreadMarker::new().expect("tray runs on the main thread");
    // SAFETY: wake is a static callback and the registration is removed
    // before shutdown. A missed notification costs at most one idle tick.
    let token = unsafe { md_listen_commands(wake) };
    let quit = Box::new(move || {
        unsafe { md_stop_commands(token) };
        on_quit();
    });
    STATE.with(|s| *s.borrow_mut() = Some((tick, quit)));
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    wake();
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(1));
        wake();
    });
    app.run();
}
