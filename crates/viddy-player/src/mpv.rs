//! The little of libmpv's C interface that is used, loaded while running:
//! from the package, or the system's.

#![allow(non_camel_case_types)]

use anyhow::{Context, Result};
use std::ffi::{c_char, c_int, c_ulong, c_void, CStr, CString};
#[cfg(not(target_os = "android"))]
use std::path::Path;
use std::sync::OnceLock;

pub type Handle = *mut c_void;
pub type RenderCtx = *mut c_void;

pub const FORMAT_STRING: c_int = 1;
#[cfg(target_os = "android")]
pub const FORMAT_INT64: c_int = 4;

pub const EVENT_SHUTDOWN: c_int = 1;
pub const EVENT_LOG_MESSAGE: c_int = 2;
pub const EVENT_GET_PROPERTY_REPLY: c_int = 3;
pub const EVENT_COMMAND_REPLY: c_int = 5;
pub const EVENT_SET_PROPERTY_REPLY: c_int = 4;
pub const EVENT_END_FILE: c_int = 7;
pub const EVENT_FILE_LOADED: c_int = 8;
pub const EVENT_PROPERTY_CHANGE: c_int = 22;
pub const EVENT_HOOK: c_int = 25;

#[repr(C)]
pub struct Event {
    pub id: c_int,
    pub error: c_int,
    pub userdata: u64,
    pub data: *mut c_void,
}
#[repr(C)]
pub struct EventProperty {
    pub name: *const c_char,
    pub format: c_int,
    pub data: *mut c_void,
}
#[repr(C)]
pub struct EventEndFile {
    pub reason: c_int,
    pub error: c_int,
}
#[repr(C)]
pub struct EventHook {
    pub name: *const c_char,
    pub id: u64,
}
#[repr(C)]
pub struct EventLog {
    pub prefix: *const c_char,
    pub level: *const c_char,
    pub text: *const c_char,
    pub log_level: c_int,
}

#[repr(C)]
pub struct RenderParam {
    pub kind: c_int,
    pub data: *mut c_void,
}
pub const PARAM_API_TYPE: c_int = 1;
pub const PARAM_GL_INIT: c_int = 2;
pub const PARAM_GL_FBO: c_int = 3;
pub const PARAM_FLIP_Y: c_int = 4;
pub const PARAM_BLOCK: c_int = 12;
pub const PARAM_DRM: c_int = 16;
#[repr(C)]
pub struct GlInit {
    pub get_proc_address: extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    pub ctx: *mut c_void,
}
#[repr(C)]
pub struct GlFbo {
    pub fbo: c_int,
    pub w: c_int,
    pub h: c_int,
    pub internal_format: c_int,
}
#[repr(C)]
pub struct DrmParams {
    pub fd: c_int,
    pub crtc_id: c_int,
    pub connector_id: c_int,
    pub request: *mut *mut c_void,
    pub render_fd: c_int,
}

type Callback = Option<extern "C" fn(*mut c_void)>;

macro_rules! api {
    ($($name:ident: fn($($a:ty),*) $(-> $r:ty)?;)*) => {
        #[allow(dead_code)]
        pub struct Api { $(pub $name: unsafe extern "C" fn($($a),*) $(-> $r)?,)* }
        impl Api {
            unsafe fn from(lib: &libloading::Library) -> Result<Api> {
                Ok(Api { $($name: *lib
                    .get(concat!("mpv_", stringify!($name), "\0").as_bytes())
                    .with_context(|| concat!("libmpv has no mpv_", stringify!($name)))?,)* })
            }
        }
    };
}

api! {
    client_api_version: fn() -> c_ulong;
    create: fn() -> Handle;
    initialize: fn(Handle) -> c_int;
    terminate_destroy: fn(Handle);
    set_option_string: fn(Handle, *const c_char, *const c_char) -> c_int;
    set_property_async: fn(Handle, u64, *const c_char, c_int, *mut c_void) -> c_int;
    set_property: fn(Handle, *const c_char, c_int, *mut c_void) -> c_int;
    get_property_string: fn(Handle, *const c_char) -> *mut c_char;
    get_property_async: fn(Handle, u64, *const c_char, c_int) -> c_int;
    free: fn(*mut c_void);
    command: fn(Handle, *const *const c_char) -> c_int;
    hook_add: fn(Handle, u64, *const c_char, c_int) -> c_int;
    hook_continue: fn(Handle, u64) -> c_int;
    command_async: fn(Handle, u64, *const *const c_char) -> c_int;
    observe_property: fn(Handle, u64, *const c_char, c_int) -> c_int;
    wait_event: fn(Handle, f64) -> *mut Event;
    set_wakeup_callback: fn(Handle, Callback, *mut c_void);
    wakeup: fn(Handle);
    request_log_messages: fn(Handle, *const c_char) -> c_int;
    error_string: fn(c_int) -> *const c_char;
    render_context_create: fn(*mut RenderCtx, Handle, *mut RenderParam) -> c_int;
    render_context_set_update_callback: fn(RenderCtx, Callback, *mut c_void);
    render_context_update: fn(RenderCtx) -> u64;
    render_context_render: fn(RenderCtx, *mut RenderParam) -> c_int;
    render_context_report_swap: fn(RenderCtx);
    render_context_free: fn(RenderCtx);
}

impl Api {
    pub fn error(&self, code: c_int) -> String {
        unsafe { text((self.error_string)(code)) }
    }
}

pub unsafe fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    CStr::from_ptr(p).to_string_lossy().into_owned()
}

/// (A NUL can't be in a C string: it ends there.)
pub fn c(s: &str) -> CString {
    CString::new(s.split('\0').next().unwrap_or("")).unwrap()
}

#[cfg(unix)]
unsafe fn open(path: impl AsRef<std::ffi::OsStr>, global: bool) -> Result<libloading::Library> {
    use libloading::os::unix::{Library, RTLD_GLOBAL, RTLD_LAZY, RTLD_LOCAL};
    let scope = if global { RTLD_GLOBAL } else { RTLD_LOCAL };
    Ok(Library::open(Some(path), RTLD_LAZY | scope)?.into())
}

fn load() -> Result<Api> {
    unsafe {
        #[cfg(target_os = "android")]
        let lib = None;
        #[cfg(not(target_os = "android"))]
        let mut lib = None;
        #[cfg(not(target_os = "android"))]
        if let Some(b) =
            viddy_core::tools::bundle_dir().filter(|_| !viddy_core::tools::from_system())
        {
            let dir = b.join("lib");
            match load_bundled(&dir) {
                Ok(l) => lib = Some(l),
                Err(e) => log::warn!("the libmpv in {} can't be used: {e:#}", dir.display()),
            }
        }
        let lib = match lib {
            Some(l) => l,
            None => open("libmpv.so.2", false)
                .or_else(|_| open("libmpv.so", false))
                .context("libmpv was not found: install mpv, or use Viddy's full package")?,
        };
        let api = Api::from(&lib)?;
        let v = (api.client_api_version)();
        log::info!("libmpv {}.{}", v >> 16, v & 0xffff);
        std::mem::forget(lib);
        Ok(api)
    }
}

/// The package's libmpv. What only some systems have (`fallback`) is taken
/// from the system where possible, else from the package.
#[cfg(not(target_os = "android"))]
unsafe fn load_bundled(dir: &Path) -> Result<libloading::Library> {
    let fallback = dir.join("fallback");
    let order = std::fs::read_to_string(fallback.join("order")).unwrap_or_default();
    for name in order.lines().filter(|l| !l.is_empty()) {
        // Kept loaded: libmpv finds it by its name.
        match open(name, true).or_else(|_| open(fallback.join(name), true)) {
            Ok(l) => std::mem::forget(l),
            Err(e) => log::debug!("{name}: {e:#}"),
        }
    }
    open(dir.join("libmpv.so.2"), false)
}

pub fn api() -> Result<&'static Api> {
    static API: OnceLock<std::result::Result<Api, String>> = OnceLock::new();
    API.get_or_init(|| load().map_err(|e| format!("{e:#}")))
        .as_ref()
        .map_err(|e| anyhow::anyhow!("{e}"))
}

/// One of the package's filters. It stays loaded: a Vulkan driver does not like
/// being unloaded.
#[cfg(not(target_os = "android"))]
unsafe fn filter(file: &str) -> Result<&'static libloading::Library> {
    let dir = viddy_core::tools::bundle_dir().context("Viddy's package is missing")?;
    Ok(Box::leak(Box::new(open(
        dir.join("lib").join(file),
        false,
    )?)))
}

/// The name of the GPU the RIFE filter would use, if it is there and there
/// is one.
#[cfg(not(target_os = "android"))]
pub fn rife_gpu() -> Result<Option<String>> {
    unsafe {
        let f: libloading::Symbol<unsafe extern "C" fn() -> *const c_char> =
            filter("viddy_rife.so")?.get(b"viddy_rife_gpu\0")?;
        let name = f();
        Ok((!name.is_null()).then(|| text(name)))
    }
}

/// Whether the motion filter's pictures are drawn by a graphics chip now. (The
/// library is the one the player has loaded.)
pub fn motion_gpu() -> bool {
    static LIB: OnceLock<Option<&'static libloading::Library>> = OnceLock::new();
    let lib = LIB.get_or_init(|| unsafe {
        #[cfg(target_os = "android")]
        let lib = open("libviddy_motion.so", false).map(|l| &*Box::leak(Box::new(l)));
        #[cfg(not(target_os = "android"))]
        let lib = filter("libviddy_motion.so");
        lib.ok()
    });
    let Some(lib) = lib else { return false };
    unsafe {
        lib.get::<unsafe extern "C" fn() -> *const c_char>(b"viddy_motion_gpu\0")
            .is_ok_and(|f| !f().is_null())
    }
}

/// The filter that runs VapourSynth scripts: the one the player has loaded.
#[cfg(not(target_os = "android"))]
fn vapoursynth() -> Result<&'static libloading::Library> {
    static LIB: OnceLock<Option<&'static libloading::Library>> = OnceLock::new();
    LIB.get_or_init(|| unsafe { filter("viddy_vapoursynth.so") }.ok())
        .context("its filter can't be loaded")
}

/// Runs a script (`viddy_core::vapoursynth::what`) for a video of this size, shut
/// in as it will be: what it makes, or what is wrong. May take a while.
#[cfg(not(target_os = "android"))]
pub fn try_script(what: &str, (w, h): (u32, u32)) -> std::result::Result<String, String> {
    type Try = unsafe extern "C" fn(*const c_char, c_int, c_int, *mut c_char, c_int) -> c_int;
    let run = || -> Result<(bool, String)> {
        let mut said = [0u8; 512];
        unsafe {
            let f: libloading::Symbol<Try> = vapoursynth()?.get(b"viddy_vapoursynth_try\0")?;
            let (out, n) = (said.as_mut_ptr().cast(), said.len() as c_int);
            let works = f(c(what).as_ptr(), w as c_int, h as c_int, out, n) != 0;
            Ok((works, text(said.as_ptr().cast())))
        }
    };
    match run() {
        Ok((true, said)) => Ok(said),
        Ok((false, why)) => Err(why),
        Err(e) => Err(format!("{e:#}")),
    }
}

/// Why the script that was playing has stopped, told once.
#[cfg(not(target_os = "android"))]
pub fn script_trouble() -> Option<String> {
    type Trouble = unsafe extern "C" fn(*mut c_char, c_int) -> c_int;
    let mut said = [0u8; 512];
    unsafe {
        let f: libloading::Symbol<Trouble> = vapoursynth()
            .ok()?
            .get(b"viddy_vapoursynth_trouble\0")
            .ok()?;
        (f(said.as_mut_ptr().cast(), said.len() as c_int) != 0).then(|| text(said.as_ptr().cast()))
    }
}

/// Real-ESRGAN's filter, when it is next made (as by each seek), leaves alone
/// what comes before this time.
#[cfg(not(target_os = "android"))]
pub fn esrgan_from(time: f64) -> Result<()> {
    static LIB: OnceLock<Option<&'static libloading::Library>> = OnceLock::new();
    let lib = LIB.get_or_init(|| unsafe { filter("viddy_esrgan.so") }.ok());
    unsafe {
        let f: libloading::Symbol<unsafe extern "C" fn(f64)> = lib
            .context("Real-ESRGAN's filter can't be loaded")?
            .get(b"viddy_esrgan_from\0")?;
        f(time);
    }
    Ok(())
}

/// How many pixels a second Real-ESRGAN's network for film, or for drawn
/// video, redraws on this GPU. Takes a moment: the GPU does it to find out.
#[cfg(not(target_os = "android"))]
pub fn esrgan_speed(drawn: bool) -> Result<f64> {
    unsafe {
        let f: libloading::Symbol<unsafe extern "C" fn(c_int) -> f64> =
            filter("viddy_esrgan.so")?.get(b"viddy_esrgan_speed\0")?;
        Ok(f(drawn as c_int))
    }
}
