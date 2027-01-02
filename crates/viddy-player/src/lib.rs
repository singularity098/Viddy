//! Viddy's player: libmpv behind a small interface that knows nothing of
//! any window. It draws into an OpenGL texture of whoever shows it
//! ([`Renderer`]: the desktop window today, a screen in a VR room later),
//! or straight onto an Android surface.
//!
//! Every call returns at once; what comes of it shows in [`State`] after
//! the `wake` callback, once [`Player::poll`] has been called.

pub mod details;
#[cfg(fuzzing)]
pub mod fuzzing;
mod mpv;
mod render;
mod retro;
mod rounds;
#[cfg(unix)]
mod screen;
pub mod session;

pub use render::Renderer;
#[cfg(target_os = "android")]
pub use screen::Window;

use anyhow::{ensure, Result};
use rounds::Rounds;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use viddy_core::camera::Join;
use viddy_core::enhance::SOUND_LABEL;
use viddy_core::enhance::{Caps, Enhancements, Interpolation, Playback, VideoShape};
use viddy_core::export::{Source, DOLBY_VISION};
use viddy_core::settings::ReplayGain;
use viddy_core::view::{self, View};
use viddy_core::{enhance, enhance::Shader, lang};

/// What makes a picture smaller, as after a network that doubled it. mpv's
/// flat kernels (mitchell, hermite, ...) come with weights it never set
/// wherever they are 6 wide: whatever was in memory there, and with it a
/// black grid over the picture or nothing but black. The round ones have
/// none of those. On a phone they cost too much; there the manifest has
/// memory zeroed instead (Android 12 and later).
const DOWNSCALER: &str = if cfg!(target_os = "android") {
    "mitchell"
} else {
    "ewa_robidoux"
};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Track {
    pub id: i64,
    /// "video", "audio", "sub".
    pub kind: String,
    pub title: String,
    pub lang: String,
    pub codec: String,
    /// Which kind of that ("Main 10"), if it is known.
    pub profile: String,
    pub selected: bool,
    pub external: Option<String>,
    /// A cover picture.
    pub art: bool,
    /// ffprobe's number of the stream.
    pub stream: Option<u32>,
    /// A video's, as the file tells it.
    pub size: (u32, u32),
    pub fps: f64,
    /// Of Dolby Vision.
    pub dolby_vision: Option<u32>,
}

impl Track {
    pub fn label(&self) -> String {
        let mut parts = Vec::new();
        if !self.title.is_empty() {
            parts.push(self.title.clone());
        }
        if !self.lang.is_empty() {
            parts.push(self.lang.clone());
        }
        if parts.is_empty() {
            parts.push(format!("Track {}", self.id));
        }
        if !self.codec.is_empty() {
            parts.push(self.codec.to_uppercase());
        }
        parts.join(" · ")
    }
}

/// What the player is doing, as of the last `poll`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// Something is open (it may still be loading).
    pub open: bool,
    pub loaded: bool,
    pub paused: bool,
    /// At its end, on the last frame.
    pub ended: bool,
    /// Waiting for the network.
    pub buffering: bool,
    pub position: f64,
    pub duration: f64,
    pub seekable: bool,
    pub title: String,
    pub tracks: Vec<Track>,
    pub shape: VideoShape,
    pub video_codec: String,
    pub audio_codec: String,
    /// How its brightness is written ("pq" and "hlg" are HDR).
    pub gamma: String,
    /// Its numbers go from the first to the last, without room at the ends.
    pub full_range: bool,
    /// It tells how bright each scene is (HDR10+).
    pub bright_scenes: bool,
    /// Of the sound that plays.
    pub channels: u32,
    /// How it is decoded ("vaapi", "no").
    pub hwdec: String,
    /// The shape of the picture, before it is turned.
    pub aspect: f64,
    /// Frames a second after the filters.
    pub shown_fps: f64,
    pub ab: (Option<f64>, Option<f64>),
    /// How the file says it holds two eyes' pictures ("sbs2l", "mono").
    pub stereo: String,
    /// The file has it shown turned by this many degrees, clockwise.
    pub turned: u32,
    /// How wide a pixel is for its height.
    pub pixel: f64,
    /// What the picture leaves free of the window on its left, top, right
    /// and bottom, in pixels (below 0: it goes on past the edge).
    pub margins: [i32; 4],
    /// The window, in the same pixels.
    pub window: [i32; 2],
    /// A disc's videos, by its numbers, and how long they are.
    pub titles: Vec<(u32, f64)>,
    /// A disc's menu waits for one to choose.
    pub in_menu: bool,
    /// Where each chapter starts, and its name.
    pub chapters: Vec<(f64, String)>,
}

impl State {
    pub fn playing(&self) -> bool {
        self.loaded && !self.paused && !self.ended
    }
    pub fn has_video(&self) -> bool {
        self.tracks
            .iter()
            .any(|t| t.kind == "video" && t.selected && !t.art)
    }
    /// The video shown, not a cover.
    pub fn video(&self) -> Option<&Track> {
        let all = || self.of("video").filter(|t| !t.art);
        // (None is chosen yet when a file has only just been opened.)
        all().find(|t| t.selected).or_else(|| all().next())
    }
    /// The chapter that plays, of `chapters`.
    pub fn chapter(&self) -> Option<usize> {
        // (Gone to one, the first picture may be a little before it.)
        let at = self.position + 0.05;
        self.chapters.iter().rposition(|c| c.0 <= at)
    }
    pub fn of<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a Track> {
        self.tracks.iter().filter(move |t| t.kind == kind)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// One of your own shaders could not be compiled.
    ShaderFailed,
    /// Opened, and about to play.
    Loaded,
    /// Played to its end.
    Ended,
    /// It can't be played.
    Failed(String),
    /// An enhancement could not be turned on.
    Trouble(String),
    /// The RetroArch preset can't be used, and why.
    Preset(String),
}

pub struct Options {
    /// Called from any thread when there is something to `poll`.
    pub wake: Box<dyn Fn() + Send + Sync>,
    /// Extra mpv options (Android's outputs).
    pub mpv: Vec<(String, String)>,
    pub caps: Caps,
    /// Where the shaders in use are written.
    pub shader_dir: PathBuf,
    pub hardware_decoding: bool,
}

pub(crate) struct Core {
    api: &'static mpv::Api,
    handle: mpv::Handle,
    /// Compute shaders can draw in the OpenGL shown with.
    computes: AtomicBool,
    retro: Mutex<RetroState>,
}

/// What the player and whoever draws tell each other of the RetroArch preset.
#[derive(Default)]
struct RetroState {
    wanted: Option<retro::Wanted>,
    /// The picture is to be drawn again, though there is no new frame.
    changed: bool,
    /// Why the one asked for can't be used, until that is told.
    failed: Option<String>,
    /// A preset was loaded, and mpv has not been asked for the picture again.
    loaded: bool,
    /// What mpv reports of its bars, as parts of what it drew into.
    margins: retro::Margins,
    /// The window, and the smaller size mpv draws at; zeros without a preset.
    sizes: [(u32, u32); 2],
    redraw: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Core {
    fn retro(&self) -> MutexGuard<'_, RetroState> {
        self.retro.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn wanted(&self) -> Option<retro::Wanted> {
        self.retro().wanted.clone()
    }
    fn margins(&self) -> retro::Margins {
        self.retro().margins
    }
    fn set_sizes(&self, window: (u32, u32), drawn: (u32, u32)) {
        self.retro().sizes = [window, drawn];
    }
    fn take_changed(&self) -> bool {
        std::mem::take(&mut self.retro().changed)
    }
    fn set_redraw(&self, f: Option<Arc<dyn Fn() + Send + Sync>>) {
        self.retro().redraw = f;
    }
    /// Asks for the picture to be drawn again.
    fn changed(&self) {
        let redraw = {
            let mut r = self.retro();
            r.changed = true;
            r.redraw.clone()
        };
        if let Some(f) = redraw {
            f();
        }
    }
    /// mpv says where the picture is in what it drew: as parts of it, for
    /// cutting the bars off under a preset; and back in the window's pixels.
    fn told_margins(&self, margins: [i32; 4], drawn: [i32; 2]) -> ([i32; 4], [i32; 2]) {
        let (window, moved) = {
            let mut r = self.retro();
            let [w, h] = drawn.map(|v| v.max(1) as f32);
            let parts = [
                margins[0] as f32 / w,
                margins[1] as f32 / h,
                margins[2] as f32 / w,
                margins[3] as f32 / h,
            ];
            // (A pixel more or less of the small picture is only rounding:
            // following it would never come to rest.)
            let far = [w, h, w, h];
            let moved = (0..4).any(|i| (parts[i] - r.margins[i]).abs() * far[i] > 1.5);
            if moved || r.wanted.is_none() {
                r.margins = parts;
            }
            let [(ww, wh), small] = r.sizes;
            // (Only what was drawn small is put in the window's pixels.)
            let ours =
                r.wanted.is_some() && (small.0 as i32, small.1 as i32) == (drawn[0], drawn[1]);
            (
                ours.then_some([ww as i32, wh as i32]),
                moved && r.wanted.is_some(),
            )
        };
        if moved {
            self.changed();
        }
        match window {
            Some([w, h]) => {
                let grow =
                    |v: i32, to: i32, of: i32| (v as i64 * to as i64 / of.max(1) as i64) as i32;
                let m = [
                    grow(margins[0], w, drawn[0]),
                    grow(margins[1], h, drawn[1]),
                    grow(margins[2], w, drawn[0]),
                    grow(margins[3], h, drawn[1]),
                ];
                (m, [w, h])
            }
            None => (margins, drawn),
        }
    }

    fn preset_loaded(&self) {
        self.retro().loaded = true;
        // (The session is to look in.)
        self.changed();
    }

    fn preset_failed(&self, why: String) {
        log::warn!("the RetroArch preset: {why}");
        {
            let mut r = self.retro();
            r.wanted = None;
            r.failed = Some(why);
        }
        // (The session is to hear of it, and everything drawn plainly.)
        self.changed();
        unsafe { (self.api.wakeup)(self.handle) };
    }
}
// libmpv's handle may be used from any thread.
unsafe impl Send for Core {}
unsafe impl Sync for Core {}

impl Drop for Core {
    fn drop(&mut self) {
        unsafe {
            (self.api.set_wakeup_callback)(self.handle, None, std::ptr::null_mut());
            (self.api.terminate_destroy)(self.handle);
        }
    }
}

pub struct Player {
    core: Arc<Core>,
    state: State,
    caps: Caps,
    hardware: bool,
    shader_dir: PathBuf,
    enhancements: Enhancements,
    /// Your own shaders that are on.
    own_shaders: Vec<Shader>,
    /// One of them did not compile, and that is not told yet.
    own_failed: bool,
    view: View,
    /// This libmpv's shaders take the values that say where one looks.
    can_view: bool,
    /// When it was last moved, if that was just now (see `MOVING`).
    moved: Option<Instant>,
    /// Drawing at each of the display's frames did not work out: it is too
    /// much for this device, with this video and these enhancements, or the
    /// display is not as fast as it says.
    out_of_step: bool,
    /// How often: the next move tries again, but not for ever.
    misses: u32,
    /// The languages preferred, as in the settings.
    audio_language: String,
    subtitle_language: String,
    /// What the player was last told, to tell it only what changes.
    applied: HashMap<&'static str, String>,
    shaders_seen: Vec<PathBuf>,
    refresh: f64,
    a: Option<f64>,
    b: Option<f64>,
    repeat: bool,
    /// What is open, and what mpv was told to play for it: the same, or a
    /// timeline of the part between A and B over and over (`rounds`).
    source: Source,
    playing: String,
    rounds: Option<Rounds>,
    /// The other of the two is being loaded, and where to go then.
    swapping: bool,
    seek_then: Option<f64>,
    /// The timeline did not work with this one.
    no_rounds: bool,
    /// Two videos of the file are shown as one picture.
    join: Option<(Join, bool)>,
    /// The frames have to be in memory for what is to come (a `join`).
    keep_frames: bool,
    /// mpv waits with the file, opened but not yet played (its hook), until
    /// `go_on`: what is set then is so from the first picture on.
    held: Option<u64>,
    going: u64,
    /// Dolby Vision's colours could not be converted.
    no_dolby_vision: bool,
    #[cfg(target_os = "android")]
    surface: i64,
    /// The same surface as the window it is, and its size.
    #[cfg(target_os = "android")]
    window: usize,
    #[cfg(target_os = "android")]
    surface_size: (u32, u32),
    /// Draws the surface while a RetroArch preset is on.
    #[cfg(target_os = "android")]
    screen: Option<screen::Screen>,
    /// The same off screen, for the tests.
    #[cfg(all(unix, not(target_os = "android")))]
    unseen: Option<screen::Screen>,
    /// Where the file's own clock starts (not 0 in a .ts).
    starts_at: f64,
    /// The container, as mpv calls it.
    format: String,
    sought: Option<Instant>,
    last_error: String,
    /// What was asked for with `ask`.
    told: HashMap<String, String>,
    // (Freed after the core, which calls it.)
    _wake: Arc<Box<dyn Fn() + Send + Sync>>,
}

/// How the filters start, as `Enhancements::playback` writes them.
const VF_START: &str = "@viddy:lavfi=[";

/// While a video plays, mpv draws only when it has a new frame, 24 times a
/// second in a film: moved about, the picture would stutter after the finger.
/// In step with the display it draws at each of its frames. That costs more
/// power, so only until the picture has not moved for this long.
const MOVING: Duration = Duration::from_secs(1);
/// Drawn so much slower or faster than the display is said to be, the video
/// itself would go slower or faster: then it goes on as when nothing moves.
const OUT_OF_STEP: f64 = 0.15;
const MISSES: u32 = 3;

/// Marks the reply to setting the filters.
const VF: u64 = 7;
/// And to setting the sound's.
const AF: u64 = 9;
/// The same for the end of what is set while mpv waits with a file.
const GO_ON: u64 = 8;

extern "C" fn wake(p: *mut c_void) {
    let f = unsafe { &*(p as *const Box<dyn Fn() + Send + Sync>) };
    f();
}

const OBSERVED: &[&str] = &[
    "time-pos",
    "duration",
    "pause",
    "eof-reached",
    "seekable",
    "paused-for-cache",
    "track-list",
    "media-title",
    "container-fps",
    "width",
    "height",
    // (Told in this order: which way up, before how wide.)
    // (The decoder's: what is played also counts the turn chosen here.)
    "video-dec-params/rotate",
    "video-params/aspect",
    "estimated-vf-fps",
    "video-codec",
    "audio-codec-name",
    "audio-params/channel-count",
    "hwdec-current",
    "demuxer-start-time",
    "file-format",
    "video-params/stereo-in",
    "video-params/par",
    "osd-dimensions",
    "video-params/gamma",
    "video-params/colorlevels",
    "video-params/scene-max-r",
    "edition-list",
    "disc-menu-active",
    "chapter-list",
    "video-frame-info/interlaced",
    "estimated-display-fps",
];

/// Does what has to be done before any other thread runs: says where the
/// RIFE filter and the others are.
#[cfg(not(target_os = "android"))]
pub fn prepare() {
    if let Some(b) = viddy_core::tools::bundle_dir() {
        std::env::set_var("FREI0R_PATH", b.join("lib"));
    }
}

/// Whether a graphics chip draws the motion filter's pictures at the moment.
pub(crate) fn motion_draws_on_gpu() -> bool {
    mpv::motion_gpu()
}

/// What this machine can do, and the GPU for RIFE, or why there is none.
/// Takes a moment, but always ends: a driver that hangs is given up on.
#[cfg(not(target_os = "android"))]
pub fn find_caps() -> (Caps, std::result::Result<String, String>) {
    let placebo = std::thread::spawn(viddy_core::export::gpu_filters_work);
    let motion = std::thread::spawn(find_motion);
    let gpu = find_rife();
    match &gpu {
        Ok(g) => log::info!("RIFE can run on {g}"),
        Err(e) => log::warn!("no RIFE: {e}"),
    }
    let caps = Caps {
        filters: true,
        motion: motion.join().unwrap_or(false),
        rife: gpu.is_ok(),
        // (What runs the one runs the other.)
        esrgan: gpu.is_ok()
            && viddy_core::tools::bundle_dir()
                .is_some_and(|b| b.join("lib/viddy_esrgan.so").is_file()),
        esrgan_speed: [0; 2],
        compute: true,
        dolby_vision: placebo.join().unwrap_or(false),
        vapoursynth: find_vapoursynth(),
    };
    (caps, gpu)
}

/// How many thousand pixels of a video a second Real-ESRGAN redraws here, with
/// its network for drawn video or the one for film (at least 1: it was tried).
#[cfg(not(target_os = "android"))]
pub fn try_esrgan(drawn: bool) -> u32 {
    let speed = mpv::esrgan_speed(drawn).unwrap_or_else(|e| {
        log::warn!("Real-ESRGAN's filter: {e:#}");
        0.0
    });
    log::info!(
        "Real-ESRGAN redraws {:.1} million pixels a second",
        speed / 1e6
    );
    ((speed / 1000.0) as u32).max(1)
}

#[cfg(not(target_os = "android"))]
pub use mpv::try_script;

/// It is one of the drivers that have the processor do a GPU's work.
pub(crate) fn is_cpu(gpu: &str) -> bool {
    let gpu = gpu.to_lowercase();
    ["llvmpipe", "lavapipe", "softpipe", "swiftshader", "swrast"]
        .iter()
        .any(|n| gpu.contains(n))
}

#[cfg(not(target_os = "android"))]
fn find_motion() -> bool {
    let there =
        viddy_core::tools::bundle_dir().is_some_and(|b| b.join("lib/libviddy_motion.so").is_file());
    if !there {
        log::warn!("no motion filter: FFmpeg's own takes its place");
        return false;
    }
    // (The package's own FFmpeg can.)
    !viddy_core::tools::from_system()
        || viddy_core::export::motion_works()
            .inspect_err(|e| log::warn!("the motion filter in the system's FFmpeg: {e}"))
            .is_ok()
}

#[cfg(not(target_os = "android"))]
fn find_vapoursynth() -> bool {
    viddy_core::tools::bundle_dir().is_some_and(|b| b.join("lib/viddy_vapoursynth.so").is_file())
        && (!viddy_core::tools::from_system()
            || viddy_core::export::vapoursynth_works()
                .inspect_err(|e| log::warn!("VapourSynth's filter in the system's FFmpeg: {e}"))
                .is_ok())
}

#[cfg(not(target_os = "android"))]
fn find_rife() -> std::result::Result<String, String> {
    if viddy_core::tools::bundle_dir().is_none() {
        // (Not about the graphics card: that has not been looked at yet.)
        let here = std::env::current_exe().and_then(|p| p.canonicalize());
        let here = here
            .ok()
            .and_then(|p| Some(p.parent()?.display().to_string()));
        return Err(format!(
            "Its files are missing: the package's lib and models folders belong beside the program, in {}. \
             The package's install.sh puts everything in place.",
            here.as_deref().unwrap_or("its folder")
        ));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(mpv::rife_gpu());
    });
    let gpu = match rx.recv_timeout(std::time::Duration::from_secs(20)) {
        Ok(Ok(Some(g))) => g,
        Ok(Ok(None)) => return Err("No graphics card with a Vulkan driver was found.".into()),
        Ok(Err(e)) => {
            log::warn!("RIFE's filter: {e:#}");
            return Err("Its filter can't be loaded: is Vulkan (vulkan-icd-loader) there?".into());
        }
        Err(_) => return Err("The graphics card's Vulkan driver does not answer.".into()),
    };
    if viddy_core::tools::from_system() {
        viddy_core::export::rife_works().map_err(|e| {
            log::warn!("RIFE in the system's FFmpeg: {e}");
            format!("{gpu} is there, but your system's FFmpeg can't run RIFE (frei0r).")
        })?;
    }
    Ok(gpu)
}

impl Player {
    pub fn new(o: Options) -> Result<Player> {
        let api = mpv::api()?;
        // mpv refuses to start where numbers are written with a comma.
        unsafe { libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr()) };
        let handle = unsafe { (api.create)() };
        ensure!(!handle.is_null(), "libmpv does not start");
        let core = Arc::new(Core {
            api,
            handle,
            computes: AtomicBool::new(!cfg!(target_os = "android")),
            retro: Mutex::default(),
        });
        let mut options: Vec<(String, String)> = [
            ("config", "no"),
            ("idle", "yes"),
            ("vo", "libmpv"),
            ("osc", "no"),
            ("osd-level", "0"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("input-media-keys", "no"),
            ("ytdl", "no"),
            ("load-scripts", "no"),
            ("keep-open", "yes"),
            ("audio-client-name", "viddy"),
            ("sub-auto", "no"),
            ("audio-file-auto", "no"),
            ("cover-art-auto", "no"),
            ("hr-seek", "yes"),
            ("scale", "ewa_lanczossharp"),
            ("dscale", DOWNSCALER),
            ("force-seekable", "no"),
            ("cache", "auto"),
            ("demuxer-max-bytes", "256MiB"),
            ("demuxer-max-back-bytes", "96MiB"),
            ("cache-pause-wait", "2"),
            ("network-timeout", "30"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .to_vec();
        options.extend(o.mpv);
        for (k, v) in &options {
            let r =
                unsafe { (api.set_option_string)(handle, mpv::c(k).as_ptr(), mpv::c(v).as_ptr()) };
            if r < 0 {
                log::debug!("mpv option {k}={v}: {}", api.error(r));
            }
        }
        let wake_fn = Arc::new(o.wake);
        unsafe {
            (api.request_log_messages)(handle, c"warn".as_ptr());
            let r = (api.initialize)(handle);
            ensure!(r >= 0, "libmpv does not start: {}", api.error(r));
            for (i, name) in OBSERVED.iter().enumerate() {
                (api.observe_property)(
                    handle,
                    i as u64 + 1,
                    mpv::c(name).as_ptr(),
                    mpv::FORMAT_STRING,
                );
            }
            (api.hook_add)(handle, 0, c"on_preloaded".as_ptr(), 0);
            (api.set_wakeup_callback)(handle, Some(wake), Arc::as_ptr(&wake_fn) as *mut c_void);
        }
        std::fs::create_dir_all(&o.shader_dir)?;
        let can_view = unsafe {
            let p = (api.get_property_string)(handle, c"mpv-version".as_ptr());
            let v = mpv::text(p);
            (api.free)(p as *mut c_void);
            new_enough(&v)
        };
        Ok(Player {
            core,
            state: State::default(),
            caps: o.caps,
            hardware: o.hardware_decoding,
            shader_dir: o.shader_dir,
            enhancements: Enhancements::default(),
            own_shaders: Vec::new(),
            own_failed: false,
            view: View::default(),
            can_view,
            moved: None,
            out_of_step: false,
            misses: 0,
            audio_language: String::new(),
            subtitle_language: String::new(),
            applied: HashMap::new(),
            shaders_seen: Vec::new(),
            refresh: 0.0,
            a: None,
            b: None,
            repeat: false,
            source: Source::default(),
            playing: String::new(),
            rounds: None,
            swapping: false,
            seek_then: None,
            no_rounds: false,
            join: None,
            keep_frames: false,
            held: None,
            going: 0,
            no_dolby_vision: false,
            #[cfg(target_os = "android")]
            surface: 0,
            #[cfg(target_os = "android")]
            window: 0,
            #[cfg(target_os = "android")]
            surface_size: (0, 0),
            #[cfg(target_os = "android")]
            screen: None,
            #[cfg(all(unix, not(target_os = "android")))]
            unseen: None,
            starts_at: 0.0,
            format: String::new(),
            sought: None,
            last_error: String::new(),
            told: HashMap::new(),
            _wake: wake_fn,
        })
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// Draws into textures of the OpenGL context current on this thread.
    pub fn renderer(
        &self,
        get_proc_address: &dyn Fn(&std::ffi::CStr) -> *const c_void,
        update: Box<dyn Fn() + Send + Sync>,
    ) -> Result<Renderer> {
        Renderer::new(self.core.clone(), get_proc_address, update)
    }

    fn set(&self, name: &str, value: &str) {
        let v = mpv::c(value);
        let mut p = v.as_ptr();
        // (mpv copies the value before returning.)
        // (Told apart when it fails: the filters may not be there.)
        let id = match name {
            "vf" => VF,
            "af" => AF,
            _ => 0,
        };
        let r = unsafe {
            (self.core.api.set_property_async)(
                self.core.handle,
                id,
                mpv::c(name).as_ptr(),
                mpv::FORMAT_STRING,
                &mut p as *mut _ as *mut c_void,
            )
        };
        if r < 0 {
            log::warn!("mpv {name}={value}: {}", self.core.api.error(r));
        }
    }

    /// Asks mpv for properties that change all the time: what it says is in
    /// `told` after a later `poll`.
    pub fn ask(&self, names: &[&str]) {
        for n in names {
            unsafe {
                (self.core.api.get_property_async)(
                    self.core.handle,
                    0,
                    mpv::c(n).as_ptr(),
                    mpv::FORMAT_STRING,
                );
            }
        }
    }

    /// The container, as FFmpeg calls it.
    pub fn format(&self) -> &str {
        &self.format
    }

    /// The last answer to `ask`; "" if there is none.
    pub fn told(&self, name: &str) -> &str {
        self.told.get(name).map_or("", String::as_str)
    }

    fn command(&self, args: &[&str]) {
        let api = &self.core.api;
        self.run(args, |p| unsafe {
            (api.command_async)(self.core.handle, 0, p)
        });
    }

    fn run(&self, args: &[&str], how: impl Fn(*const *const c_char) -> c_int) {
        let owned: Vec<_> = args.iter().map(|a| mpv::c(a)).collect();
        let mut p: Vec<_> = owned.iter().map(|a| a.as_ptr()).collect();
        p.push(std::ptr::null());
        let r = how(p.as_ptr());
        if r < 0 {
            log::warn!("mpv {args:?}: {}", self.core.api.error(r));
        }
    }

    // ------------------------------------------------------------- playing

    /// Plays a file or stream from `start` seconds on.
    pub fn open(&mut self, s: &Source, title: &str, start: f64, paused: bool) {
        self.forget_rounds();
        // The filter is made for one frame rate: the next file has its own.
        self.set("vf", "");
        self.applied.remove("vf");
        self.forget_join();
        self.no_dolby_vision = false;
        for list in [
            "http-header-fields",
            "audio-files",
            "sub-files",
            "stream-lavf-o",
        ] {
            self.command(&["change-list", list, "clr", ""]);
        }
        let mut agent = "";
        let mut referrer = "";
        for (k, v) in &s.headers {
            match k.to_lowercase().as_str() {
                "user-agent" => agent = v,
                "referer" => referrer = v,
                _ => self.command(&[
                    "change-list",
                    "http-header-fields",
                    "append",
                    &format!("{k}: {v}"),
                ]),
            }
        }
        self.set(
            "user-agent",
            if agent.is_empty() { "libmpv" } else { agent },
        );
        self.set("referrer", referrer);
        if !s.cookies.is_empty() {
            self.command(&[
                "change-list",
                "stream-lavf-o",
                "append",
                &format!("cookies={}", s.cookies.join("\n")),
            ]);
        }
        if let Some(a) = &s.audio {
            self.command(&["change-list", "audio-files", "append", a]);
        }
        self.set("force-media-title", title);
        self.set(
            "start",
            &if start > 0.0 {
                format!("{start:.3}")
            } else {
                "none".into()
            },
        );
        // The first tracks again, whatever was picked for the last file.
        self.set("aid", "auto");
        self.set("alang", &lang::codes(&self.audio_language));
        self.set("slang", &lang::codes(&self.subtitle_language));
        let none = self.subtitle_language == lang::NONE;
        self.set("sid", if none { "no" } else { "auto" });
        self.set("sub-delay", "0");
        self.set("audio-delay", "0");
        self.set("pause", if paused { "yes" } else { "no" });
        self.command(&["loadfile", &s.url, "replace"]);
        self.go_on();
        self.source = s.clone();
        self.playing = s.url.clone();
        self.view = View {
            fill: self.view.fill,
            ..View::default()
        };
        self.told.clear();
        self.moved = None;
        self.misses = 0;
        self.last_error.clear();
        self.state = State {
            open: true,
            paused,
            title: title.to_string(),
            ..self.nothing()
        };
        self.apply();
    }

    /// How it is without a file: only where the picture goes stays (mpv
    /// tells of that when it changes).
    fn nothing(&self) -> State {
        State {
            margins: self.state.margins,
            window: self.state.window,
            ..State::default()
        }
    }

    pub fn stop(&mut self) {
        self.command(&["stop"]);
        self.go_on();
        self.forget_join();
        self.forget_rounds();
        self.state = self.nothing();
    }

    pub fn play_pause(&mut self) {
        if self.state.ended {
            self.seek(0.0);
            self.pause(false);
        } else {
            self.pause(!self.state.paused);
        }
    }

    pub fn pause(&mut self, on: bool) {
        self.set("pause", if on { "yes" } else { "no" });
        self.state.paused = on;
    }

    pub fn seek(&mut self, to: f64) {
        self.go(to, "absolute+exact");
    }

    /// Dragging along the timeline: only to the frames near by, for speed.
    pub fn seek_roughly(&mut self, to: f64) {
        self.go(to, "absolute+keyframes");
    }

    fn go(&mut self, to: f64, how: &str) {
        let to = to.max(0.0);
        self.sought = Some(Instant::now());
        if self.swapping {
            self.seek_then = Some(to);
        } else if let Some(r) = &self.rounds {
            match r.of(to) {
                // (Exact, or it might show what is before A.)
                Some(t) => {
                    self.upscale_from(Some(t));
                    self.command(&["seek", &format!("{t:.3}"), "absolute+exact"])
                }
                None => self.leave_rounds(to),
            }
        } else {
            self.upscale_from(how.ends_with("exact").then_some(to));
            self.command(&["seek", &format!("{to:.3}"), how]);
        }
        self.state.position = to;
        self.state.ended = false;
    }

    /// Before an exact seek: Real-ESRGAN need not draw the frames on the way
    /// there, which are not shown. (None: it draws all there are.)
    fn upscale_from(&self, time: Option<f64>) {
        if self.applied.get("vf").is_some_and(|v| !v.is_empty()) {
            self.draw_from(time);
        }
    }

    fn draw_from(&self, _time: Option<f64>) {
        #[cfg(not(target_os = "android"))]
        if self.enhancements.upscaler.on() {
            if let Err(e) = mpv::esrgan_from(_time.unwrap_or(f64::MIN)) {
                log::warn!("{e:#}");
            }
        }
    }

    pub fn seek_by(&mut self, d: f64) {
        let end = if self.state.duration > 0.0 {
            self.state.duration
        } else {
            f64::MAX
        };
        self.seek((self.state.position + d).min(end));
    }

    /// While playing, pauses on the frame shown; then goes one frame on (or
    /// back) each time.
    pub fn step(&mut self, back: bool) {
        if self.state.playing() {
            self.pause(true);
        } else if back {
            self.upscale_from(Some(self.state.position - 1.0));
            self.command(&["frame-back-step"]);
        } else if !self.state.ended {
            self.command(&["frame-step"]);
        }
    }

    /// 0..1, as loud as it sounds (mpv's own scale is cubic already).
    pub fn set_volume(&self, v: f32, muted: bool) {
        self.set("volume", &format!("{:.1}", v.clamp(0.0, 1.0) * 100.0));
        self.set("mute", if muted { "yes" } else { "no" });
    }

    /// The pitch stays.
    pub fn set_speed(&self, v: f64) {
        self.set("speed", &format!("{:.3}", v.clamp(0.1, 8.0)));
    }

    /// In semitones; the speed stays.
    pub fn set_pitch(&self, semitones: i32) {
        self.set(
            "pitch",
            &format!("{:.6}", 2f64.powf(semitones as f64 / 12.0)),
        );
    }

    pub fn set_replaygain(&self, r: ReplayGain) {
        self.set("replaygain", r.mpv());
    }

    pub fn set_repeat(&mut self, on: bool) {
        self.repeat = on;
        if self.rounds.is_none() {
            self.set("loop-file", if on { "inf" } else { "no" });
        }
    }

    /// A chapter on (1) or back (-1), of a disc.
    pub fn step_chapter(&mut self, d: i32) {
        self.command(&["add", "chapter", &d.to_string()]);
    }

    // --------------------------------------------------------------- discs

    /// In a disc's menu: "up", "down", "left", "right" or "select"; "menu"
    /// goes back to it.
    pub fn press_on_disc(&self, key: &str) {
        self.command(&["discnav", key]);
    }

    /// The mouse in a disc's menu, at `x`, `y` (0..1) of the window; with a
    /// click or without.
    pub fn point_on_disc(&self, x: f64, y: f64, click: bool) {
        let s = &self.state;
        let ([w, h], [l, t, r, b]) = (s.window.map(f64::from), s.margins.map(f64::from));
        let (pw, ph) = (w - l - r, h - t - b);
        if pw <= 0.0 || ph <= 0.0 {
            return;
        }
        let (x, y) = ((x * w - l) / pw, (y * h - t) / ph);
        if (0.0..1.0).contains(&x) && (0.0..1.0).contains(&y) {
            let what = if click { "mouse-click" } else { "mouse-move" };
            self.command(&["discnav", what, &format!("{x:.5}"), &format!("{y:.5}")]);
        }
    }

    // ------------------------------------------ two videos as one picture

    /// The file about to be opened may need a `join`: its frames are kept in
    /// memory.
    pub fn keep_frames(&mut self, on: bool) {
        if self.keep_frames != on {
            self.keep_frames = on;
            if self.state.open {
                self.apply();
            }
        }
    }

    /// Adds another file's video (and its sound, if this one has none).
    pub fn add_video(&mut self, path: &str) {
        let mut all = vec![["video-add", path, "auto"]];
        if self.state.of("audio").next().is_none() {
            all.push(["audio-add", path, "select"]);
        }
        for args in all {
            if self.held.is_some() {
                // (At once: the file is about to go on.)
                let api = &self.core.api;
                self.run(&args, |p| unsafe { (api.command)(self.core.handle, p) });
            } else {
                self.command(&args);
            }
        }
        if self.held.is_some() {
            self.look_at_tracks();
        }
    }

    fn look_at_tracks(&mut self) {
        let all = unsafe {
            let api = &self.core.api;
            let p = (api.get_property_string)(self.core.handle, c"track-list".as_ptr());
            let all = (!p.is_null()).then(|| mpv::text(p));
            (api.free)(p as *mut c_void);
            all
        };
        self.changed("track-list", all.as_deref(), &mut Vec::new());
    }

    /// The file is opened, and waits for `go_on`: to be called after each
    /// `poll`, once what the file needs is set.
    pub fn held(&self) -> bool {
        self.held.is_some()
    }

    pub fn go_on(&mut self) {
        if let Some(id) = self.held.take() {
            // (Once all that was set is: that is a queue of its own.)
            self.going = id;
            let api = &self.core.api;
            self.run(&["ignore"], |p| unsafe {
                (api.command_async)(self.core.handle, GO_ON, p)
            });
        }
    }

    /// Shows the first two videos of the file as one picture; `swapped`: the
    /// second first.
    pub fn join(&mut self, how: Join, swapped: bool) {
        let mut both = self.state.of("video").filter(|t| !t.art);
        let (Some(a), Some(b)) = (both.next(), both.next()) else {
            return;
        };
        let (a, b, fps) = (a.id, b.id, a.fps);
        drop(both);
        // (mpv does not tell it of the two together.)
        self.state.shape.fps = fps;
        let (a, b) = if swapped { (b, a) } else { (a, b) };
        self.join = Some((how, swapped));
        self.apply();
        self.arm_ab();
        let graph = format!("[vid{a}][vid{b}]{}[vo]", how.filter());
        self.set("lavfi-complex", &graph);
        // (Without anything that makes sound, mpv would take it for a file
        // without a picture, too.)
        self.set("audio-fallback-to-null", "yes");
    }

    fn forget_join(&mut self) {
        if self.join.take().is_some() {
            self.set("lavfi-complex", "");
            self.set("audio-fallback-to-null", "no");
            self.set("vid", "auto");
        }
    }

    // ----------------------------------------------------------- A/B repeat

    /// Sets the start, then the end, then neither.
    pub fn cycle_ab(&mut self) {
        let at = self.state.position;
        match (self.a, self.b) {
            (None, _) => self.set_ab(Some(at), None),
            (Some(a), None) if at > a + 0.05 => self.set_ab(Some(a), Some(at)),
            // Before the start: it becomes the start.
            (Some(_), None) => self.set_ab(Some(at), None),
            _ => self.clear_ab(),
        }
    }

    pub fn set_ab(&mut self, a: Option<f64>, b: Option<f64>) {
        (self.a, self.b) = (a, b);
        self.state.ab = (a, b);
        if self.rounds.is_some() {
            self.leave_rounds(self.state.position);
        }
        self.arm_ab();
        // (Neither mpv nor `rounds` goes back from a place past B already.)
        if let (Some(a), Some(b)) = (a, b) {
            if self.state.position >= b - 0.05 && !self.enter_rounds(a) {
                self.seek(a);
            }
        }
    }

    pub fn clear_ab(&mut self) {
        self.set_ab(None, None);
    }

    // -------------------------------------------------------------- tracks

    /// The languages to choose from now on, as in the settings.
    pub fn set_languages(&mut self, audio: &str, subtitles: &str) {
        self.audio_language = audio.into();
        self.subtitle_language = subtitles.into();
    }

    /// `kind` as in [`Track`]; None for none.
    pub fn select(&self, kind: &str, id: Option<i64>) {
        let name = match kind {
            "audio" => "aid",
            "sub" => "sid",
            _ => "vid",
        };
        self.set(name, &id.map_or("no".into(), |i| i.to_string()));
    }

    /// Adds a subtitle file (or address) and shows it.
    pub fn add_subtitle(&mut self, path: &str, title: &str, lang: &str) {
        if let Some(t) = self
            .state
            .of("sub")
            .find(|t| t.external.as_deref() == Some(path))
        {
            self.select("sub", Some(t.id));
            return;
        }
        if self.rounds.is_some() || self.swapping {
            self.add_to_rounds(path, title, lang);
            return;
        }
        self.command(&["sub-add", path, "select", title, lang]);
    }

    pub fn set_sub_delay(&self, seconds: f64) {
        self.set("sub-delay", &format!("{seconds:.3}"));
    }
    pub fn show_subtitles(&self, on: bool) {
        self.set("sub-visibility", if on { "yes" } else { "no" });
    }
    pub fn set_audio_delay(&self, seconds: f64) {
        self.set("audio-delay", &format!("{seconds:.3}"));
    }
    pub fn set_sub_scale(&self, scale: f32) {
        self.set("sub-scale", &format!("{scale:.2}"));
    }

    // -------------------------------------------------------- enhancements

    pub fn set_enhancements(&mut self, e: &Enhancements) {
        self.enhancements = *e;
        self.misses = 0;
        self.apply();
    }

    /// For the next `set_enhancements`.
    pub fn set_own_shaders(&mut self, own: Vec<Shader>) {
        self.own_shaders = own;
        self.own_failed = false;
    }

    /// A RetroArch preset over the picture, which gets it `lines` tall; None
    /// for none. It is loaded by whoever draws, and what is wrong with it
    /// comes as an `Event::Preset`.
    pub fn set_preset(&mut self, preset: Option<(PathBuf, u32)>) {
        let wanted = preset.map(|(preset, lines)| retro::Wanted { preset, lines });
        if self.core.wanted() == wanted {
            return;
        }
        self.core.retro().wanted = wanted;
        self.apply();
        self.core.changed();
    }

    /// Draws off screen, `w`×`h`, as a phone's screen would be drawn.
    #[cfg(all(unix, not(target_os = "android")))]
    pub fn draw_unseen(&mut self, w: u32, h: u32) -> Result<()> {
        let screen = screen::Screen::start(self.core.clone())?;
        screen.size(w, h);
        screen.place(Some(screen::Place::Unseen));
        self.unseen = Some(screen);
        Ok(())
    }

    /// What is drawn off screen, `w`×`h` large, four bytes a pixel, the top
    /// line first.
    #[cfg(all(unix, not(target_os = "android")))]
    pub fn unseen_picture(&self, w: u32, h: u32) -> Result<Vec<u8>> {
        anyhow::Context::context(self.unseen.as_ref(), "nothing is drawn")?.picture(w, h)
    }

    pub fn set_caps(&mut self, caps: Caps) {
        self.caps = caps;
        self.apply();
    }

    pub fn set_hardware_decoding(&mut self, on: bool) {
        self.hardware = on;
        self.apply();
    }

    /// The screen's refresh rate, for moving the picture in step with it.
    pub fn set_refresh_rate(&mut self, hz: f64) {
        if hz > 0.0 && (hz - self.refresh).abs() > 0.01 {
            self.refresh = hz;
            self.set("display-fps-override", &format!("{hz:.4}"));
        }
    }

    /// Frames a second as the video is played now: with those made in between,
    /// and at the speed chosen. 0 when not known.
    pub fn frame_rate(&self, speed: f64) -> f64 {
        let e = &self.enhancements;
        let mut shape = self.state.shape;
        if self.caps.filters {
            shape = e.prepared(&shape);
        }
        let made = if e.moves(&shape, self.caps) {
            e.factor.clamp(2, 4) as f64
        } else {
            1.0
        };
        shape.fps * made * speed
    }

    /// Compute shaders can draw here (not in OpenGL ES).
    pub fn computes(&self) -> bool {
        self.core.computes.load(Ordering::Relaxed)
    }

    fn apply(&mut self) {
        let known = self.state.shape.width > 0;
        self.enhancements.turned = self.state.turned;
        self.enhancements.hdr = matches!(self.state.gamma.as_str(), "pq" | "hlg");
        let Playback { props, shaders, vf } =
            self.enhancements.playback(&self.state.shape, self.caps);
        let in_view = self.can_view && self.view.changed();
        // (What depends on the size waits until that is known.)
        let vf = if known || self.held.is_none() {
            vf
        } else {
            String::new()
        };
        // Dolby Vision's own colours first of all.
        let vf = match (self.own_colours(), vf.strip_prefix(VF_START)) {
            (true, _) if !self.converts() => vf,
            (true, Some(rest)) => format!("{VF_START}{DOLBY_VISION},{rest}"),
            (true, None) => format!("{VF_START}{DOLBY_VISION}]"),
            _ => vf,
        };
        let in_memory = self.rounds.is_some()
            || self.join.is_some()
            || self.keep_frames
            || vf.contains(DOLBY_VISION);
        // (The surface goes back to mpv before the decoder is told to draw on
        // it again: without one the phone's decoder crashes.)
        #[cfg(target_os = "android")]
        if self.screen.is_some() && !self.wants_screen() {
            self.apply_output();
        }
        for (name, mut value) in props {
            if name == "hwdec" && !self.hardware {
                value = "no".into();
            }
            // (What draws the surface itself can't take the phone's decoder's
            // frames.)
            if name == "hwdec"
                && value == "auto"
                && cfg!(target_os = "android")
                && self.core.wanted().is_some()
            {
                value = "auto-copy".into();
            }
            // (Frames waiting in memory, not in the few the chip has.)
            if name == "hwdec" && value == "auto" && in_memory {
                value = "auto-copy".into();
            }
            // (Phones' decoders keep to themselves what Dolby Vision says.)
            if name == "hwdec" && cfg!(target_os = "android") && self.own_colours() {
                value = "no".into();
            }
            // (Nor do they say which pictures are interlaced; and what is, is
            // small enough for the processor.)
            if name == "hwdec"
                && cfg!(target_os = "android")
                && self.state.shape.interlaced
                && self.enhancements.deinterlaces(&self.state.shape)
            {
                value = "no".into();
            }
            // (The sound stays as it is.)
            if name == "video-sync" && value == "audio" && self.moved.is_some() && !self.out_of_step
            {
                value = "display-vdrop".into();
            }
            // Without a file there is no size to crop.
            if name == "video-crop" && !known {
                continue;
            }
            // (Cleared, a crop is not "": that is refused.)
            // (Where the view's shader draws, it leaves the edges out.)
            if name == "video-crop" && (value.is_empty() || in_view) {
                value = "0x0+0+0".into();
            }
            self.apply_one(name, value);
        }
        if known || self.held.is_some() || vf.is_empty() {
            if self.applied.get("vf") != Some(&vf) {
                // mpv goes back to the last whole picture for a new filter too.
                let at = self.state.position;
                let at = self.rounds.as_ref().map_or(Some(at), |r| r.of(at));
                self.draw_from(at.map(|t| t - 0.5));
            }
            self.apply_one("vf", vf);
        }
        // (Not before the sound's channels are known: what is done to it
        // depends on them.)
        let sound = self.enhancements.sound_filters(self.state.channels.max(2));
        if self.caps.filters {
            let af = if sound.is_empty() {
                sound
            } else {
                format!("{SOUND_LABEL}{sound}]")
            };
            if !af.is_empty() || self.applied.contains_key("af") {
                self.apply_one("af", af);
            }
        }
        #[cfg(target_os = "android")]
        self.apply_output();
        // mpv keeps a shader file's text by its path, so each text has its
        // own file.
        let mut shaders = shaders;
        if self.enhancements.enabled {
            enhance::add_own(&mut shaders, &self.own_shaders);
        }
        if in_view {
            // After the upscaling, before what is done at the screen's size.
            let at = shaders.iter().take_while(|s| s.name.starts_with("up-"));
            let at = at.count();
            let code = self.view.shader();
            let shader = Shader {
                name: format!("view-{:016x}.glsl", hash(&code)),
                code,
            };
            shaders.insert(at, shader);
        }
        let mut paths = Vec::new();
        for s in shaders {
            let path = self.shader_dir.join(&s.name);
            if !self.shaders_seen.contains(&path) {
                if let Err(e) = std::fs::write(&path, &s.code) {
                    log::warn!("{}: {e}", path.display());
                    continue;
                }
                self.shaders_seen.push(path.clone());
            }
            paths.push(path.to_string_lossy().into_owned());
        }
        self.apply_view();
        // (The view's shader fills the window, and keeps the shape itself. It
        // also draws rightly where mpv keeps it: so it comes first, and goes
        // last, or the picture would be stretched for a moment.)
        if in_view {
            self.apply_one("glsl-shaders", paths.join(":"));
            self.apply_one("keepaspect", "no".into());
        } else {
            self.apply_one("keepaspect", "yes".into());
            self.apply_one("glsl-shaders", paths.join(":"));
        }
    }

    /// Dolby Vision without a usual picture in it: without what goes with
    /// it, it would look green and purple.
    pub fn own_colours(&self) -> bool {
        let s = &self.state;
        match s.video().and_then(|t| t.dolby_vision) {
            Some(5) => true,
            // (With AV1 there are several kinds: only this one is written so.)
            Some(10) => s.full_range,
            _ => false,
        }
    }

    /// Those colours can be made usual ones.
    pub fn converts(&self) -> bool {
        self.caps.dolby_vision && !self.no_dolby_vision
    }

    // ---------------------------------------------------------------- view

    /// Whether a 3D video can be watched as one.
    pub fn can_view(&self) -> bool {
        self.can_view
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn set_view(&mut self, v: View) {
        let whole = self.view.changed() == v.changed() && self.view.lenses == v.lenses;
        self.view = v;
        let resting = self.moved.replace(Instant::now()).is_none();
        if resting {
            self.out_of_step = self.misses >= MISSES;
        }
        if whole && !resting {
            self.apply_view();
        } else {
            self.apply();
        }
    }

    /// It is being moved, or was just now.
    pub fn moving(&self) -> bool {
        self.moved.is_some()
    }

    /// What the window has beside the picture: left, top, right, bottom.
    pub fn edges(&self) -> [i32; 4] {
        if self.can_view && self.view.changed() {
            return [0; 4];
        }
        self.state.margins.map(|m| m.max(0))
    }

    /// How far the picture is turned as it is shown: as the file has it, and
    /// as chosen.
    pub fn turn(&self) -> u32 {
        let e = &self.enhancements;
        (self.state.turned + if e.enabled { e.rotate } else { 0 }) % 360
    }

    /// Width over height of what of the picture is shown, 0 when not known.
    pub fn shown_aspect(&self) -> f64 {
        let shape = self.shape();
        let [l, r, t, b] = shape.crop;
        if self.state.aspect <= 0.0 {
            return 0.0;
        }
        shape.aspect * (1.0 - l - r) / (1.0 - t - b)
    }

    /// The picture's shape as it is shown.
    pub fn shape(&self) -> view::Shape {
        let s = &self.state;
        let pixel = if s.pixel > 0.0 { s.pixel } else { 1.0 };
        let mut aspect = s.shape.width as f64 * pixel / s.shape.height.max(1) as f64;
        let e = &self.enhancements;
        let [l, r, t, b] = [e.crop_left, e.crop_right, e.crop_top, e.crop_bottom].map(|v| {
            if e.enabled {
                v as f64 / 100.0
            } else {
                0.0
            }
        });
        // (The edges are those of the frame before it is turned.)
        let turn = self.turn();
        let crop = match turn {
            90 => [b, t, l, r],
            180 => [r, l, b, t],
            270 => [t, b, r, l],
            _ => [l, r, t, b],
        };
        if turn % 180 == 90 && aspect > 0.0 {
            aspect = 1.0 / aspect;
        }
        if let Some(r) = e.aspect.ratio().filter(|_| e.enabled) {
            aspect = r;
        }
        view::Shape { aspect, crop }
    }

    fn apply_view(&mut self) {
        self.apply_one("panscan", format!("{:.2}", self.view.fill));
        if self.can_view {
            if self.view.changed() {
                let options = self.view.shader_options(&self.shape());
                self.apply_one("glsl-shader-opts", options);
            }
            return;
        }
        // An older libmpv moves the picture by whole pixels of the video.
        let v = self.view;
        self.apply_one("video-zoom", format!("{:.6}", v.zoom.log2()));
        self.apply_one("video-pan-x", format!("{:.6}", v.pan.0));
        self.apply_one("video-pan-y", format!("{:.6}", v.pan.1));
    }

    fn apply_one(&mut self, name: &'static str, value: String) {
        if self.applied.get(name) != Some(&value) {
            self.set(name, &value);
            self.applied.insert(name, value);
        }
    }

    /// Whether frames are made in between.
    pub fn interpolating(&self) -> bool {
        self.enhancements.enabled && self.enhancements.interpolation != Interpolation::Off
    }

    // -------------------------------------------------------------- events

    /// Takes in what happened since the last call.
    pub fn poll(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        if self.moved.is_some_and(|t| t.elapsed() > MOVING) {
            self.moved = None;
            self.apply();
        }
        // (Loading one takes a while, in which mpv gives up on the frames it
        // offered: with nothing moving no other comes, and the screen would
        // stay black. A seek to where it is gets the frame again.)
        if std::mem::take(&mut self.core.retro().loaded) && (self.state.paused || self.state.ended)
        {
            self.command(&["seek", "0", "relative+exact"]);
        }
        let failed = self.core.retro().failed.take();
        if let Some(why) = failed {
            self.apply();
            out.push(Event::Preset(why));
        }
        loop {
            let e = unsafe { &*(self.core.api.wait_event)(self.core.handle, 0.0) };
            match e.id {
                0 | mpv::EVENT_SHUTDOWN => break,
                mpv::EVENT_LOG_MESSAGE => {
                    let l = unsafe { &*(e.data as *const mpv::EventLog) };
                    let (from, text) = unsafe { (mpv::text(l.prefix), mpv::text(l.text)) };
                    let text = text.trim();
                    log::warn!("mpv {from}: {text}");
                    // (What the graphics driver says of a shader it refuses.)
                    if l.log_level <= 20
                        && !self.own_shaders.is_empty()
                        && text.contains("(status=0)")
                    {
                        self.own_failed = true;
                    }
                    if l.log_level <= 20 && self.last_error.is_empty() {
                        self.last_error = text.to_string();
                    }
                }
                mpv::EVENT_SET_PROPERTY_REPLY
                    if e.error < 0 && e.userdata == VF && self.own_colours() && self.converts() =>
                {
                    // (Then the rest of the filters without it.)
                    self.no_dolby_vision = true;
                    self.apply();
                }
                mpv::EVENT_SET_PROPERTY_REPLY if e.error < 0 && e.userdata == AF => {
                    out.push(Event::Trouble(
                        "The sound effects could not be turned on".into(),
                    ));
                }
                mpv::EVENT_SET_PROPERTY_REPLY if e.error < 0 && e.userdata == VF => {
                    out.push(Event::Trouble(if self.enhancements.scripted.is_some() {
                        "The VapourSynth script could not be turned on".into()
                    } else if self.enhancements.upscaler.on() {
                        "Real-ESRGAN could not be turned on".into()
                    } else if self.interpolating() {
                        "The motion interpolation could not be turned on".into()
                    } else {
                        "The deinterlacing could not be turned on".into()
                    }));
                }
                mpv::EVENT_SET_PROPERTY_REPLY | mpv::EVENT_COMMAND_REPLY if e.error < 0 => {
                    log::debug!("mpv: {}", self.core.api.error(e.error));
                }
                mpv::EVENT_GET_PROPERTY_REPLY => {
                    let p = unsafe { &*(e.data as *const mpv::EventProperty) };
                    let name = unsafe { mpv::text(p.name) };
                    if e.error >= 0 && p.format == mpv::FORMAT_STRING && !p.data.is_null() {
                        let value = unsafe { mpv::text(*(p.data as *const *const _)) };
                        self.told.insert(name, value);
                    } else {
                        self.told.remove(&name);
                    }
                }
                mpv::EVENT_COMMAND_REPLY if e.userdata == GO_ON => {
                    unsafe { (self.core.api.hook_continue)(self.core.handle, self.going) };
                }
                mpv::EVENT_HOOK => {
                    let id = unsafe { (*(e.data as *const mpv::EventHook)).id };
                    self.held = Some(id);
                    if self.swapping || !self.is_playing() {
                        self.go_on();
                    } else {
                        self.look_at_tracks();
                    }
                }
                mpv::EVENT_FILE_LOADED if !self.is_playing() => {}
                mpv::EVENT_FILE_LOADED if self.swapping => self.swapped(),
                mpv::EVENT_FILE_LOADED => {
                    self.state.loaded = true;
                    self.last_error.clear();
                    out.push(Event::Loaded);
                }
                mpv::EVENT_END_FILE => {
                    let f = unsafe { &*(e.data as *const mpv::EventEndFile) };
                    // 4: an error. (Its end keeps a file open; another
                    // file or stop is our own doing.)
                    if f.reason == 4 && self.swapping && self.rounds.is_some() {
                        self.give_up_rounds();
                    } else if f.reason == 4 {
                        let mut why = self.core.api.error(f.error);
                        if !self.last_error.is_empty() {
                            why = format!("{why} ({})", self.last_error);
                        }
                        self.state = self.nothing();
                        out.push(Event::Failed(why));
                    }
                }
                mpv::EVENT_PROPERTY_CHANGE => {
                    let p = unsafe { &*(e.data as *const mpv::EventProperty) };
                    let name = unsafe { mpv::text(p.name) };
                    let value = (p.format == mpv::FORMAT_STRING && !p.data.is_null())
                        .then(|| unsafe { mpv::text(*(p.data as *const *const _)) });
                    self.changed(&name, value.as_deref(), &mut out);
                }
                _ => {}
            }
        }
        if std::mem::take(&mut self.own_failed) {
            out.push(Event::ShaderFailed);
        }
        out
    }

    fn changed(&mut self, name: &str, value: Option<&str>, out: &mut Vec<Event>) {
        if !self.state.open && name != "osd-dimensions" {
            return;
        }
        let number = value.and_then(|v| v.parse::<f64>().ok());
        let yes = value == Some("yes");
        // On the way to and from the timeline, and in it, the file is still
        // the one it was.
        if self.swapping && !matches!(name, "pause" | "paused-for-cache") {
            return;
        }
        if self.source.url != self.playing
            && matches!(name, "duration" | "seekable" | "chapter-list")
        {
            return;
        }
        if name == "eof-reached" && yes && self.around_at_end() {
            return;
        }
        let s = &mut self.state;
        match name {
            "time-pos" => {
                let Some(t) = number else { return };
                let before = s.position;
                match &mut self.rounds {
                    Some(r) => s.position = r.place(t),
                    None => {
                        s.position = t;
                        self.passed(before, t);
                    }
                }
            }
            "duration" => s.duration = number.unwrap_or(0.0),
            "pause" if value.is_some() => s.paused = yes,
            "demuxer-start-time" => {
                if self.rounds.is_none() {
                    self.starts_at = number.unwrap_or(0.0);
                }
            }
            "file-format" => {
                if self.rounds.is_none() {
                    self.format = value.unwrap_or("").into();
                }
            }
            "eof-reached" => {
                let was = std::mem::replace(&mut s.ended, yes);
                if yes && !was && s.loaded {
                    out.push(Event::Ended);
                }
            }
            "seekable" => s.seekable = yes,
            "paused-for-cache" => s.buffering = yes,
            "media-title" => s.title = value.unwrap_or("").to_string(),
            "video-codec" => {
                // "h264 (High)", or a long name: the first word says it.
                s.video_codec = value.map(short_codec).unwrap_or_default()
            }
            "audio-codec-name" => s.audio_codec = value.unwrap_or("").to_string(),
            "audio-params/channel-count" => {
                // (The filters count them as they come out, too: those of the
                // file are what is asked.)
                let n = number.unwrap_or(0.0) as u32;
                if n > 0 && self.applied.get("af").is_none_or(|f| f.is_empty()) && n != s.channels {
                    s.channels = n;
                    self.apply();
                }
            }
            "hwdec-current" => s.hwdec = value.unwrap_or("").to_string(),
            "video-params/aspect" => s.aspect = number.unwrap_or(0.0),
            "video-params/stereo-in" => {
                if let Some(v) = value {
                    s.stereo = v.to_string();
                }
            }
            "video-dec-params/rotate" | "video-params/par" => {
                // (Gone for a moment while the decoder changes.)
                let Some(v) = number else { return };
                let old = (s.turned, s.pixel);
                if name.ends_with("par") {
                    s.pixel = v;
                } else {
                    s.turned = v as u32 % 360;
                }
                if old.0 != s.turned {
                    self.apply();
                } else if old != (s.turned, s.pixel) {
                    self.apply_view();
                }
            }
            "osd-dimensions" => {
                let v: serde_json::Value =
                    serde_json::from_str(value.unwrap_or("")).unwrap_or_default();
                let number = |k: &str| v[k].as_i64().unwrap_or(0) as i32;
                let margins = ["ml", "mt", "mr", "mb"].map(number);
                let window = ["w", "h"].map(number);
                (s.margins, s.window) = self.core.told_margins(margins, window);
            }
            "video-params/gamma" => {
                // (Not known of two videos that became one.)
                if let Some(v) = value.filter(|v| *v != "auto" && *v != s.gamma) {
                    s.gamma = v.to_string();
                    self.apply();
                }
            }
            "video-params/colorlevels" => {
                let full = value == Some("full");
                if value.is_some() && std::mem::replace(&mut s.full_range, full) != full {
                    self.apply();
                }
            }
            "video-params/scene-max-r" => s.bright_scenes |= number.is_some_and(|v| v > 0.0),
            "edition-list" => s.titles = value.map(titles).unwrap_or_default(),
            "disc-menu-active" => s.in_menu = yes,
            "chapter-list" => s.chapters = value.map(chapters).unwrap_or_default(),
            // (Once is enough: such a file may have whole pictures as well, and
            // after the filter all of them are.)
            "video-frame-info/interlaced" if yes => self.saw_interlaced(),
            "estimated-display-fps" => {
                let off = |v: f64| (v / self.refresh - 1.0).abs() > OUT_OF_STEP;
                if self.moved.is_some() && !self.out_of_step && number.is_some_and(off) {
                    self.out_of_step = true;
                    self.misses += 1;
                    self.apply();
                }
            }
            "estimated-vf-fps" => s.shown_fps = number.unwrap_or(0.0),
            "track-list" => {
                let new = value.map(tracks).unwrap_or_default();
                s.tracks = if self.rounds.is_some() {
                    rounds::same_tracks(&s.tracks, new)
                } else {
                    new
                };
                if self.own_colours() {
                    self.apply();
                }
            }
            "container-fps" | "width" | "height" => {
                let v = number.unwrap_or(0.0);
                let old = s.shape;
                match name {
                    "container-fps" => s.shape.fps = v,
                    "width" => s.shape.width = v as u32,
                    _ => s.shape.height = v as u32,
                }
                // (Gone for a moment while the decoder changes.)
                if v == 0.0 {
                    s.shape = old;
                } else if s.shape != old && s.shape.width > 0 && s.shape.height > 0 {
                    self.apply();
                }
            }
            _ => {}
        }
    }

    /// The video is interlaced, as its pictures say, or its file.
    pub fn saw_interlaced(&mut self) {
        if self.state.open && !std::mem::replace(&mut self.state.shape.interlaced, true) {
            self.apply();
        }
    }

    // ------------------------------------------------------------- Android

    /// The surface to draw on: a global JNI reference and the window it is,
    /// or 0 and null for none. The player lets go of the one before.
    ///
    /// # Safety
    /// `window` is the `ANativeWindow` of `surface`, alive now.
    #[cfg(target_os = "android")]
    pub unsafe fn set_surface(&mut self, surface: i64, window: *mut c_void) {
        self.surface = surface;
        self.window = window as usize;
        match &self.screen {
            // (Viddy draws it: the new one takes the old one's place.)
            Some(screen) if surface != 0 => {
                screen.place(self.held_window());
                self.set_now("vo", "libmpv");
            }
            Some(screen) => {
                self.set_now("vo", "null");
                screen.place(None);
                self.applied.insert("vo", "null".into());
            }
            None => {
                self.give_surface();
                self.apply_output();
            }
        }
    }

    #[cfg(target_os = "android")]
    fn set_now(&self, name: &str, value: &str) {
        let v = mpv::c(value);
        let mut p = v.as_ptr();
        unsafe {
            (self.core.api.set_property)(
                self.core.handle,
                mpv::c(name).as_ptr(),
                mpv::FORMAT_STRING,
                &mut p as *mut _ as *mut c_void,
            );
        }
    }

    #[cfg(target_os = "android")]
    fn held_window(&self) -> Option<screen::Place> {
        (self.window != 0)
            // SAFETY: as `set_surface` was promised.
            .then(|| screen::Place::Window(unsafe { Window::hold(self.window as *mut c_void) }))
    }

    /// Gives mpv the surface to draw on itself, or takes it away.
    #[cfg(target_os = "android")]
    fn give_surface(&mut self) {
        let mut wid = self.surface;
        if wid == 0 {
            self.set_now("vo", "null");
            self.set_now("force-window", "no");
        }
        unsafe {
            (self.core.api.set_property)(
                self.core.handle,
                c"wid".as_ptr(),
                mpv::FORMAT_INT64,
                &mut wid as *mut _ as *mut c_void,
            );
        }
        if wid != 0 {
            self.set_now("force-window", "yes");
            self.set_now("vo", "gpu");
            self.applied.insert("vo", "gpu".into());
        }
    }

    /// Whether Viddy draws the surface, for a preset. (Not over Dolby
    /// Vision's colours where they can't be converted.)
    #[cfg(target_os = "android")]
    fn wants_screen(&self) -> bool {
        self.core.wanted().is_some() && !(self.own_colours() && !self.converts())
    }

    /// Who draws the surface: mpv itself, or for a preset Viddy. Dolby
    /// Vision's own colours only mpv's newer output knows: it draws as long
    /// as such a video is open.
    #[cfg(target_os = "android")]
    fn apply_output(&mut self) {
        let preset = self.wants_screen();
        if preset && self.screen.is_none() && self.surface != 0 {
            // (mpv lets go of the surface before another takes it.)
            self.set_now("vo", "null");
            match screen::Screen::start(self.core.clone()) {
                Ok(screen) => {
                    screen.size(self.surface_size.0, self.surface_size.1);
                    screen.place(self.held_window());
                    self.screen = Some(screen);
                    self.set_now("force-window", "yes");
                    self.set_now("vo", "libmpv");
                    self.applied.insert("vo", "libmpv".into());
                }
                Err(e) => {
                    self.core.preset_failed(format!("{e:#}"));
                    self.give_surface();
                }
            }
        } else if !preset && self.screen.is_some() {
            self.set_now("vo", "null");
            self.screen = None;
            self.give_surface();
        }
        if self.screen.is_none() && self.surface != 0 {
            let vo = if self.own_colours() {
                "gpu-next"
            } else {
                "gpu"
            };
            self.apply_one("vo", vo.into());
        }
    }

    #[cfg(target_os = "android")]
    pub fn set_surface_size(&mut self, w: i32, h: i32) {
        self.surface_size = (w.max(0) as u32, h.max(0) as u32);
        if let Some(screen) = &self.screen {
            screen.size(self.surface_size.0, self.surface_size.1);
        }
        self.set("android-surface-size", &format!("{w}x{h}"));
    }

    /// Draws the picture once more, also while paused: the first ones after
    /// the surface changed its size may land in buffers still of the old
    /// one, and look torn to pieces.
    #[cfg(target_os = "android")]
    pub fn redraw(&self, turn: u32) {
        // (mpv draws again when the picture moves: by nothing one sees.)
        let by = if turn % 2 == 0 { "0.000001" } else { "0" };
        self.set("video-pan-x", by);
        if let Some(screen) = &self.screen {
            screen.draw();
        }
    }
}

fn hash(text: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// From 0.42 on, mpv's shaders take values while they run.
fn new_enough(version: &str) -> bool {
    let v = version.trim_start_matches("mpv").trim();
    let mut n = v
        .trim_start_matches('v')
        .split(|c: char| !c.is_ascii_digit())
        .map(|n| n.parse::<u32>().ok());
    match (n.next().flatten(), n.next().flatten()) {
        (Some(major), Some(minor)) => (major, minor) >= (0, 42),
        // (Built from its newest source.)
        _ => !v.is_empty(),
    }
}

fn short_codec(v: &str) -> String {
    let v = v.split([' ', '/']).next().unwrap_or(v);
    match v {
        "h264" => "H.264".into(),
        "hevc" => "H.265".into(),
        v => v.to_uppercase(),
    }
}

fn tracks(json: &str) -> Vec<Track> {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let text = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
    v.as_array()
        .into_iter()
        .flatten()
        .map(|t| Track {
            id: t["id"].as_i64().unwrap_or(0),
            kind: text(&t["type"]),
            title: text(&t["title"]),
            lang: text(&t["lang"]),
            codec: text(&t["codec"]),
            profile: text(&t["codec-profile"]),
            selected: t["selected"].as_bool().unwrap_or(false),
            external: t["external-filename"].as_str().map(String::from),
            art: t["albumart"].as_bool().unwrap_or(false),
            stream: t["ff-index"].as_u64().map(|i| i as u32),
            size: (
                t["demux-w"].as_u64().unwrap_or(0) as u32,
                t["demux-h"].as_u64().unwrap_or(0) as u32,
            ),
            fps: t["demux-fps"].as_f64().unwrap_or(0.0),
            dolby_vision: t["dolby-vision-profile"].as_u64().map(|p| p as u32),
        })
        .collect()
}

fn chapters(json: &str) -> Vec<(f64, String)> {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let name = c["title"].as_str().unwrap_or("").trim();
            Some((c["time"].as_f64()?, name.to_string()))
        })
        .collect()
}

/// A disc's videos: mpv has them as editions, "title: 3 (01:32:05.120)"...
fn titles(json: &str) -> Vec<(u32, f64)> {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let of = e["title"].as_str()?.strip_prefix("title: ")?;
            let time = of.split_once('(')?.1.split_once(')')?.0;
            let mut seconds = 0.0;
            for part in time.split(':') {
                seconds = seconds * 60.0 + part.parse::<f64>().ok()?;
            }
            Some((e["id"].as_u64()? as u32, seconds))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{new_enough, titles};

    #[test]
    fn a_discs_videos() {
        let json = r#"[{"id":0,"title":"title: 1 (01:32:05.500)"},
            {"id":4,"title":"title: 5 (00:00:06.000) (00004.mpls)"},{"id":5,"title":"Disc Menu"}]"#;
        assert_eq!(titles(json), [(0, 5525.5), (4, 6.0)]);
        assert!(
            titles(r#"[{"id":0,"title":"Director's cut"}]"#).is_empty() && titles("").is_empty()
        );
    }

    #[test]
    fn versions() {
        assert!(new_enough("mpv v0.42.0") && new_enough("mpv 1.0") && new_enough("mpv git-abc"));
        assert!(!new_enough("mpv 0.37.0") && !new_enough(""));
    }
}
