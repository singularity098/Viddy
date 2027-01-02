//! Viddy's session (`viddy_player::session`) for the Kotlin app: calls go
//! in through [`Engine`], and what there is to show comes back through the
//! [`Listener`], each part only when it has changed.

#[cfg(target_os = "android")]
mod java;
mod shares;

pub use shares::Vault;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use viddy_core::enhance::{
    self, Aspect, Caps, Deinterlace, Interpolation, Look, ToneCurve, INTERPOLATION_HEIGHTS,
    LOOK_LINES, SLIDERS,
};
use viddy_core::export::{Container, VideoCodec, HEIGHTS, QUALITIES};
use viddy_core::formats::{self, Kind};
use viddy_core::online::{Cookies, SAVE_AS};
use viddy_core::process::Cancel;
use viddy_core::settings::{pitch_label, speed_label, ReplayGain};
use viddy_core::tools::{self, Tool, Tools};
use viddy_core::view::{Layout, Projection};
use viddy_core::{browse, files, lang, subs, time};
use viddy_player::session::{
    slider_at, slider_value, ExportChoices, JobState, Notice, Repeat, Session,
};

uniffi::setup_scaffolding!();

#[derive(Debug, uniffi::Error)]
#[uniffi(flat_error)]
pub enum Failure {
    Failed(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Failure::Failed(t) = self;
        f.write_str(t)
    }
}

impl From<anyhow::Error> for Failure {
    fn from(e: anyhow::Error) -> Self {
        Failure::Failed(format!("{e:#}"))
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum PlayState {
    Closed,
    Playing,
    Paused,
}

/// What plays. (The labels are ready to show.)
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct NowState {
    pub state: PlayState,
    pub title: String,
    pub info: String,
    /// "Upscaling on the GPU", while there is any.
    pub worked_out: String,
    pub path: Option<String>,
    /// Counts up with every one opened, also the same again.
    pub opened: u32,
    pub has_video: bool,
    pub buffering: bool,
    /// Seconds.
    pub position: f64,
    pub duration: f64,
    pub elapsed: String,
    pub total: String,
    pub seekable: bool,
    /// Width over height, 0 when not known.
    pub aspect: f64,
    /// Frames a second as played, 0 when not known.
    pub fps: f64,
    pub a: Option<f64>,
    pub b: Option<f64>,
    pub muted: bool,
    pub volume: f32,
    /// The whole video is repeated.
    pub repeat: bool,
    /// The repeat button sets A and B.
    pub repeat_part: bool,
    pub speed: f64,
    pub speed_text: String,
    pub pitch: i32,
    pub pitch_text: String,
    pub sounds: Vec<String>,
    pub sound: i32,
    pub subtitle: i32,
    pub sub_delay: String,
    pub sub_size: String,
    pub sound_delay: String,
    pub enhanced: bool,
    pub subtitles_hidden: bool,
    /// "0:00 · The Opening", and which of them it is in (or -1).
    pub chapters: Vec<String>,
    pub chapter: i32,
    /// Auto, On, Off.
    pub deinterlace: u32,
    /// The picture fills the screen, its edges cut off.
    pub filled: bool,
}

/// What is told of the video: names and values, under a title.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct InfoSection {
    pub title: String,
    pub rows: Vec<InfoRow>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct InfoRow {
    pub name: String,
    pub value: String,
}

/// How to save what shows: its name, and what of the surface isn't picture.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PictureToSave {
    pub name: String,
    pub edges: Edges,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Slider {
    pub label: String,
    /// 0..1 along its way, and where it rests.
    pub value: f32,
    pub rest: f32,
    pub text: String,
    /// Which tab of the effects it is on.
    pub tab: u32,
    /// A band of the equalizer: a bar standing up.
    pub band: bool,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct OptionRow {
    pub label: String,
    pub detail: String,
    pub enabled: bool,
    /// The names of its versions, if there are several.
    pub versions: Vec<String>,
}

/// A folder or preset of RetroArch's.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PresetChoice {
    pub name: String,
    pub folder: bool,
    pub on: bool,
}

/// One of your own shaders.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ShaderChoice {
    pub name: String,
    /// Its place among those on, from 1; 0 where it is off.
    pub order: u32,
    pub enabled: bool,
}

/// One of the kinds the shaders and the upscaling are sorted into.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ShaderGroup {
    pub label: String,
    pub on: bool,
    /// What is chosen in it, "" for nothing.
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct EnhanceState {
    pub enabled: bool,
    /// The equalizer is in use.
    pub eq_on: bool,
    pub sliders: Vec<Slider>,
    pub upscalers: Vec<OptionRow>,
    pub upscaler: u32,
    pub upscaler_version: u32,
    /// Some effect, the motion, the upscaling: on.
    pub effects_on: bool,
    pub motion_on: bool,
    pub upscale_on: bool,
    /// The upscaling or a shader is on.
    pub shaders_on: bool,
    /// In the order they are applied in; VapourSynth, for the desktop, last.
    pub shader_groups: Vec<ShaderGroup>,
    pub looks: Vec<OptionRow>,
    /// Which of these filters are on: any number of them.
    pub looks_on: Vec<bool>,
    /// A filter that is on draws in lines, and how many there may be.
    pub lined: bool,
    pub line_counts: Vec<u32>,
    pub look_lines: u32,
    pub curved: bool,
    pub shaders: Vec<ShaderChoice>,
    pub shader_note: String,
    pub shader_folder_set: bool,
    pub presets: Vec<PresetChoice>,
    pub preset_note: String,
    /// The folder looked at, "" at the top.
    pub presets_at: String,
    pub presets_search: String,
    pub preset_folder_set: bool,
    /// Why there are no VapourSynth scripts here.
    pub script_note: String,
    pub tone_curves: Vec<OptionRow>,
    pub tone_curve: u32,
    pub peak_detect: bool,
    pub hdr_note: String,
    /// Quarter turns, clockwise.
    pub rotation: u32,
    pub flip_h: bool,
    pub flip_v: bool,
    pub aspects: Vec<String>,
    pub aspect: u32,
    pub auto_crop: bool,
    pub crop_note: String,
    pub ivtc: bool,
    pub interpolations: Vec<OptionRow>,
    pub interpolation: u32,
    pub factor: u32,
    pub heights: Vec<String>,
    pub height: u32,
    pub motion_status: String,
    pub upscale_status: String,
}

/// Where one looks: zoomed into the picture, or around in a 3D video.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LookState {
    /// Dragging moves it.
    pub movable: bool,
    /// Inside a VR video.
    pub inside: bool,
    /// "2.5×", or the angle seen.
    pub text: String,
    /// Watched as 3D.
    pub on: bool,
    pub kinds: Vec<String>,
    pub kind: u32,
    pub layouts: Vec<String>,
    pub layout: u32,
    /// What the two eyes' pictures are called.
    pub pictures: Vec<String>,
    pub second: bool,
    pub squeezed: bool,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Edges {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct JobRow {
    pub id: i32,
    pub title: String,
    pub text: String,
    pub fraction: f32,
    pub running: bool,
    pub failed: bool,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FormatRow {
    pub label: String,
    pub with_sound: bool,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct AddressState {
    pub busy: bool,
    pub error: String,
    pub found: bool,
    pub title: String,
    pub detail: String,
    /// A playlist's videos: (title, address).
    pub entries: Vec<EntryRow>,
    pub videos: Vec<FormatRow>,
    pub first_video: i32,
    pub first_sound: i32,
    pub sounds: Vec<String>,
    pub containers: Vec<String>,
    pub has_subtitles: bool,
    pub folder: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct EntryRow {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DirRow {
    pub label: String,
    pub path: String,
    pub home: bool,
    /// On a network share.
    pub remote: bool,
}

/// A server with network shares whose login is kept.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SignedIn {
    pub server: String,
    pub user: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SettingsState {
    pub video_dirs: Vec<DirRow>,
    pub servers: Vec<SignedIn>,
    pub show_all: bool,
    pub close_at_end: bool,
    pub close_only_outside: bool,
    pub hardware: bool,
    pub background: bool,
    pub match_rate: bool,
    pub audio_languages: Vec<String>,
    pub audio_language: u32,
    pub subtitle_languages: Vec<String>,
    pub subtitle_language: u32,
    pub replaygains: Vec<String>,
    pub replaygain: u32,
    pub theme: String,
    pub download_dir: String,
    /// None: exports go beside the video.
    pub export_dir: Option<String>,
    /// Where your own shaders are, if chosen.
    pub shader_folder: Option<String>,
    /// Where RetroArch's presets are, if chosen.
    pub preset_folder: Option<String>,
    pub version: String,
    pub config_path: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum FileKind {
    Folder,
    Video,
    Sound,
    Subtitle,
    Other,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FileRow {
    pub name: String,
    pub path: String,
    pub kind: FileKind,
    pub detail: String,
}

/// One level of a folder's path.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Level {
    pub label: String,
    pub path: String,
}

/// Where a typed path leads.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Typed {
    pub path: String,
    /// A file, to be played; else a folder, to be shown.
    pub file: bool,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Folder {
    pub path: String,
    /// Its path's levels, from the top (the device's storage as one).
    pub levels: Vec<Level>,
    pub name: String,
    pub parent: Option<String>,
    pub files: Vec<FileRow>,
    pub error: String,
    /// On a network share.
    pub remote: bool,
    /// Signing in to the share (as another user than `user`) may help.
    pub sign_in: bool,
    /// Who is signed in there ("": nobody).
    pub user: String,
}

/// What came of signing in to a network share.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ShareOpened {
    /// Its folder, if it worked.
    pub path: String,
    /// What went wrong, or "".
    pub error: String,
}

/// What the export dialog offers and starts with.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ExportOptions {
    pub containers: Vec<String>,
    pub extensions: Vec<String>,
    /// Which of them hold only sound.
    pub sound_only: Vec<bool>,
    pub codecs: Vec<String>,
    pub qualities: Vec<String>,
    pub heights: Vec<String>,
    /// "0:10 to 0:25", or "" without A and B.
    pub range: String,
    /// What changes with the enhancements, and without.
    pub with_enhancements: String,
    pub without_enhancements: String,
    pub pick: ExportPick,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ExportPick {
    pub encode: bool,
    pub enhance: bool,
    pub container: u32,
    pub codec: u32,
    pub quality: u32,
    pub height: u32,
    pub hardware: bool,
    pub range: bool,
    pub name: String,
    pub folder: String,
}

impl ExportPick {
    fn choices(&self) -> ExportChoices {
        ExportChoices {
            encode: self.encode,
            enhance: self.enhance,
            container: self.container as usize,
            codec: self.codec as usize,
            quality: self.quality as usize,
            height: self.height as usize,
            hardware: self.hardware,
            range: self.range,
            name: self.name.clone(),
            dir: PathBuf::from(&self.folder),
        }
    }
}

/// A program of the app's package: what to run it with.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Program {
    pub program: String,
    pub args: Vec<String>,
}

#[uniffi::export(callback_interface)]
pub trait Listener: Send + Sync {
    fn now(&self, state: NowState);
    fn enhance(&self, state: EnhanceState);
    fn look(&self, state: LookState);
    fn jobs(&self, rows: Vec<JobRow>);
    fn address(&self, state: AddressState);
    fn settings(&self, state: SettingsState);
    /// How large the export in the dialog will be, in words.
    fn estimate(&self, text: String);
    fn toast(&self, text: String, error: bool);
    /// The video has ended, and the app is to close then.
    fn close(&self);
}

#[derive(Default)]
struct Sent {
    now: Option<NowState>,
    enhance: Option<EnhanceState>,
    look: Option<LookState>,
    jobs: Option<Vec<JobRow>>,
    address: Option<AddressState>,
    settings: Option<SettingsState>,
    estimate: Option<String>,
}

struct Inner {
    session: Session,
    listener: Box<dyn Listener>,
    sent: Sent,
}

#[derive(uniffi::Object)]
pub struct Engine {
    inner: Arc<Mutex<Inner>>,
    /// The device's shared storage.
    storage: PathBuf,
    /// Stops the search under way.
    searching: Mutex<Cancel>,
    /// Kept so the poll thread goes on.
    _poke: Sender<()>,
}

/// The formats Android's own font folder has for scripts, for subtitles.
fn fonts(dir: &Path) {
    let link = |from: &str, to: PathBuf| {
        #[cfg(unix)]
        if Path::new(from).is_file() && !to.exists() {
            let _ = std::os::unix::fs::symlink(from, to);
        }
    };
    let _ = std::fs::create_dir_all(dir.join("fonts"));
    link(
        "/system/fonts/Roboto-Regular.ttf",
        dir.join("fonts/Roboto-Regular.ttf"),
    );
    // What Roboto lacks: this one has the most scripts.
    link(
        "/system/fonts/NotoSansCJK-Regular.ttc",
        dir.join("subfont.ttf"),
    );
}

/// The certificates the system trusts, in one file, as FFmpeg wants them.
fn certificates(to: &Path) -> bool {
    let mut all = String::new();
    for dir in [
        "/apex/com.android.conscrypt/cacerts",
        "/system/etc/security/cacerts",
    ] {
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let text = std::fs::read(f.path()).unwrap_or_default();
            let text = String::from_utf8_lossy(&text);
            const END: &str = "-----END CERTIFICATE-----";
            if let (Some(a), Some(b)) = (text.find("-----BEGIN CERTIFICATE-----"), text.find(END)) {
                all.push_str(&text[a..b + END.len()]);
                all.push('\n');
            }
        }
        if !all.is_empty() {
            break;
        }
    }
    !all.is_empty() && std::fs::write(to, all).is_ok()
}

fn options(files: &Path) -> Vec<(String, String)> {
    let mpv = files.join("mpv");
    fonts(&mpv);
    let pem = mpv.join("cacert.pem");
    let path = |p: &Path| p.to_string_lossy().into_owned();
    let mut out: Vec<(String, String)> = [
        ("vo", "null"),
        ("gpu-context", "android"),
        ("opengl-es", "yes"),
        ("ao", "audiotrack,opensles"),
        ("force-window", "no"),
        ("sub-font", "Roboto"),
        // Phones are easily asked too much with the desktop's.
        ("scale", "spline36"),
        ("demuxer-max-bytes", "64MiB"),
        ("demuxer-max-back-bytes", "32MiB"),
        ("config", "yes"),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .to_vec();
    out.push(("config-dir".into(), path(&mpv)));
    out.push(("sub-fonts-dir".into(), path(&mpv.join("fonts"))));
    if certificates(&pem) {
        out.push(("tls-ca-file".into(), path(&pem)));
        out.push(("tls-verify".into(), "yes".into()));
    }
    out
}

/// The player's FFmpeg has only the filters that are built for it
/// (android/build-avfilter.sh); they count as there when the motion's is.
fn caps() -> Caps {
    #[cfg(target_os = "android")]
    let motion = java::find_motion_filter();
    #[cfg(not(target_os = "android"))]
    let motion = false;
    Caps {
        filters: motion,
        motion,
        ..Caps::default()
    }
}

#[uniffi::export]
impl Engine {
    /// `files`: the app's own folder; `storage`: the shared storage;
    /// `vault`: what encrypts the network shares' logins kept in `files`.
    #[uniffi::constructor]
    pub fn new(
        files: String,
        storage: String,
        vault: Box<dyn Vault>,
        listener: Box<dyn Listener>,
    ) -> Result<Arc<Engine>, Failure> {
        #[cfg(target_os = "android")]
        android_logger::init_once(
            android_logger::Config::default()
                .with_max_level(log::LevelFilter::Info)
                .with_tag("viddy"),
        );
        let files = PathBuf::from(files);
        viddy_core::settings::set_home(&files);
        shares::start(&viddy_core::settings::config_dir(), vault);
        let first = !viddy_core::settings::Settings::path().exists();
        let (poke, poked) = channel::<()>();
        let wake = Mutex::new(poke.clone());
        let mut session = Session::new(
            Arc::new(move || {
                let _ = wake.lock().unwrap().send(());
            }),
            options(&files),
            caps(),
        )?;
        let storage = PathBuf::from(storage);
        let s = &mut session.settings;
        if first {
            // (The phone's own volume keys do this.)
            s.volume = 1.0;
            s.video_dirs = ["Movies", "DCIM", "Download"]
                .iter()
                .map(|d| storage.join(d))
                .collect();
        }
        if s.video_dirs.is_empty() {
            s.video_dirs.push(storage.clone());
        }
        s.download_dir.get_or_insert_with(|| storage.join("Movies"));
        let inner = Arc::new(Mutex::new(Inner {
            session,
            listener,
            sent: Sent::default(),
        }));
        inner.lock().unwrap().push();
        // What the player and the jobs tell of, on a thread of its own:
        // mpv calls `wake` in the middle of things.
        let weak = Arc::downgrade(&inner);
        std::thread::spawn(move || {
            while poked.recv().is_ok() {
                while poked.try_recv().is_ok() {}
                let Some(inner) = weak.upgrade() else { return };
                lock(&inner).poll();
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        });
        Ok(Arc::new(Engine {
            inner,
            storage,
            searching: Mutex::default(),
            _poke: poke,
        }))
    }

    /// Where the programs of the app's package are; `env` for all of them.
    /// `filters` is the folder with the libavfilter that can load the motion
    /// filter, for exports with that. Slow: it is tried first.
    #[allow(clippy::too_many_arguments)]
    pub fn set_tools(
        &self,
        ffmpeg: String,
        ffprobe: String,
        ytdlp: Program,
        qjs: String,
        env: std::collections::HashMap<String, String>,
        filters: String,
    ) {
        let env: Vec<_> = env.into_iter().collect();
        let tool = |program: String, args| {
            Some(Tool {
                program: program.into(),
                args,
                env: env.clone(),
            })
        };
        let mut motion = tool(ffmpeg.clone(), Vec::new());
        for (name, value) in motion.iter_mut().flat_map(|t| &mut t.env) {
            if name == "LD_LIBRARY_PATH" {
                *value = format!("{filters}:{value}");
            }
        }
        let mut tools = Tools {
            ffmpeg: tool(ffmpeg, Vec::new()),
            ffmpeg_motion: None,
            ffprobe: tool(ffprobe, Vec::new()),
            ytdlp: tool(ytdlp.program, ytdlp.args),
            qjs: Some(qjs.into()),
        };
        tools::set(tools.clone());
        match viddy_core::export::motion_works_in(motion.clone()) {
            Ok(()) => {
                tools.ffmpeg_motion = motion;
                tools::set(tools);
            }
            Err(e) => log::warn!("no motion filter in exports: {e}"),
        }
    }

    pub fn ytdlp_version(&self) -> Option<String> {
        tools::ytdlp_version()
    }

    /// The surface to draw on (from `Native.hold`), or 0 for none: when this
    /// returns, the one before is no longer used.
    pub fn set_surface(&self, held: i64) {
        #[cfg(target_os = "android")]
        self.with(|s| {
            let (surface, window) = java::raw(held);
            // SAFETY: the window is the held surface's, until Kotlin lets go.
            unsafe { s.player.set_surface(surface, window) }
        });
        #[cfg(not(target_os = "android"))]
        let _ = held;
    }

    pub fn set_surface_size(&self, w: i32, h: i32) {
        #[cfg(target_os = "android")]
        self.with(|s| s.player.set_surface_size(w, h));
        #[cfg(not(target_os = "android"))]
        let _ = (w, h);
    }

    /// Draws once more; `turn` counts up from 0, to an even number of times.
    pub fn redraw(&self, turn: u32) {
        #[cfg(target_os = "android")]
        self.with(|s| s.player.redraw(turn));
        #[cfg(not(target_os = "android"))]
        let _ = turn;
    }

    pub fn set_refresh_rate(&self, hz: f64) {
        self.with(|s| s.player.set_refresh_rate(hz));
    }

    // --------------------------------------------------------- the files

    /// `anew`: what is remembered of a network share is asked for again.
    pub fn list(&self, dir: String, anew: bool) -> Folder {
        let all = lock(&self.inner).session.settings.show_all_files;
        let p = Path::new(&dir);
        viddy_core::smb::opened(p);
        let remote = files::on_share(p);
        if anew && remote {
            shares::refresh(p);
        }
        let mut sign_in = false;
        let (files, error) = match browse::list(p, all) {
            Ok(e) => (e.into_iter().map(row).collect(), String::new()),
            Err(e) => {
                sign_in = remote && e.kind() == std::io::ErrorKind::PermissionDenied;
                (Vec::new(), shares::sentence(&e.to_string()))
            }
        };
        let levels = browse::crumbs(p, Some(&self.storage))
            .into_iter()
            .map(|c| Level {
                // (What a desktop calls home.)
                label: if c.path == self.storage {
                    "Storage".into()
                } else {
                    c.label
                },
                path: c.path.to_string_lossy().into_owned(),
            })
            .collect();
        Folder {
            levels,
            name: name(p),
            parent: files::parent(p).map(|p| p.to_string_lossy().into_owned()),
            remote,
            sign_in,
            user: if remote {
                shares::user_of(p)
            } else {
                String::new()
            },
            path: dir,
            files,
            error,
        }
    }

    /// What someone typed as a path while in the folder `from`: "~" is the
    /// device's storage, and a name alone is looked for in `from`.
    pub fn typed(&self, text: String, from: String) -> Typed {
        let p = typed_in(&text, &from, &self.storage);
        Typed {
            file: files::is_file(&p),
            path: p.to_string_lossy().into_owned(),
        }
    }

    /// Whether a path is on a share not gone to since Viddy started.
    pub fn asleep(&self, path: String) -> bool {
        viddy_core::smb::is_asleep(Path::new(&path))
    }

    /// How the path being typed can be finished (see `browse::completions`).
    pub fn complete(&self, text: String) -> Vec<String> {
        let all = lock(&self.inner).session.settings.show_all_files;
        browse::completions(&text, Some(&self.storage), all, 6)
    }

    /// What has these words in its name in the video folder `dir` is in,
    /// else below `dir` (a file's detail is where it is).
    pub fn search(&self, dir: String, words: String) -> Vec<FileRow> {
        let mut out = Vec::new();
        let dirs = lock(&self.inner).session.settings.video_dirs.clone();
        let top = Path::new(&dir);
        let top = browse::root_of(top, &dirs).unwrap_or(top);
        // (One typed on stops the search before it.)
        let cancel = Cancel::default();
        let mut last = self.searching.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::replace(&mut *last, cancel.clone()).cancel();
        drop(last);
        browse::search(top, &words, 500, &cancel, |e| {
            let at = e.path.parent().and_then(|p| p.strip_prefix(top).ok());
            let at = at.map(|p| p.to_string_lossy().into_owned());
            let mut r = row(e);
            r.detail = at.unwrap_or_default();
            out.push(r);
        });
        out
    }

    // -------------------------------------------------- network shares

    /// Signs in to the share at `address` ("nas/films", "smb://nas/films"),
    /// and keeps the login if that works; `add`: its folder becomes a video
    /// folder. (Waits for the network.)
    pub fn open_share(
        &self,
        address: String,
        user: String,
        password: String,
        add: bool,
    ) -> ShareOpened {
        let (path, kept) = match shares::sign_in(&address, &user, &password) {
            Ok(r) => r,
            Err(error) => {
                let path = String::new();
                return ShareOpened { path, error };
            }
        };
        let opened = ShareOpened {
            path: path.to_string_lossy().into_owned(),
            error: String::new(),
        };
        self.with(|s| {
            let dirs = &mut s.settings.video_dirs;
            if add && !dirs.contains(&path) {
                dirs.push(path);
                s.changed();
            }
        });
        if !kept {
            let inner = lock(&self.inner);
            let text = "The password can't be kept on this phone: you will be asked again";
            inner.listener.toast(text.into(), true);
        }
        opened
    }

    /// Forgets the login for a server.
    pub fn sign_out(&self, server: String) {
        shares::sign_out(&server);
        self.with(|_| ());
    }

    // ----------------------------------------------------------- playing

    pub fn open(&self, path: String) {
        ask_ahead(Path::new(&path));
        self.attempt(|s| s.open_path(Path::new(&path)));
    }

    /// As `open`, for another app.
    pub fn open_outside(&self, path: String) {
        self.attempt(|s| s.open_path_outside(Path::new(&path)));
    }

    /// Something other apps hand over that is no file we can read by path.
    pub fn open_stream(&self, url: String, title: String, outside: bool) {
        self.with(|s| {
            s.open_url(&url, &title);
            if outside {
                s.from_outside();
            }
        });
    }

    pub fn next(&self) {
        self.ask_ahead();
        self.attempt(|s| s.step_file(1));
    }
    pub fn previous(&self) {
        self.ask_ahead();
        self.attempt(|s| s.step_file(-1));
    }
    pub fn stop(&self) {
        self.with(|s| s.stop());
    }
    pub fn play_pause(&self) {
        self.with(|s| s.player.play_pause());
    }
    pub fn set_paused(&self, paused: bool) {
        self.with(|s| s.player.pause(paused));
    }
    pub fn seek(&self, seconds: f64) {
        self.with(|s| s.player.seek(seconds));
    }
    pub fn seek_roughly(&self, seconds: f64) {
        self.with(|s| s.player.seek_roughly(seconds));
    }
    pub fn seek_by(&self, seconds: f64) {
        self.with(|s| s.player.seek_by(seconds));
    }
    pub fn step_frame(&self, back: bool) {
        self.with(|s| s.player.step(back));
    }
    /// The repeat button: the whole video over and over or not, or A, B and
    /// their end, as picked.
    pub fn press_repeat(&self) {
        self.say(|s| s.press_repeat());
    }
    /// Off, the whole video, a part of it.
    pub fn pick_repeat(&self, i: u32) {
        if let Some(r) = Repeat::ALL.get(i as usize) {
            self.say(|s| s.pick_repeat(*r));
        }
    }
    pub fn set_volume(&self, v: f32) {
        self.with(|s| s.set_volume(v));
    }
    pub fn toggle_mute(&self) {
        self.with(|s| s.toggle_mute());
    }
    pub fn set_speed(&self, v: f64) {
        self.with(|s| s.set_speed(v));
    }
    pub fn set_pitch(&self, v: i32) {
        self.with(|s| s.set_pitch(v));
    }

    // ----------------------------------------------- subtitles and sound

    pub fn subtitles(&self) -> Vec<String> {
        self.ask_ahead();
        let inner = lock(&self.inner);
        inner.session.subtitles().into_iter().map(|s| s.0).collect()
    }
    /// Below 0: none.
    pub fn pick_subtitle(&self, i: i32) {
        self.with(|s| s.pick_subtitle(usize::try_from(i).ok()));
    }
    pub fn add_subtitle(&self, path: String) {
        self.with(|s| s.add_subtitle_file(Path::new(&path)));
    }
    pub fn pick_sound(&self, i: u32) {
        self.with(|s| s.pick_sound(i as usize));
    }
    pub fn step_sub_delay(&self, d: i32) {
        self.with(|s| s.step_sub_delay(d));
    }
    pub fn step_sub_size(&self, d: i32) {
        self.with(|s| s.step_sub_size(d));
    }
    pub fn step_sound_delay(&self, d: i32) {
        self.with(|s| s.step_audio_delay(d));
    }

    // ------------------------------------------------------ enhancements

    pub fn set_enhanced(&self, on: bool) {
        self.with(|s| s.enhance(|e| e.enabled = on));
    }
    pub fn set_slider(&self, i: u32, at: f32) {
        let i = i as usize;
        self.with(|s| s.enhance(|e| e.set(SLIDERS[i].0, slider_value(i, at))));
    }
    pub fn reset_slider(&self, i: u32) {
        self.with(|s| s.enhance(|e| e.reset(SLIDERS[i as usize].0)));
    }
    pub fn set_eq_on(&self, on: bool) {
        self.with(|s| s.enhance(|e| e.eq_on = on));
    }
    pub fn reset_effects(&self) {
        self.with(|s| s.reset_effects());
    }
    pub fn flatten_eq(&self) {
        self.with(|s| s.flatten_eq());
    }
    pub fn pick_upscaler(&self, i: u32) {
        self.with(|s| s.pick_upscaler(i as usize));
    }
    pub fn pick_upscaler_version(&self, i: u32) {
        self.with(|s| s.pick_upscaler_version(i as usize));
    }
    pub fn pick_interpolation(&self, i: u32) {
        self.with(|s| s.enhance(|e| e.interpolation = Interpolation::ALL[i as usize]));
    }
    pub fn pick_look(&self, i: u32) {
        if let Some(l) = Look::ALL.get(i as usize) {
            self.with(|s| s.enhance(|e| e.toggle_look(*l)));
        }
    }
    /// The upscaling and every shader off.
    pub fn shaders_off(&self) {
        self.with(|s| s.shaders_off());
    }
    pub fn set_look_lines(&self, lines: u32) {
        if LOOK_LINES.contains(&lines) {
            self.with(|s| s.enhance(|e| e.look_lines = lines));
        }
    }
    pub fn set_curved(&self, on: bool) {
        self.with(|s| s.enhance(|e| e.curved = on));
    }
    pub fn set_tone_curve(&self, i: u32) {
        if let Some(c) = ToneCurve::ALL.get(i as usize) {
            self.with(|s| s.enhance(|e| e.tone_curve = *c));
        }
    }
    pub fn set_peak_detect(&self, on: bool) {
        self.with(|s| s.enhance(|e| e.peak_detect = on));
    }
    pub fn set_rotation(&self, quarters: u32) {
        self.with(|s| s.enhance(|e| e.rotate = quarters % 4 * 90));
    }
    pub fn set_flip(&self, h: bool, v: bool) {
        self.with(|s| s.enhance(|e| (e.flip_h, e.flip_v) = (h, v)));
    }
    pub fn set_aspect(&self, i: u32) {
        if let Some(a) = Aspect::ALL.get(i as usize) {
            self.with(|s| s.enhance(|e| e.aspect = *a));
        }
    }
    pub fn set_auto_crop(&self, on: bool) {
        self.with(|s| s.enhance(|e| e.auto_crop = on));
    }
    pub fn set_ivtc(&self, on: bool) {
        self.with(|s| s.enhance(|e| e.ivtc = on));
    }
    pub fn set_factor(&self, n: u32) {
        self.with(|s| s.enhance(|e| e.factor = n));
    }
    pub fn set_height(&self, i: u32) {
        self.with(|s| s.enhance(|e| e.interpolation_height = INTERPOLATION_HEIGHTS[i as usize]));
    }

    /// The app was opened anew: all of them are off then, unless something
    /// plays on from before.
    pub fn begin(&self) {
        self.with(|s| {
            if !s.player.state().open {
                s.forget_enhancements();
            }
        });
    }

    // -------------------------------------------- more about the video

    /// All there is to tell of the video, as it is now (asked for again
    /// twice a second while it shows).
    pub fn details(&self) -> Vec<InfoSection> {
        let inner = lock(&self.inner);
        inner.session.refresh_details();
        let all = inner.session.details().into_iter();
        all.map(|s| InfoSection {
            title: s.title.into(),
            rows: (s.rows.into_iter())
                .map(|(name, value)| InfoRow {
                    name: name.into(),
                    value,
                })
                .collect(),
        })
        .collect()
    }
    /// Auto, On, Off.
    pub fn set_deinterlace(&self, i: u32) {
        self.say(|s| s.set_deinterlace(Deinterlace::ALL[i as usize]));
    }
    pub fn toggle_subtitles(&self) {
        self.with(|s| s.toggle_subtitles());
    }
    pub fn set_filled(&self, on: bool) {
        self.with(|s| s.set_fill(if on { 1.0 } else { 0.0 }));
    }
    pub fn go_to_chapter(&self, i: u32) {
        self.with(|s| s.go_to_chapter(i as usize));
    }
    pub fn step_chapter(&self, d: i32) {
        self.say(|s| s.step_chapter(d));
    }
    /// None while there is no picture.
    pub fn picture_to_save(&self) -> Option<PictureToSave> {
        let inner = lock(&self.inner);
        inner.session.picture_size()?;
        let [left, top, right, bottom] = inner.session.player.edges();
        Some(PictureToSave {
            name: inner.session.picture_name(),
            edges: Edges {
                left,
                top,
                right,
                bottom,
            },
        })
    }

    // ------------------------------------------------- the view, and 3D

    /// The picture follows a finger, on a surface of `w`×`h`.
    pub fn drag_view(&self, dx: f64, dy: f64, w: f64, h: f64) {
        self.moving(|s| s.drag_view(dx, dy, w, h));
    }
    /// Nearer by `by`, around `x`, `y` from the middle.
    pub fn zoom_view(&self, by: f64, x: f64, y: f64, w: f64, h: f64) {
        self.moving(|s| s.zoom_view(by, x, y, w, h));
    }
    /// Two fingers: nearer by `by`, around `x`, `y` from the middle, and
    /// along with them by `dx`, `dy`.
    #[allow(clippy::too_many_arguments)]
    pub fn pinch_view(&self, by: f64, x: f64, y: f64, dx: f64, dy: f64, w: f64, h: f64) {
        self.moving(|s| s.pinch_view(by, x, y, dx, dy, w, h));
    }
    pub fn reset_view(&self) {
        self.with(|s| s.reset_view());
    }
    pub fn set_three_d(&self, on: bool) {
        self.with(|s| s.set_3d(on));
    }
    pub fn pick_kind(&self, i: u32) {
        self.with(|s| s.set_projection(Projection::ALL[i as usize]));
    }
    pub fn pick_layout(&self, i: u32) {
        self.with(|s| s.set_layout(Layout::ALL[i as usize]));
    }
    pub fn set_second_picture(&self, second: bool) {
        self.with(|s| s.set_second_eye(second));
    }
    pub fn set_squeezed(&self, on: bool) {
        self.with(|s| s.set_squeezed(on));
    }

    // -------------------------------------------------------- an address

    /// `cookies`: a cookies.txt file, or "".
    pub fn look_up(&self, url: String, cookies: String) {
        let c = if cookies.is_empty() {
            Cookies::None
        } else {
            Cookies::File(cookies.into())
        };
        self.with(|s| s.look_up(&url, c));
    }
    /// The address looked up next was shared by another app.
    pub fn address_from_outside(&self) {
        self.with(|s| s.address_from_outside());
    }
    pub fn forget_address(&self) {
        self.with(|s| s.forget_address());
    }
    /// Below 0: none.
    pub fn stream_address(&self, video: i32, sound: i32, subtitles: bool) {
        let (v, a) = (usize::try_from(video).ok(), usize::try_from(sound).ok());
        self.attempt(|s| s.stream_address(v, a, subtitles));
    }
    pub fn save_address(&self, video: i32, sound: i32, container: u32, subtitles: bool) {
        let (v, a) = (usize::try_from(video).ok(), usize::try_from(sound).ok());
        self.attempt(|s| s.save_address(v, a, container as usize, subtitles));
    }

    // -------------------------------------------------- exports and jobs

    pub fn export_options(&self) -> ExportOptions {
        let inner = lock(&self.inner);
        let s = &inner.session;
        let c = s.export_choices();
        ExportOptions {
            containers: Container::ALL.map(|c| c.label().to_string()).to_vec(),
            extensions: Container::ALL.map(|c| c.ext().to_string()).to_vec(),
            sound_only: Container::ALL.map(|c| c.audio_only()).to_vec(),
            codecs: VideoCodec::ALL.map(|c| c.label().to_string()).to_vec(),
            qualities: QUALITIES.iter().map(|q| q.to_string()).collect(),
            heights: HEIGHTS
                .iter()
                .map(|h| match h {
                    0 => "The video's own".into(),
                    h => format!("{h}p"),
                })
                .collect(),
            range: s.ab_range().map_or(String::new(), |(a, b)| {
                format!("{} to {}", time::clock(a), time::clock(b))
            }),
            with_enhancements: s.export_summary(true),
            without_enhancements: s.export_summary(false),
            pick: ExportPick {
                encode: c.encode,
                enhance: c.enhance,
                container: c.container as u32,
                codec: c.codec as u32,
                quality: c.quality as u32,
                height: c.height as u32,
                hardware: c.hardware,
                range: c.range,
                name: c.name,
                folder: c.dir.to_string_lossy().into_owned(),
            },
        }
    }

    /// Why it can't be exported like this, or "".
    pub fn export_problem(&self, pick: ExportPick) -> String {
        let inner = lock(&self.inner);
        let p = inner.session.export_problem(&pick.choices());
        p.unwrap_or_default()
    }

    /// Asks how large it will be: the answer comes to the listener.
    pub fn estimate_export(&self, pick: ExportPick) {
        self.with(|s| {
            s.estimate(&pick.choices());
        });
    }
    /// The export dialog is closed.
    pub fn forget_estimate(&self) {
        self.with(|s| s.forget_estimate());
    }

    /// False (and a message) when it can't.
    pub fn start_export(&self, pick: ExportPick) -> bool {
        self.attempt(|s| s.start_export(&pick.choices()))
    }

    pub fn close_job(&self, id: i32) {
        self.with(|s| s.close_job(id));
    }

    pub fn job_file(&self, id: i32) -> Option<String> {
        let f = lock(&self.inner).session.job_file(id)?;
        Some(f.to_string_lossy().into_owned())
    }

    // ---------------------------------------------------------- settings

    pub fn set_flag(&self, id: String, v: bool) {
        self.with(|s| {
            match id.as_str() {
                "show-all" => s.settings.show_all_files = v,
                "close-at-end" => s.settings.close_at_end = v,
                "close-only-outside" => s.settings.close_only_outside = v,
                "hardware" => {
                    s.settings.hardware_decoding = v;
                    s.player.set_hardware_decoding(v);
                }
                "background" => s.settings.play_in_background = v,
                "match-rate" => s.settings.match_refresh_rate = v,
                _ => log::warn!("no setting {id}"),
            }
            s.changed();
        });
    }

    pub fn set_theme(&self, name: String) {
        self.with(|s| {
            s.settings.theme = name;
            s.changed();
        });
    }

    /// Into the lists in `SettingsState`.
    pub fn set_audio_language(&self, i: u32) {
        self.with(|s| s.set_audio_language(audio_languages()[i as usize].0));
    }
    pub fn set_subtitle_language(&self, i: u32) {
        self.with(|s| s.set_subtitle_language(subtitle_languages()[i as usize].0));
    }
    pub fn set_replaygain(&self, i: u32) {
        self.with(|s| s.set_replaygain(ReplayGain::ALL[i as usize]));
    }

    pub fn set_download_dir(&self, dir: String) {
        self.with(|s| {
            s.settings.download_dir = Some(dir.into());
            s.changed();
        });
    }

    /// None: beside the video.
    pub fn set_export_dir(&self, dir: Option<String>) {
        self.with(|s| s.set_export_dir(dir.map(PathBuf::from)));
    }

    /// None: no folder of shaders.
    pub fn set_shader_folder(&self, dir: Option<String>) {
        self.with(|s| s.set_shader_folder(dir.map(PathBuf::from)));
    }

    /// None: no folder of RetroArch's presets.
    pub fn set_preset_folder(&self, dir: Option<String>) {
        self.with(|s| s.set_preset_folder(dir.map(PathBuf::from)));
    }

    /// Opens a folder, or turns a preset on or off.
    pub fn pick_preset(&self, i: u32) {
        let mut inner = lock(&self.inner);
        if let Some(said) = inner.session.pick_preset(i as usize) {
            inner.listener.toast(said.into(), false);
        }
        inner.push();
    }

    pub fn presets_up(&self) {
        self.with(|s| s.presets_up());
    }

    pub fn search_presets(&self, words: String) {
        self.with(|s| s.search_presets(&words));
    }

    pub fn toggle_shader(&self, i: u32) {
        self.with(|s| s.toggle_shader(i as usize));
    }

    pub fn rescan_shaders(&self) {
        self.with(|s| s.rescan_shaders());
    }

    pub fn add_video_dir(&self, dir: String) {
        self.with(|s| {
            let d = PathBuf::from(dir);
            if !s.settings.video_dirs.contains(&d) {
                s.settings.video_dirs.push(d);
            }
            s.changed();
        });
    }

    pub fn remove_video_dir(&self, i: u32) {
        self.with(|s| s.remove_video_dir(i as usize));
    }

    pub fn move_video_dir(&self, i: u32, d: i32) {
        self.with(|s| s.move_video_dir(i as usize, d));
    }

    pub fn set_home_dir(&self, i: u32) {
        self.with(|s| {
            s.settings.home = i as usize;
            s.changed();
        });
    }

    /// Android may end the app at any time from here on.
    pub fn save(&self) {
        self.with(|s| s.leave());
    }

    /// The app ends.
    pub fn shutdown(&self) {
        self.with(|s| {
            s.leave();
            s.stop_jobs();
        });
    }
}

/// Asks a network share for what opening the file will need to know, which
/// is remembered: it may take its time, and nobody waits for the session
/// meanwhile.
fn ask_ahead(file: &Path) {
    if files::on_share(file) {
        subs::find(file);
    }
}

impl Engine {
    fn ask_ahead(&self) {
        let file = lock(&self.inner).session.file().map(Path::to_path_buf);
        if let Some(f) = file {
            ask_ahead(&f);
        }
    }

    fn with<T>(&self, f: impl FnOnce(&mut Session) -> T) -> T {
        let mut inner = lock(&self.inner);
        let r = f(&mut inner.session);
        inner.push();
        r
    }

    /// What comes of it is said for a moment.
    fn say(&self, f: impl FnOnce(&mut Session) -> String) {
        let mut inner = lock(&self.inner);
        let said = f(&mut inner.session);
        inner.listener.toast(said, false);
        inner.push();
    }

    /// For what comes with every move of a finger: only the view changes, so
    /// only that is looked at and told.
    fn moving(&self, f: impl FnOnce(&mut Session)) {
        let mut inner = lock(&self.inner);
        f(&mut inner.session);
        inner.push_look();
    }

    fn attempt(&self, f: impl FnOnce(&mut Session) -> anyhow::Result<()>) -> bool {
        let mut inner = lock(&self.inner);
        let r = f(&mut inner.session);
        if let Err(e) = &r {
            inner.listener.toast(format!("{e:#}"), true);
        }
        inner.push();
        r.is_ok()
    }
}

/// (A panic elsewhere must not end the app for good.)
fn lock(m: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn typed_in(text: &str, from: &str, storage: &Path) -> PathBuf {
    let p = browse::typed_path(text, Some(storage));
    // (A share's address is made whole as it is: its "//" must stay.)
    if let Some(u) = viddy_core::smb::url_of(&p) {
        u.into()
    } else if p.as_os_str().is_empty() {
        from.into()
    } else {
        let p = Path::new(from).join(p);
        if viddy_core::smb::is_url(&p) {
            p.to_string_lossy().trim_end_matches('/').into()
        } else {
            // (Without what only ends it: "films/" is "films".)
            p.components().collect()
        }
    }
}

fn name(p: &Path) -> String {
    p.file_name()
        .map_or("/".into(), |n| n.to_string_lossy().into_owned())
}

fn audio_languages() -> Vec<(&'static str, String)> {
    lang::choices("The video's first", None)
}

fn subtitle_languages() -> Vec<(&'static str, String)> {
    lang::choices("The video's choice", Some("No subtitles"))
}

fn row(e: browse::Entry) -> FileRow {
    FileRow {
        detail: match e.kind {
            Kind::Folder => String::new(),
            _ => time::size(e.size),
        },
        kind: match e.kind {
            Kind::Folder => FileKind::Folder,
            Kind::Video => FileKind::Video,
            Kind::Audio => FileKind::Sound,
            Kind::Subtitle => FileKind::Subtitle,
            Kind::Other => FileKind::Other,
        },
        path: e.path.to_string_lossy().into_owned(),
        name: e.name,
    }
}

/// Whether text is an address to look up.
#[uniffi::export]
pub fn is_address(text: String) -> bool {
    formats::is_url(&text)
}

/// "1:02:03".
#[uniffi::export]
pub fn clock(seconds: f64) -> String {
    time::clock(seconds)
}

/// Tells the app of `$field`, if it has changed.
macro_rules! push {
    ($self:ident, $field:ident, $new:expr) => {
        let new = $new;
        if $self.sent.$field.as_ref() != Some(&new) {
            $self.sent.$field = Some(new.clone());
            $self.listener.$field(new);
        }
    };
}

impl Inner {
    fn poll(&mut self) {
        for n in self.session.poll() {
            match n {
                Notice::Toast(t, e) => self.listener.toast(t, e),
                Notice::Close => self.listener.close(),
            }
        }
        self.session.save_if_due();
        self.push();
    }

    /// Tells the app what has changed.
    fn push(&mut self) {
        push!(self, now, self.now());
        push!(self, enhance, self.enhance());
        self.push_look();
        push!(self, jobs, self.jobs());
        push!(self, address, self.address());
        push!(self, settings, self.settings());
        push!(self, estimate, self.session.estimate_text().to_string());
    }

    fn push_look(&mut self) {
        push!(self, look, self.look());
    }

    fn now(&self) -> NowState {
        let s = &self.session;
        let p = s.player.state();
        NowState {
            state: match (p.open, p.paused || p.ended) {
                (false, _) => PlayState::Closed,
                (_, true) => PlayState::Paused,
                _ => PlayState::Playing,
            },
            title: s.title(),
            info: s.info(),
            worked_out: s.worked_out(),
            path: s.file().map(|f| f.to_string_lossy().into_owned()),
            opened: s.opened(),
            has_video: p.has_video(),
            buffering: p.open && (!p.loaded || p.buffering),
            // Told ten times a second, unless it is looked at frame by frame.
            position: if p.paused {
                p.position
            } else {
                (p.position * 10.0).floor() / 10.0
            },
            duration: p.duration,
            elapsed: time::clock(p.position),
            total: if p.loaded && p.duration <= 0.0 {
                "live".into()
            } else {
                time::clock(p.duration)
            },
            seekable: p.seekable && p.duration > 0.0,
            aspect: if s.view().three_d.on {
                s.view().aspect(&s.player.shape())
            } else {
                s.player.shown_aspect()
            },
            fps: s.player.frame_rate(s.speed()),
            a: p.ab.0,
            b: p.ab.1,
            muted: s.settings.muted,
            volume: s.settings.volume,
            repeat: s.settings.repeat,
            repeat_part: s.settings.repeat_part,
            speed: s.speed(),
            speed_text: speed_label(s.speed()),
            pitch: s.pitch(),
            pitch_text: pitch_label(s.pitch()),
            sounds: s.sounds(),
            sound: s.sound().map_or(-1, |i| i as i32),
            subtitle: s.subtitle().map_or(-1, |i| i as i32),
            sub_delay: format!("{:.1} s", s.sub_delay()),
            sub_size: format!("{:.0} %", s.settings.subtitle_size * 100.0),
            sound_delay: format!("{:.2} s", s.audio_delay()),
            enhanced: s.settings.enhancements.active(),
            subtitles_hidden: s.subtitles_hidden(),
            chapters: (p.chapters.iter().enumerate())
                .map(|(i, c)| format!("{} · {}", time::clock(c.0), s.chapter_label(i)))
                .collect(),
            chapter: p.chapter().map_or(-1, |i| i as i32),
            deinterlace: s.deinterlace() as u32,
            filled: s.view().fill >= 1.0,
        }
    }

    fn enhance(&self) -> EnhanceState {
        let s = &self.session;
        let e = &s.settings.enhancements;
        let rest = enhance::Enhancements::default();
        let options = |c: Vec<viddy_player::session::Choice>| {
            c.into_iter()
                .map(|c| OptionRow {
                    label: c.label.into(),
                    detail: c.detail,
                    enabled: c.enabled,
                    versions: c.versions.into_iter().map(Into::into).collect(),
                })
                .collect()
        };
        let (upscaler, version) = e.upscaler.place();
        EnhanceState {
            enabled: e.enabled,
            eq_on: e.eq_on,
            sliders: SLIDERS
                .iter()
                .enumerate()
                .map(|(i, s)| Slider {
                    label: s.1.into(),
                    value: slider_at(i, e.get(s.0)),
                    rest: slider_at(i, rest.get(s.0)),
                    text: enhance::value_label(s.0, e.get(s.0)),
                    tab: s.4 as u32,
                    band: enhance::band(s.0).is_some(),
                })
                .collect(),
            upscalers: options(s.upscalers()),
            upscaler: upscaler as u32,
            upscaler_version: version as u32,
            effects_on: e.enabled && e.effects_on(),
            motion_on: e.enabled && e.interpolation != Interpolation::Off,
            upscale_on: e.enabled && e.upscaler.on(),
            shaders_on: e.enabled && e.shaders_on(),
            shader_groups: s
                .shader_groups()
                .map(|g| ShaderGroup {
                    label: g.label.into(),
                    on: g.on,
                    detail: g.detail,
                })
                .to_vec(),
            looks: Look::ALL
                .map(|l| OptionRow {
                    label: l.label().into(),
                    detail: l.detail().into(),
                    enabled: true,
                    versions: Vec::new(),
                })
                .to_vec(),
            looks_on: Look::ALL.map(|l| e.look(l)).to_vec(),
            lined: e.lined(),
            line_counts: LOOK_LINES.to_vec(),
            look_lines: e.look_lines,
            curved: e.curved,
            shaders: s
                .shader_rows()
                .into_iter()
                .map(|r| ShaderChoice {
                    name: r.name,
                    order: r.order,
                    enabled: r.enabled,
                })
                .collect(),
            shader_note: s.shader_note(),
            shader_folder_set: s.settings.shader_folder.is_some(),
            presets: s
                .preset_rows()
                .into_iter()
                .map(|(r, on)| PresetChoice {
                    name: r.name,
                    folder: r.folder,
                    on,
                })
                .collect(),
            preset_note: s.preset_note(),
            presets_at: s.presets_at().trim_end_matches('/').into(),
            presets_search: s.presets_search().into(),
            preset_folder_set: s.settings.preset_folder.is_some(),
            script_note: s.script_note(),
            tone_curves: ToneCurve::ALL
                .map(|c| OptionRow {
                    label: c.label().into(),
                    detail: c.detail().into(),
                    enabled: true,
                    versions: Vec::new(),
                })
                .to_vec(),
            tone_curve: e.tone_curve as u32,
            peak_detect: e.peak_detect,
            hdr_note: s.hdr_note(),
            rotation: e.rotate / 90,
            flip_h: e.flip_h,
            flip_v: e.flip_v,
            aspects: Aspect::ALL.map(|a| a.label().into()).to_vec(),
            aspect: e.aspect as u32,
            auto_crop: e.auto_crop,
            crop_note: s.bars_note(),
            ivtc: e.ivtc,
            interpolations: options(s.interpolations()),
            interpolation: e.interpolation as u32,
            factor: e.factor,
            heights: INTERPOLATION_HEIGHTS
                .iter()
                .map(|h| match h {
                    0 => "Its own".into(),
                    h => format!("{h}p"),
                })
                .collect(),
            height: s.interpolation_height_index() as u32,
            motion_status: s.motion_status(),
            upscale_status: s.upscale_status(),
        }
    }

    fn look(&self) -> LookState {
        let s = &self.session;
        let (v, t) = (s.view(), s.three_d());
        LookState {
            movable: v.movable(),
            inside: v.inside(),
            text: v.label(),
            on: t.on,
            kinds: Projection::ALL.map(|p| p.label().into()).to_vec(),
            kind: t.projection as u32,
            layouts: Layout::ALL.map(|l| l.label().into()).to_vec(),
            layout: t.layout as u32,
            pictures: t.pictures().map(String::from).to_vec(),
            second: t.second,
            squeezed: t.squeezed,
        }
    }

    fn jobs(&self) -> Vec<JobRow> {
        let jobs = self.session.jobs().iter();
        jobs.map(|j| JobRow {
            id: j.id,
            title: j.title.clone(),
            text: j.text.clone(),
            fraction: j.fraction,
            running: j.state == JobState::Running,
            failed: j.state == JobState::Failed,
        })
        .collect()
    }

    fn address(&self) -> AddressState {
        let s = &self.session;
        let a = s.address();
        let m = a.media.as_ref();
        AddressState {
            busy: a.busy,
            error: a.error.clone(),
            found: m.is_some(),
            title: m.map(|m| m.title.clone()).unwrap_or_default(),
            detail: a.detail(),
            entries: m.map_or(Vec::new(), |m| {
                let e = m.entries.iter();
                e.map(|e| EntryRow {
                    title: e.0.clone(),
                    url: e.1.clone(),
                })
                .collect()
            }),
            videos: m.map_or(Vec::new(), |m| {
                let v = m.videos().into_iter();
                v.map(|f| FormatRow {
                    label: f.label.clone(),
                    with_sound: f.audio,
                })
                .collect()
            }),
            first_video: a.first_video().map_or(-1, |i| i as i32),
            first_sound: s.first_sound().map_or(-1, |i| i as i32),
            sounds: m.map_or(Vec::new(), |m| {
                m.sounds().into_iter().map(|f| f.label.clone()).collect()
            }),
            containers: SAVE_AS.iter().map(|c| c.to_string()).collect(),
            has_subtitles: m.is_some_and(|m| !m.subtitles.is_empty()),
            folder: s
                .settings
                .save_dir(&s.settings.download_dir)
                .to_string_lossy()
                .into_owned(),
        }
    }

    fn settings(&self) -> SettingsState {
        let s = &self.session.settings;
        let names = |l: Vec<(&str, String)>| l.into_iter().map(|l| l.1).collect();
        let at = |l: Vec<(&str, String)>, code: &str| {
            l.iter().position(|l| l.0 == code).unwrap_or(0) as u32
        };
        SettingsState {
            audio_languages: names(audio_languages()),
            audio_language: at(audio_languages(), &s.audio_language),
            subtitle_languages: names(subtitle_languages()),
            subtitle_language: at(subtitle_languages(), &s.subtitle_language),
            replaygains: ReplayGain::ALL.map(|r| r.label().into()).to_vec(),
            replaygain: s.replaygain as u32,
            video_dirs: s
                .video_dirs
                .iter()
                .enumerate()
                .map(|(i, d)| DirRow {
                    label: name(d),
                    path: d.to_string_lossy().into_owned(),
                    home: i == s.home,
                    remote: files::on_share(d),
                })
                .collect(),
            servers: shares::signed_in()
                .into_iter()
                .map(|(server, user)| SignedIn { server, user })
                .collect(),
            show_all: s.show_all_files,
            close_at_end: s.close_at_end,
            close_only_outside: s.close_only_outside,
            hardware: s.hardware_decoding,
            background: s.play_in_background,
            match_rate: s.match_refresh_rate,
            theme: s.theme.clone(),
            download_dir: s.save_dir(&s.download_dir).to_string_lossy().into_owned(),
            export_dir: s
                .export_dir
                .as_ref()
                .map(|d| d.to_string_lossy().into_owned()),
            shader_folder: s
                .shader_folder
                .as_ref()
                .map(|d| d.to_string_lossy().into_owned()),
            preset_folder: s
                .preset_folder
                .as_ref()
                .map(|d| d.to_string_lossy().into_owned()),
            version: viddy_core::version_line(),
            config_path: viddy_core::settings::Settings::path()
                .to_string_lossy()
                .into_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_paths() {
        let typed = |text, from| {
            typed_in(text, from, Path::new("/sd"))
                .to_string_lossy()
                .into_owned()
        };
        assert_eq!(typed(" /sd/Movies/ ", "/sd"), "/sd/Movies");
        assert_eq!(typed("~/DCIM", "/sd/Movies"), "/sd/DCIM");
        assert_eq!(typed("New", "/sd/Movies"), "/sd/Movies/New");
        assert_eq!(typed("", "/sd/Movies"), "/sd/Movies");
        assert_eq!(typed("smb://nas/films/", "/sd"), "smb://nas/films");
        assert_eq!(typed("New/", "smb://nas/films"), "smb://nas/films/New");
        assert_eq!(typed("/sd", "smb://nas/films"), "/sd");
    }
}
