//! Viddy's player: libmpv behind a small interface that knows nothing of
//! any window. It draws into an OpenGL texture of whoever shows it
//! ([`Renderer`]: the desktop window today, a screen in a VR room later),
//! or straight onto an Android surface.
//!
//! Every call returns at once; what comes of it shows in [`State`] after
//! the `wake` callback, once [`Player::poll`] has been called.

mod mpv;
mod render;
mod rounds;
pub mod session;

pub use render::Renderer;

use anyhow::{ensure, Result};
use rounds::Rounds;
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use viddy_core::enhance::{Caps, Enhancements, Interpolation, Playback, VideoShape};
use viddy_core::export::Source;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Track {
    pub id: i64,
    /// "video", "audio", "sub".
    pub kind: String,
    pub title: String,
    pub lang: String,
    pub codec: String,
    pub selected: bool,
    pub external: Option<String>,
    /// A cover picture.
    pub art: bool,
    /// ffprobe's number of the stream.
    pub stream: Option<u32>,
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
    /// How it is decoded ("vaapi", "no").
    pub hwdec: String,
    /// The shape of the picture as shown.
    pub aspect: f64,
    /// Frames a second after the filters.
    pub shown_fps: f64,
    pub ab: (Option<f64>, Option<f64>),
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
    pub fn of<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a Track> {
        self.tracks.iter().filter(move |t| t.kind == kind)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Opened, and about to play.
    Loaded,
    /// Played to its end.
    Ended,
    /// It can't be played.
    Failed(String),
    /// An enhancement could not be turned on.
    Trouble(String),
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
    /// Where the file's own clock starts (not 0 in a .ts).
    starts_at: f64,
    /// The container, as mpv calls it.
    format: String,
    sought: Option<Instant>,
    last_error: String,
    // (Freed after the core, which calls it.)
    _wake: Arc<Box<dyn Fn() + Send + Sync>>,
}

/// Marks the reply to setting the filters.
const VF: u64 = 7;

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
    "video-params/aspect",
    "estimated-vf-fps",
    "video-codec",
    "audio-codec-name",
    "hwdec-current",
    "demuxer-start-time",
    "file-format",
];

/// Does what has to be done before any other thread runs: says where the
/// RIFE filter is.
#[cfg(not(target_os = "android"))]
pub fn prepare() {
    if let Some(b) = viddy_core::tools::bundle_dir() {
        std::env::set_var("FREI0R_PATH", b.join("lib"));
    }
}

/// What this machine can do. Looks for a GPU: takes a moment.
#[cfg(not(target_os = "android"))]
pub fn find_caps() -> (Caps, Option<String>) {
    let gpu = if viddy_core::tools::bundle_dir().is_some() {
        mpv::rife_gpu()
    } else {
        None
    };
    let caps = Caps {
        filters: true,
        rife: gpu.is_some(),
        compute: true,
    };
    (caps, gpu)
}

impl Player {
    pub fn new(o: Options) -> Result<Player> {
        let api = mpv::api()?;
        // mpv refuses to start where numbers are written with a comma.
        unsafe { libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr()) };
        let handle = unsafe { (api.create)() };
        ensure!(!handle.is_null(), "libmpv does not start");
        let core = Arc::new(Core { api, handle });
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
            ("dscale", "mitchell"),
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
            (api.set_wakeup_callback)(handle, Some(wake), Arc::as_ptr(&wake_fn) as *mut c_void);
        }
        std::fs::create_dir_all(&o.shader_dir)?;
        Ok(Player {
            core,
            state: State::default(),
            caps: o.caps,
            hardware: o.hardware_decoding,
            shader_dir: o.shader_dir,
            enhancements: Enhancements::default(),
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
            starts_at: 0.0,
            format: String::new(),
            sought: None,
            last_error: String::new(),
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
        let id = if name == "vf" { VF } else { 0 };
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

    fn command(&self, args: &[&str]) {
        let owned: Vec<_> = args.iter().map(|a| mpv::c(a)).collect();
        let mut p: Vec<_> = owned.iter().map(|a| a.as_ptr()).collect();
        p.push(std::ptr::null());
        let r = unsafe { (self.core.api.command_async)(self.core.handle, 0, p.as_ptr()) };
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
        self.set("sid", "auto");
        self.set("sub-delay", "0");
        self.set("audio-delay", "0");
        self.set("pause", if paused { "yes" } else { "no" });
        self.command(&["loadfile", &s.url, "replace"]);
        self.source = s.clone();
        self.playing = s.url.clone();
        self.last_error.clear();
        self.state = State {
            open: true,
            paused,
            title: title.to_string(),
            ..State::default()
        };
    }

    pub fn stop(&mut self) {
        self.command(&["stop"]);
        self.forget_rounds();
        self.state = State::default();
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
                Some(t) => self.command(&["seek", &format!("{t:.3}"), "absolute+exact"]),
                None => self.leave_rounds(to),
            }
        } else {
            self.command(&["seek", &format!("{to:.3}"), how]);
        }
        self.state.position = to;
        self.state.ended = false;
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

    pub fn set_repeat(&mut self, on: bool) {
        self.repeat = on;
        if self.rounds.is_none() {
            self.set("loop-file", if on { "inf" } else { "no" });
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
    pub fn set_audio_delay(&self, seconds: f64) {
        self.set("audio-delay", &format!("{seconds:.3}"));
    }
    pub fn set_sub_scale(&self, scale: f32) {
        self.set("sub-scale", &format!("{scale:.2}"));
    }

    // -------------------------------------------------------- enhancements

    pub fn set_enhancements(&mut self, e: &Enhancements) {
        self.enhancements = *e;
        self.apply();
    }

    pub fn set_caps(&mut self, caps: Caps) {
        self.caps = caps;
        self.apply();
    }

    pub fn set_hardware_decoding(&mut self, on: bool) {
        self.hardware = on;
        self.apply();
    }

    /// The screen's refresh rate, for blending frames in step with it.
    pub fn set_refresh_rate(&mut self, hz: f64) {
        if hz > 0.0 && (hz - self.refresh).abs() > 0.01 {
            self.refresh = hz;
            self.set("display-fps-override", &format!("{hz:.4}"));
        }
    }

    fn apply(&mut self) {
        let known = self.state.shape.width > 0;
        let Playback { props, shaders, vf } =
            self.enhancements.playback(&self.state.shape, self.caps);
        for (name, mut value) in props {
            if name == "hwdec" && !self.hardware {
                value = "no".into();
            }
            // (Frames waiting in memory, not in the few the chip has.)
            if name == "hwdec" && value == "auto" && self.rounds.is_some() {
                value = "auto-copy".into();
            }
            // Without a file there is no size to crop.
            if name == "video-crop" && !known {
                continue;
            }
            // (Cleared, a crop is not "": that is refused.)
            if name == "video-crop" && value.is_empty() {
                value = "0x0+0+0".into();
            }
            self.apply_one(name, value);
        }
        if known || vf.is_empty() {
            self.apply_one("vf", vf);
        }
        // mpv keeps a shader file's text by its path, so each text has its
        // own file.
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
        self.apply_one("glsl-shaders", paths.join(":"));
    }

    fn apply_one(&mut self, name: &'static str, value: String) {
        if self.applied.get(name) != Some(&value) {
            self.set(name, &value);
            self.applied.insert(name, value);
        }
    }

    /// Whether frames are made in between, or blended.
    pub fn interpolating(&self) -> bool {
        self.enhancements.enabled && self.enhancements.interpolation != Interpolation::Off
    }

    // -------------------------------------------------------------- events

    /// Takes in what happened since the last call.
    pub fn poll(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        loop {
            let e = unsafe { &*(self.core.api.wait_event)(self.core.handle, 0.0) };
            match e.id {
                0 | mpv::EVENT_SHUTDOWN => break,
                mpv::EVENT_LOG_MESSAGE => {
                    let l = unsafe { &*(e.data as *const mpv::EventLog) };
                    let (from, text) = unsafe { (mpv::text(l.prefix), mpv::text(l.text)) };
                    let text = text.trim();
                    log::warn!("mpv {from}: {text}");
                    if l.log_level <= 20 && self.last_error.is_empty() {
                        self.last_error = text.to_string();
                    }
                }
                mpv::EVENT_SET_PROPERTY_REPLY if e.error < 0 && e.userdata == VF => {
                    out.push(Event::Trouble(
                        "The motion interpolation could not be turned on".into(),
                    ));
                }
                mpv::EVENT_SET_PROPERTY_REPLY | mpv::EVENT_COMMAND_REPLY if e.error < 0 => {
                    log::debug!("mpv: {}", self.core.api.error(e.error));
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
                        self.state = State::default();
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
        out
    }

    fn changed(&mut self, name: &str, value: Option<&str>, out: &mut Vec<Event>) {
        if !self.state.open {
            return;
        }
        let number = value.and_then(|v| v.parse::<f64>().ok());
        let yes = value == Some("yes");
        // On the way to and from the timeline, and in it, the file is still
        // the one it was.
        if self.swapping && !matches!(name, "pause" | "paused-for-cache") {
            return;
        }
        if self.source.url != self.playing && matches!(name, "duration" | "seekable") {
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
            "hwdec-current" => s.hwdec = value.unwrap_or("").to_string(),
            "video-params/aspect" => s.aspect = number.unwrap_or(0.0),
            "estimated-vf-fps" => s.shown_fps = number.unwrap_or(0.0),
            "track-list" => {
                let new = value.map(tracks).unwrap_or_default();
                s.tracks = if self.rounds.is_some() {
                    rounds::same_tracks(&s.tracks, new)
                } else {
                    new
                };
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

    // ------------------------------------------------------------- Android

    /// The surface to draw on: a global JNI reference, or 0 for none.
    /// `configure` waits until the player has let go of the old one.
    #[cfg(target_os = "android")]
    pub fn set_surface(&self, surface: i64, vo: &str) {
        let now = |name: &str, value: &str| {
            let v = mpv::c(value);
            let mut p = v.as_ptr();
            unsafe {
                (self.core.api.set_property)(
                    self.core.handle,
                    mpv::c(name).as_ptr(),
                    mpv::FORMAT_STRING,
                    &mut p as *mut _ as *mut c_void,
                )
            }
        };
        let mut wid = surface;
        if surface == 0 {
            now("vo", "null");
            now("force-window", "no");
        }
        unsafe {
            (self.core.api.set_property)(
                self.core.handle,
                c"wid".as_ptr(),
                mpv::FORMAT_INT64,
                &mut wid as *mut _ as *mut c_void,
            );
        }
        if surface != 0 {
            now("force-window", "yes");
            now("vo", vo);
        }
    }

    #[cfg(target_os = "android")]
    pub fn set_surface_size(&self, w: i32, h: i32) {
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
            selected: t["selected"].as_bool().unwrap_or(false),
            external: t["external-filename"].as_str().map(String::from),
            art: t["albumart"].as_bool().unwrap_or(false),
            stream: t["ff-index"].as_u64().map(|i| i as u32),
        })
        .collect()
}
