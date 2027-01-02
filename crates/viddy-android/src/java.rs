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

/// Tells the player's FFmpeg where the motion filter is: in the app's folder for
/// libraries, wherever Android put that. False if it can't be loaded.
pub(crate) fn find_motion_filter() -> bool {
    // SAFETY: it is the app's own, and stays loaded; `info` is filled in where
    // dladdr says so. No other thread of the engine runs yet.
    unsafe {
        let lib = libc::dlopen(c"libviddy_motion.so".as_ptr(), libc::RTLD_NOW);
        let f = if lib.is_null() {
            std::ptr::null_mut()
        } else {
            libc::dlsym(lib, c"f0r_construct".as_ptr())
        };
        let mut info: libc::Dl_info = std::mem::zeroed();
        if f.is_null() || libc::dladdr(f, &mut info) == 0 || info.dli_fname.is_null() {
            log::error!("the motion filter can't be loaded");
            return false;
        }
        let file = std::ffi::CStr::from_ptr(info.dli_fname).to_string_lossy();
        let Some(folder) = std::path::Path::new(&*file).parent().filter(|f| f.is_dir()) else {
            log::error!("the motion filter is not in a folder: {file}");
            return false;
        };
        std::env::set_var("FREI0R_PATH", folder);
        true
    }
}

/// A Surface that is held: mpv takes the Java object, Viddy's own drawing the
/// window it is.
struct Held {
    surface: GlobalRef,
    window: *mut c_void,
}

#[link(name = "android")]
extern "C" {
    fn ANativeWindow_fromSurface(
        env: *mut jni::sys::JNIEnv,
        surface: jni::sys::jobject,
    ) -> *mut c_void;
    fn ANativeWindow_release(window: *mut c_void);
}

/// A hold on a Surface, which the video is drawn on; to be let go with
/// `release`.
#[no_mangle]
pub extern "system" fn Java_io_github_singularity098_viddy_Native_hold(
    env: JNIEnv,
    _this: JObject,
    surface: JObject,
) -> jlong {
    // SAFETY: both are this call's.
    let window = unsafe { ANativeWindow_fromSurface(env.get_raw(), surface.as_raw()) };
    match env.new_global_ref(surface) {
        Ok(surface) => Box::into_raw(Box::new(Held { surface, window })) as jlong,
        Err(e) => {
            log::error!("the surface can't be held: {e}");
            if !window.is_null() {
                // SAFETY: taken above, and not used.
                unsafe { ANativeWindow_release(window) };
            }
            0
        }
    }
}

/// The reference itself, as mpv wants it, and the window.
pub(crate) fn raw(held: i64) -> (i64, *mut c_void) {
    if held == 0 {
        return (0, std::ptr::null_mut());
    }
    // SAFETY: made by `hold`, and not released yet.
    let h = unsafe { &*(held as *const Held) };
    (h.surface.as_obj().as_raw() as i64, h.window)
}

#[no_mangle]
pub extern "system" fn Java_io_github_singularity098_viddy_Native_release(
    _env: JNIEnv,
    _this: JObject,
    held: jlong,
) {
    if held != 0 {
        // SAFETY: made by `hold`; Kotlin releases each one once.
        let h = unsafe { Box::from_raw(held as *mut Held) };
        if !h.window.is_null() {
            // SAFETY: taken by `hold`.
            unsafe { ANativeWindow_release(h.window) };
        }
    }
}
