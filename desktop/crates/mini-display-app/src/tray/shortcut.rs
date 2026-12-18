//! Register just the chosen chord with the macOS event dispatcher. No keyboard monitoring.
use std::{
    cell::RefCell,
    ffi::c_void,
    ptr::null_mut,
    sync::atomic::{AtomicBool, Ordering},
};
type Handle = *mut c_void;
#[repr(C)]
#[derive(Clone, Copy)]
struct Pair {
    first: u32,
    second: u32,
}
#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn GetApplicationEventTarget() -> Handle;
    fn InstallEventHandler(
        target: Handle,
        handler: extern "C" fn(Handle, Handle, Handle) -> i32,
        n: u32,
        events: *const Pair,
        user: Handle,
        out: *mut Handle,
    ) -> i32;
    fn RegisterEventHotKey(code: u32, modifiers: u32, id: Pair, target: Handle, options: u32, out: *mut Handle) -> i32;
    fn UnregisterEventHotKey(key: Handle) -> i32;
}
static OPEN: AtomicBool = AtomicBool::new(false);
extern "C" fn pressed(_: Handle, _: Handle, _: Handle) -> i32 {
    OPEN.store(true, Ordering::Release);
    super::event_loop::wake();
    0
}
#[derive(Default)]
struct Key {
    letter: String,
    hot: Handle,
    handler: Handle,
}
thread_local! {static KEY:RefCell<Key>=RefCell::new(Key::default());}
const CODES: [u32; 26] = [0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6];
impl Key {
    fn change(&mut self, letter: &str) -> bool {
        if self.letter == letter {
            return letter.is_empty() || !self.hot.is_null();
        }
        self.letter = letter.to_owned();
        // SAFETY: the event loop invokes us on the AppKit main thread. The callback
        // is static, holds no context and leaves opening the menu to the next tick.
        unsafe {
            if !self.hot.is_null() {
                UnregisterEventHotKey(self.hot);
                self.hot = null_mut();
            }
            let Some(code) =
                letter.as_bytes().first().filter(|k| k.is_ascii_uppercase()).map(|k| CODES[(k - b'A') as usize])
            else {
                return letter.is_empty();
            };
            let target = GetApplicationEventTarget();
            let keypress = Pair { first: u32::from_be_bytes(*b"keyb"), second: 5 };
            if self.handler.is_null()
                && InstallEventHandler(target, pressed, 1, &keypress, null_mut(), &mut self.handler) != 0
            {
                return false;
            }
            let id = Pair { first: u32::from_be_bytes(*b"MiDi"), second: 1 };
            RegisterEventHotKey(code, (1 << 8) | (1 << 11), id, target, 0, &mut self.hot) == 0
        }
    }
}
pub(super) fn tick(letter: &str, icon: &tray_icon::TrayIcon, root: &std::path::Path) {
    KEY.with_borrow_mut(|key| {
        if key.letter != letter {
            let failure = root.join("menu-key-busy");
            if key.change(letter) {
                let _ = std::fs::remove_file(failure);
            } else {
                let _ = std::fs::write(failure, letter);
            }
        }
    });
    if OPEN.swap(false, Ordering::AcqRel) {
        if let (Some(item), Some(mtm)) = (icon.ns_status_item(), objc2::MainThreadMarker::new()) {
            if let Some(button) = item.button(mtm) {
                // SAFETY: the status button belongs to this tray on the main thread.
                unsafe { button.performClick(None) };
            }
        }
    }
}
