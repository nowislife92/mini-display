//! Sample only an awake, built-in display. Missing hardware or API means daylight.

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
        let id =
            displays.into_iter().take(n as usize).find(|&d| CGDisplayIsBuiltin(d) != 0 && CGDisplayIsAsleep(d) == 0)?;
        let lib = dlopen(c"/System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices".as_ptr(), 1);
        if lib.is_null() {
            return None;
        }
        let ptr = dlsym(lib, c"DisplayServicesGetBrightness".as_ptr());
        let mut v = -1.;
        if !ptr.is_null() {
            let read: unsafe extern "C" fn(u32, *mut f32) -> i32 = std::mem::transmute(ptr);
            if read(id, &mut v) != 0 {
                v = -1.;
            }
        }
        dlclose(lib);
        to_step(v)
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
