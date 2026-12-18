//! Sample awake displays, preferring the built-in panel. None means hold the last step.

pub(crate) fn step() -> Option<u8> {
    use std::ffi::{c_char, c_void};
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGGetActiveDisplayList(n: u32, ids: *mut u32, used: *mut u32) -> i32;
        fn CGDisplayIsBuiltin(id: u32) -> u32;
        fn CGDisplayIsAsleep(id: u32) -> u32;
    }
    unsafe extern "C" {
        fn dlopen(path: *const c_char, flags: i32) -> *mut c_void;
        fn dlsym(lib: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlclose(lib: *mut c_void) -> i32;
    }
    let mut displays = [0u32; 16];
    let mut n = 0;
    // SAFETY: bounded list and initialized out-parameters. The optional
    // DisplayServices entry point is used only while its image is loaded.
    unsafe {
        if CGGetActiveDisplayList(16, displays.as_mut_ptr(), &mut n) != 0 {
            return None;
        }
        let displays = &mut displays[..n as usize];
        displays.sort_by_key(|id| CGDisplayIsBuiltin(*id) == 0);
        let lib = dlopen(c"/System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices".as_ptr(), 1);
        if lib.is_null() {
            return None;
        }
        let ptr = dlsym(lib, c"DisplayServicesGetBrightness".as_ptr());
        let mut result = None;
        if !ptr.is_null() {
            let read: unsafe extern "C" fn(u32, *mut f32) -> i32 = std::mem::transmute(ptr);
            result = displays.iter().find_map(|&id| {
                let mut v = -1.;
                if CGDisplayIsAsleep(id) == 0 && read(id, &mut v) == 0 {
                    to_step(v)
                } else {
                    None
                }
            });
        }
        dlclose(lib);
        result
    }
}

fn to_step(v: f32) -> Option<u8> {
    (0.0..=1.0).contains(&v).then(|| (v * 9.).round() as u8)
}
#[cfg(test)]
mod tests {
    #[test]
    fn bounds() {
        use super::to_step;
        assert_eq!(
            [to_step(0.), to_step(0.5), to_step(1.), to_step(-1.), to_step(f32::NAN)],
            [Some(0), Some(5), Some(9), None, None]
        );
    }
}
