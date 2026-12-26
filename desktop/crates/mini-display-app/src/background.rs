//! Long work nobody is waiting for.

extern "C" {
    fn pthread_set_qos_class_self_np(class: u32, relative: i32) -> i32;
}
/// `QOS_CLASS_UTILITY` in `sys/qos.h`.
const UTILITY: u32 = 0x11;

/// Run `work` on a thread of its own that yields the processor and disk to
/// anything the user is waiting for.
pub(crate) fn run<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let thread = std::thread::spawn(move || {
        // SAFETY: changes only the calling thread's scheduling class.
        unsafe { pthread_set_qos_class_self_np(UTILITY, 0) };
        work()
    });
    thread.join().unwrap_or_else(|e| std::panic::resume_unwind(e))
}
