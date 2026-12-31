//! What has to go through JNI itself: UniFFI can't pass Java objects.

use jni::objects::{GlobalRef, JObject};
use jni::sys::jlong;
use jni::JNIEnv;
use std::ffi::c_void;

/// FFmpeg decodes with Android's MediaCodec through Java: it needs the VM.
#[no_mangle]
pub extern "system" fn Java_io_github_singularity098_viddy_Native_init(
    env: JNIEnv,
    _this: JObject,
) {
    let Ok(vm) = env.get_java_vm() else { return };
    // SAFETY: the library is the one mpv links to, loaded for good, and the
    // function has this signature.
    unsafe {
        let lib = libc::dlopen(c"libavcodec.so".as_ptr(), libc::RTLD_NOW);
        let f = if lib.is_null() {
            std::ptr::null_mut()
        } else {
            libc::dlsym(lib, c"av_jni_set_java_vm".as_ptr())
        };
        if f.is_null() {
            log::error!("no hardware decoding: FFmpeg's libavcodec was not found");
            return;
        }
        let f: extern "C" fn(*mut c_void, *mut c_void) -> i32 = std::mem::transmute(f);
        f(vm.get_java_vm_pointer().cast(), std::ptr::null_mut());
    }
}

/// A global reference to a Surface, which mpv draws on; to be let go with
/// `release`.
#[no_mangle]
pub extern "system" fn Java_io_github_singularity098_viddy_Native_hold(
    env: JNIEnv,
    _this: JObject,
    surface: JObject,
) -> jlong {
    match env.new_global_ref(surface) {
        Ok(g) => Box::into_raw(Box::new(g)) as jlong,
        Err(e) => {
            log::error!("the surface can't be held: {e}");
            0
        }
    }
}

/// The reference itself, as mpv wants it.
pub(crate) fn raw(held: i64) -> i64 {
    if held == 0 {
        return 0;
    }
    // SAFETY: made by `hold`, and not released yet.
    let g = unsafe { &*(held as *const GlobalRef) };
    g.as_obj().as_raw() as i64
}

#[no_mangle]
pub extern "system" fn Java_io_github_singularity098_viddy_Native_release(
    _env: JNIEnv,
    _this: JObject,
    held: jlong,
) {
    if held != 0 {
        // SAFETY: made by `hold`; Kotlin releases each one once.
        drop(unsafe { Box::from_raw(held as *mut GlobalRef) });
    }
}
