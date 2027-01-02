//! What sits between a user interface and the player: what is open, the
//! settings, the subtitles found, the enhancements, and the downloads and
//! exports under way. The desktop and Android apps (and a VR one) show what
//! is here and pass on what the user does; they decide nothing themselves.

use crate::{Event, Options, Player};
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;
use viddy_core::camera::{self, Camera, Sphere};
#[cfg(not(target_os = "android"))]
use viddy_core::disc::{self, Disc, Part};
use viddy_core::enhance::{
    self, Caps, Deinterlace, Enhancements, Interpolation, Look, Shader, Upscaler, VideoShape,
    INTERPOLATION_HEIGHTS, UPSCALE_HEIGHTS,
};
use viddy_core::estimate;
use viddy_core::export::{self, Container, Encode, Job, Source, VideoCodec};
use viddy_core::online::{self, Cookies, Media, Save, Subtitle};
use viddy_core::own_shaders::{self, OwnShader};
use viddy_core::presets;
use viddy_core::probe::{Probe, Stream};
use viddy_core::process::Cancel;
use viddy_core::settings::{ReplayGain, Settings};
use viddy_core::vapoursynth::{self, Script, Scripted};
use viddy_core::view::{self, Layout, Projection, ThreeD, View};
use viddy_core::{browse, files, formats, lang, smb, subs, time, ttml};

pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Something for the interface to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    /// Say it for a moment (true: something went wrong).
    Toast(String, bool),
    /// The video has ended and the user wants Viddy closed then.
    Close,
}

#[derive(Debug, Clone, Default)]
struct Current {
    source: Source,
    /// What it is told apart by.
    id: String,
    title: String,
    path: Option<PathBuf>,
    online_subs: Vec<Subtitle>,
    #[cfg(not(target_os = "android"))]
    disc: Option<(Disc, Part)>,
    /// Opened by a file manager, another app or the command line, not in
    /// Viddy.
    outside: bool,
}

/// A subtitle to choose.
#[derive(Debug, Clone, PartialEq)]
pub enum SubItem {
    Track(i64),
    File(PathBuf),
    Online(Subtitle),
}

/// Something with a word on what it is; not everything works everywhere.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub label: &'static str,
    pub detail: String,
    pub enabled: bool,
    /// What it comes in, where that is more than one.
    pub versions: Vec<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    Running,
    Done,
    Failed,
}

/// A download or an export.
#[derive(Debug, Clone)]
pub struct JobInfo {
    pub id: i32,
    pub title: String,
    pub text: String,
    /// 0..1, below 0 when not known.
    pub fraction: f32,
    pub state: JobState,
    pub file: Option<PathBuf>,
    /// Where an export goes.
    target: PathBuf,
    cancel: Cancel,
}

/// The address being opened.
#[derive(Debug, Clone, Default)]
pub struct Address {
    pub url: String,
    pub cookies: Cookies,
    pub busy: bool,
    pub error: String,
    pub media: Option<Media>,
    /// Given from outside Viddy.
    outside: bool,
    cancel: Cancel,
    /// Older lookups' answers are dropped.
    number: u32,
}

enum JobNews {
    Address(u32, Result<Media, String>),
    Progress(i32, f32, String),
    /// What it says, and whether that is the last word.
    Estimate(u32, String, bool),
    Done(i32, Result<(PathBuf, Option<String>), String>),
    /// Subtitles converted for the video with this id.
    Subtitle(String, Subtitle, Result<PathBuf, String>),
    #[cfg_attr(target_os = "android", allow(dead_code))]
    Caps(Caps, std::result::Result<String, String>),
    /// How fast Real-ESRGAN is, the network for drawn video or for film.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    Speed(bool, u32),
    /// What came of trying the script, and the number of that try.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    Script(u32, std::result::Result<Scripted, String>),
    /// The video opened as this one is interlaced.
    Interlaced(u32),
    Picture(Result<PathBuf, String>),
    /// The black bars of the video opened as this one.
    Bars(u32, Option<[f32; 4]>),
}

/// The black bars of the video that is open, as far as they are known.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum Bars {
    #[default]
    Unasked,
    Looking,
    /// Percent of each side: left, right, top, bottom; None: it can't be told.
    Found(Option<[f32; 4]>),
}

/// One of your own shaders, as it is listed.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaderRow {
    pub name: String,
    /// Its place among those on, from 1; 0 where it is off.
    pub order: u32,
    /// It can run here.
    pub enabled: bool,
}

/// One of the five kinds the shaders and the upscaling are sorted into.
#[derive(Debug, Clone, PartialEq)]
pub struct ShaderGroup {
    pub label: &'static str,
    /// Something in it is at work.
    pub on: bool,
    /// What is chosen in it, in a few words; "" for nothing.
    pub detail: String,
}

/// What the repeat button's menu offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Off,
    /// The whole video.
    Video,
    /// From A to B, which the button then sets.
    Part,
}

impl Repeat {
    pub const ALL: [Repeat; 3] = [Repeat::Off, Repeat::Video, Repeat::Part];
}

const SWITCHED_OFF: &str = "All enhancements are switched off, in the Effects.";

/// What the export dialog holds.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportChoices {
    /// Re-encode; else only the container changes.
    pub encode: bool,
    /// With the enhancements.
    pub enhance: bool,
    /// Into `Container::ALL`, `VideoCodec::ALL`, `QUALITIES`, `HEIGHTS`.
    pub container: usize,
    pub codec: usize,
    pub quality: usize,
    pub height: usize,
    pub hardware: bool,
    /// Only from A to B.
    pub range: bool,
    pub name: String,
    pub dir: PathBuf,
}

impl ExportChoices {
    pub fn container(&self) -> Container {
        Container::ALL[self.container.min(Container::ALL.len() - 1)]
    }
    pub fn codec(&self) -> VideoCodec {
        VideoCodec::ALL[self.codec.min(VideoCodec::ALL.len() - 1)]
    }
}

/// How large the export in the dialog will be.
#[derive(Default)]
struct Estimate {
    /// What it is of.
    job: Option<Job>,
    text: String,
    busy: bool,
    cancel: Cancel,
    /// Older ones' answers are dropped.
    number: u32,
}

pub struct Session {
    pub player: Player,
    pub settings: Settings,
    /// As the setting, for this run only.
    pub close_this_time: bool,
    dirty: Option<Instant>,
    current: Option<Current>,
    speed: f64,
    pitch: i32,
    sub_delay: f64,
    audio_delay: f64,
    subs_hidden: bool,
    /// What kind of 3D the video is was found out, or chosen.
    three_d_known: bool,
    opened: u32,
    /// The 360° camera that wrote the file, and how the sphere is in it once
    /// that is known. `other`: the file with its other half was asked for.
    camera: Option<Camera>,
    sphere: Option<Sphere>,
    other: bool,
    /// It was said that Dolby Vision's colours are wrong.
    told_colours: bool,
    /// The file is asked whether it is interlaced.
    asked_fields: bool,
    bars: Bars,
    caps: Caps,
    /// For RIFE; or why there is none.
    gpu: std::result::Result<String, String>,
    caps_known: bool,
    /// How fast Real-ESRGAN is, is being tried.
    trying: bool,
    revision: u64,
    /// The shaders in your folder, and those of them that are on, in order.
    own_found: Vec<OwnShader>,
    own_on: Vec<PathBuf>,
    /// RetroArch's presets in their folder, the folder of it being looked at,
    /// what is searched for, and the one on.
    presets_found: Vec<String>,
    presets_at: String,
    presets_search: String,
    preset_on: Option<String>,
    /// Your VapourSynth scripts, the one on, and what it was last tried with (its
    /// video's size and rate) under which number.
    scripts_found: Vec<Script>,
    script_on: Option<PathBuf>,
    script_tried: Option<(PathBuf, (u32, u32), f64)>,
    script_number: u32,
    address: Address,
    estimate: Estimate,
    jobs: Vec<JobInfo>,
    next_job: i32,
    workers: Vec<std::thread::JoinHandle<()>>,
    news_tx: Sender<JobNews>,
    news_rx: Receiver<JobNews>,
    wake: Wake,
}

impl Address {
    /// "Someone · 12:34 · found by yt-dlp".
    pub fn detail(&self) -> String {
        let Some(m) = &self.media else {
            return String::new();
        };
        let mut parts = vec![m.author.clone()];
        if m.live {
            parts.push("live: can't be sought in".into());
        } else if m.duration > 0.0 {
            parts.push(time::clock(m.duration));
        }
        if !m.entries.is_empty() {
            parts.push(format!("a playlist of {}: choose one", m.entries.len()));
        }
        parts.push(format!("found by {}", m.via));
        parts.retain(|p| !p.is_empty());
        parts.join(" · ")
    }

    /// The video to start with: the largest up to full HD.
    pub fn first_video(&self) -> Option<usize> {
        let v = self.media.as_ref()?.videos();
        (!v.is_empty()).then(|| {
            v.iter()
                .position(|f| f.height <= 1080)
                .unwrap_or(v.len() - 1)
        })
    }
}

impl Session {
    /// `mpv`: extra options for the player (Android's outputs).
    pub fn new(wake: Wake, mpv: Vec<(String, String)>, caps: Caps) -> Result<Session> {
        viddy_core::settings::forget_history();
        let settings = Settings::load();
        let player_wake = wake.clone();
        let player = Player::new(Options {
            wake: Box::new(move || player_wake()),
            mpv,
            caps,
            shader_dir: viddy_core::settings::cache_dir().join("shaders"),
            hardware_decoding: settings.hardware_decoding,
        })?;
        let (news_tx, news_rx) = channel();
        let mut s = Session {
            player,
            settings,
            close_this_time: false,
            dirty: None,
            revision: 0,
            current: None,
            speed: 1.0,
            pitch: 0,
            sub_delay: 0.0,
            audio_delay: 0.0,
            subs_hidden: false,
            three_d_known: false,
            opened: 0,
            camera: None,
            sphere: None,
            other: false,
            told_colours: false,
            asked_fields: false,
            bars: Bars::Unasked,
            caps,
            gpu: Err(String::new()),
            caps_known: true,
            trying: false,
            own_found: Vec::new(),
            own_on: Vec::new(),
            presets_found: Vec::new(),
            presets_at: String::new(),
            presets_search: String::new(),
            preset_on: None,
            scripts_found: Vec::new(),
            script_on: None,
            script_tried: None,
            script_number: 0,
            address: Address::default(),
            estimate: Estimate::default(),
            jobs: Vec::new(),
            next_job: 1,
            workers: Vec::new(),
            news_tx,
            news_rx,
            wake,
        };
        s.player.set_volume(s.settings.volume, s.settings.muted);
        s.player.set_repeat(s.settings.repeat);
        s.player.set_sub_scale(s.settings.subtitle_size);
        s.player.set_enhancements(&s.settings.enhancements.clone());
        s.player.set_replaygain(s.settings.replaygain);
        s.tell_languages();
        Ok(s)
    }

    /// Looks for a GPU for RIFE, in the background.
    #[cfg(not(target_os = "android"))]
    pub fn find_caps(&mut self) {
        self.caps_known = false;
        let (tx, wake) = (self.news_tx.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let (caps, gpu) = crate::find_caps();
            let _ = tx.send(JobNews::Caps(caps, gpu));
            wake();
        });
    }

    // ------------------------------------------------------------ settings

    /// The settings were changed: they are saved a moment later.
    pub fn changed(&mut self) {
        self.revision += 1;
        self.dirty.get_or_insert_with(Instant::now);
    }

    /// To be called now and then.
    pub fn save_if_due(&mut self) {
        if self.dirty.is_some_and(|t| t.elapsed().as_secs_f32() > 1.0) {
            self.save();
        }
    }

    pub fn save(&mut self) {
        self.dirty = None;
        if let Err(e) = self.settings.save() {
            log::warn!("the settings can't be saved: {e}");
        }
    }

    pub fn remove_video_dir(&mut self, i: usize) {
        let s = &mut self.settings;
        if i < s.video_dirs.len() {
            s.video_dirs.remove(i);
            if s.home > i || s.home >= s.video_dirs.len() {
                s.home = s.home.saturating_sub(1);
            }
            self.changed();
        }
    }

    /// Up (-1) or down (1) the list.
    pub fn move_video_dir(&mut self, i: usize, d: i32) {
        let s = &mut self.settings;
        let to = i as i32 + d;
        if i < s.video_dirs.len() && to >= 0 && (to as usize) < s.video_dirs.len() {
            let to = to as usize;
            s.video_dirs.swap(i, to);
            if s.home == i {
                s.home = to;
            } else if s.home == to {
                s.home = i;
            }
            self.changed();
        }
    }

    /// Before the app goes (or may be stopped at any time, on Android).
    pub fn leave(&mut self) {
        self.save();
    }

    // ------------------------------------------------------------- opening

    /// The file that is open (None: nothing, or something online).
    pub fn file(&self) -> Option<&Path> {
        self.current.as_ref()?.path.as_deref()
    }
    pub fn title(&self) -> String {
        match &self.current {
            Some(c) if !c.title.is_empty() => c.title.clone(),
            _ => self.player.state().title.clone(),
        }
    }

    /// How many have been opened so far.
    pub fn opened(&self) -> u32 {
        self.opened
    }

    fn start(&mut self, c: Current) {
        self.opened += 1;
        (self.sub_delay, self.audio_delay) = (0.0, 0.0);
        self.show_subtitles(true);
        self.asked_fields = false;
        self.bars = Bars::Unasked;
        if self.settings.enhancements.auto_crop {
            self.tell_enhancements();
        }
        let was_3d = self.player.view().three_d.on;
        let name = c.path.as_deref().map(Path::to_string_lossy);
        // (A share's file is looked into where it is, not as it is played.)
        let shared = c.path.as_deref().filter(|p| files::on_share(p));
        let from = shared.map_or(c.source.url.as_str().into(), Path::to_string_lossy);
        self.camera = camera::look(&from, &name.unwrap_or(c.title.as_str().into()));
        (self.sphere, self.other, self.told_colours) = (None, false, false);
        self.player.keep_frames(self.camera.is_some());
        self.player.open(&c.source, &c.title, 0.0, false);
        self.current = Some(c);
        self.three_d_known = false;
        // The next of a row of 3D videos is watched like the last, if it
        // says that it is one.
        if was_3d && self.camera.is_none() && self.guess_3d().1 {
            self.set_3d(true);
        }
    }

    pub fn open_path(&mut self, path: &Path) -> Result<()> {
        if formats::kind(path) == formats::Kind::Subtitle {
            anyhow::ensure!(
                self.current.is_some(),
                "open a video for these subtitles first"
            );
            self.add_subtitle_file(path);
            return Ok(());
        }
        smb::opened(path);
        if files::on_share(path) {
            let m = files::metadata(path)?;
            anyhow::ensure!(!m.dir, "{} is a folder", path.display());
        } else {
            anyhow::ensure!(path.exists(), "{} is not there", path.display());
        }
        #[cfg(not(target_os = "android"))]
        if disc::may_be(path) {
            self.open_disc(disc::look(path)?, Part::Main);
            return Ok(());
        }
        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.start(Current {
            source: Source::file(path),
            // (Where a share is mounted changes.)
            id: smb::url_of(path).unwrap_or_else(|| path.to_string_lossy().into_owned()),
            title,
            path: Some(path.to_path_buf()),
            ..Current::default()
        });
        Ok(())
    }

    /// Plays a DVD or a Blu-ray: its film, another of its videos, its menu.
    #[cfg(not(target_os = "android"))]
    pub fn open_disc(&mut self, d: Disc, part: Part) {
        let mut title = d.name.replace('_', " ");
        match part {
            Part::Main => {}
            Part::Title(n) => title += &format!(" · title {}", n + 1),
            Part::Menu => title += " · menu",
        }
        let outside = self
            .current
            .as_ref()
            .is_some_and(|c| c.outside && c.disc.as_ref().is_some_and(|o| o.0.path == d.path));
        self.start(Current {
            source: Source {
                url: d.url(part),
                ..Source::default()
            },
            title,
            path: d.path.is_file().then(|| d.path.clone()),
            disc: Some((d, part)),
            outside,
            ..Current::default()
        });
    }

    /// The disc that plays, and what of it.
    #[cfg(not(target_os = "android"))]
    pub fn disc(&self) -> Option<&(Disc, Part)> {
        self.current.as_ref()?.disc.as_ref()
    }

    /// Something else of the disc that plays.
    #[cfg(not(target_os = "android"))]
    pub fn open_part(&mut self, part: Part) {
        if let Some((d, _)) = self.disc().cloned() {
            self.open_disc(d, part);
        }
    }

    /// Which of the disc's videos plays, of `State::titles`; -1: its menu.
    #[cfg(not(target_os = "android"))]
    pub fn disc_title(&self) -> Option<i32> {
        let all = &self.player.state().titles;
        Some(match self.disc()?.1 {
            Part::Menu => -1,
            Part::Title(n) => all.iter().position(|t| t.0 == n)? as i32,
            Part::Main => {
                let longest = all.iter().map(|t| t.1).fold(0.0, f64::max);
                all.iter().position(|t| t.1 == longest)? as i32
            }
        })
    }

    /// As `open_path`, but asked for from outside Viddy.
    pub fn open_path_outside(&mut self, path: &Path) -> Result<()> {
        self.open_path(path)?;
        self.from_outside();
        Ok(())
    }

    /// What was just opened came from outside Viddy.
    pub fn from_outside(&mut self) {
        // (Subtitles for what is open change nothing.)
        if let Some(c) = self.current.as_mut() {
            c.outside |= !self.player.state().loaded;
        }
    }

    /// Plays an address as it is, without looking it up.
    pub fn open_url(&mut self, url: &str, title: &str) {
        self.start(Current {
            source: Source {
                url: url.into(),
                ..Source::default()
            },
            // (A number another app's file got says nothing the next time.)
            id: if url.starts_with("fdclose:") {
                format!("lent:{title}")
            } else {
                url.into()
            },
            title: title.into(),
            ..Current::default()
        });
    }

    /// Streams what was found at an address. `v` and `a` as in
    /// `Media::source`.
    pub fn open_media(&mut self, m: &Media, v: Option<usize>, a: Option<usize>) -> Result<()> {
        let source = m.source(v, a)?;
        self.start(Current {
            source,
            id: m.page.clone(),
            title: m.title.clone(),
            path: None,
            online_subs: m.subtitles.clone(),
            ..Current::default()
        });
        Ok(())
    }

    /// The next file in the folder (1), or the one before (-1).
    pub fn step_file(&mut self, d: i32) -> Result<()> {
        // On a disc, the next chapter.
        #[cfg(not(target_os = "android"))]
        if self.disc().is_some() {
            self.player.step_chapter(d);
            return Ok(());
        }
        let path = self
            .current
            .as_ref()
            .and_then(|c| c.path.clone())
            .context("only files have a next one")?;
        // Back, well into a video, is its start.
        if d < 0 && self.player.state().position > 10.0 {
            self.player.seek(0.0);
            return Ok(());
        }
        let mut next = browse::neighbour(&path, d);
        // (Two files of a camera are one video: the first plays both.)
        while next.as_deref().is_some_and(camera::second_of_pair) {
            next = next.and_then(|p| browse::neighbour(&p, d));
        }
        match next {
            Some(p) => self.open_path(&p),
            None => bail!(if d > 0 {
                "This is the last one in the folder"
            } else {
                "This is the first one in the folder"
            }),
        }
    }

    pub fn stop(&mut self) {
        self.player.stop();
        self.current = None;
    }

    // ------------------------------------------------------------- playing

    pub fn seek_fraction(&mut self, f: f32, dragging: bool) {
        let to = self.player.state().duration * f as f64;
        if dragging {
            self.player.seek_roughly(to);
        } else {
            self.player.seek(to);
        }
    }

    pub fn set_volume(&mut self, v: f32) {
        self.settings.volume = v.clamp(0.0, 1.0);
        self.settings.muted = false;
        self.player.set_volume(self.settings.volume, false);
        self.changed();
    }

    pub fn toggle_mute(&mut self) {
        self.settings.muted = !self.settings.muted;
        self.player
            .set_volume(self.settings.volume, self.settings.muted);
        self.changed();
    }

    // One button repeats the whole video, or a part of it: only one of the
    // two at a time.

    fn set_repeat(&mut self, video: bool, part: bool) {
        (self.settings.repeat, self.settings.repeat_part) = (video, part);
        self.player.set_repeat(video);
        if !part && self.player.state().ab.0.is_some() {
            self.player.clear_ab();
        }
        self.changed();
    }

    /// The whole video over and over, or no longer.
    pub fn toggle_repeat(&mut self) -> String {
        let on = !self.settings.repeat;
        self.pick_repeat(if on { Repeat::Video } else { Repeat::Off })
    }

    /// Sets A, then B, then ends it.
    pub fn cycle_ab(&mut self) -> String {
        let s = self.player.state();
        if !s.open {
            return "Open a video first".into();
        }
        if !s.seekable || s.duration <= 0.0 {
            return "No part of this can be repeated".into();
        }
        if !self.settings.repeat_part {
            self.set_repeat(false, true);
        }
        self.player.cycle_ab();
        match self.player.state().ab {
            (Some(a), Some(b)) => format!("Repeating {} to {}", time::clock(a), time::clock(b)),
            (Some(a), None) => format!("A is at {}: once more for B", time::clock(a)),
            _ => "Repeat: off".into(),
        }
    }

    /// The repeat button: what it does is chosen by `pick_repeat`.
    pub fn press_repeat(&mut self) -> String {
        if self.settings.repeat_part {
            self.cycle_ab()
        } else {
            self.toggle_repeat()
        }
    }

    pub fn pick_repeat(&mut self, r: Repeat) -> String {
        self.set_repeat(r == Repeat::Video, r == Repeat::Part);
        match r {
            Repeat::Off => "Repeat: off",
            Repeat::Video => "Repeat: the whole video",
            Repeat::Part => "Repeat a part: the button sets A, then B",
        }
        .into()
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }
    pub fn set_speed(&mut self, v: f64) {
        self.speed = v.clamp(0.25, 4.0);
        self.player.set_speed(self.speed);
    }
    /// By tenths. Says how fast it is then.
    pub fn step_speed(&mut self, d: i32) -> String {
        self.set_speed((self.speed * 100.0 + d as f64 * 10.0).round() / 100.0);
        format!("Speed {}", viddy_core::settings::speed_label(self.speed))
    }
    pub fn pitch(&self) -> i32 {
        self.pitch
    }
    pub fn set_pitch(&mut self, v: i32) {
        self.pitch = v.clamp(-12, 12);
        self.player.set_pitch(self.pitch);
    }

    pub fn set_replaygain(&mut self, r: ReplayGain) {
        self.settings.replaygain = r;
        self.player.set_replaygain(r);
        self.changed();
    }

    /// Where it is: "1:02 of 4:10 (25 %) · Chapter 2: The Storm".
    pub fn place(&self) -> String {
        let s = self.player.state();
        let mut out = time::clock(s.position);
        if s.duration > 0.0 {
            let part = (s.position / s.duration * 100.0).clamp(0.0, 100.0);
            out += &format!(" of {} ({part:.0} %)", time::clock(s.duration));
        }
        if let Some(i) = s.chapter() {
            out += &format!(" · {}", self.chapter_label(i));
        }
        out
    }

    /// "Chapter 2: The Storm".
    pub fn chapter_label(&self, i: usize) -> String {
        let name = self.player.state().chapters.get(i).map_or("", |c| &c.1);
        // (Many are only called what they are.)
        if name.is_empty() || name.to_lowercase().starts_with("chapter ") {
            format!(
                "Chapter {} of {}",
                i + 1,
                self.player.state().chapters.len()
            )
        } else {
            format!("Chapter {}: {name}", i + 1)
        }
    }

    pub fn go_to_chapter(&mut self, i: usize) {
        if let Some(at) = self.player.state().chapters.get(i).map(|c| c.0) {
            self.player.seek(at);
        }
    }

    /// The next chapter (1), or back (-1): well into one to its start, else to
    /// the one before. Says which.
    pub fn step_chapter(&mut self, d: i32) -> String {
        let s = self.player.state();
        if s.chapters.is_empty() {
            return "This video has no chapters".into();
        }
        let now = s.chapter();
        let to = match now {
            Some(i) if d < 0 && s.position > s.chapters[i].0 + 3.0 => i as i32,
            i => i.map_or(-1, |i| i as i32) + d,
        };
        if to as usize >= s.chapters.len() && to >= 0 {
            return "This is the last chapter".into();
        }
        let to = to.max(0) as usize;
        self.go_to_chapter(to);
        self.chapter_label(to)
    }

    // ---------------------------------------------------- the view, and 3D

    pub fn view(&self) -> &View {
        self.player.view()
    }

    fn change_view(&mut self, f: impl FnOnce(&mut View, &view::Shape)) {
        if self.player.state().open {
            let mut v = *self.player.view();
            f(&mut v, &self.player.shape());
            if v != *self.player.view() {
                self.player.set_view(v);
            }
        }
    }

    /// The picture follows the mouse or a finger, by `dx`, `dy` in a window
    /// of `w`×`h`; inside a VR video, one looks around.
    pub fn drag_view(&mut self, dx: f64, dy: f64, w: f64, h: f64) {
        self.change_view(|v, s| v.drag(dx, dy, s, w, h));
    }

    /// Nearer by `by` (below 1: further away), around `x`, `y` from the
    /// window's middle.
    pub fn zoom_view(&mut self, by: f64, x: f64, y: f64, w: f64, h: f64) {
        self.change_view(|v, s| v.nearer(by, x, y, s, w, h));
    }

    /// Both at once, as two fingers do: nearer around `x`, `y`, then along
    /// with them by `dx`, `dy`.
    #[allow(clippy::too_many_arguments)]
    pub fn pinch_view(&mut self, by: f64, x: f64, y: f64, dx: f64, dy: f64, w: f64, h: f64) {
        self.change_view(|v, s| {
            v.nearer(by, x, y, s, w, h);
            v.drag(dx, dy, s, w, h);
        });
    }

    /// The whole picture again; straight ahead again.
    pub fn reset_view(&mut self) {
        self.change_view(|v, _| v.reset());
    }

    /// How much of the bars beside the picture it fills, 0..1.
    pub fn set_fill(&mut self, fill: f64) -> String {
        let fill = (fill * 10.0).round().clamp(0.0, 10.0) / 10.0;
        let [w, h] = self.player.state().window;
        self.change_view(|v, s| {
            v.fill = fill;
            // (Held inside the window's edges, now that these are elsewhere.)
            v.drag(0.0, 0.0, s, w as f64, h as f64);
        });
        match fill {
            f if f <= 0.0 => "The whole picture".into(),
            f if f >= 1.0 => "The picture fills the screen".into(),
            f => format!("Fills {:.0} % of the bars", f * 100.0),
        }
    }
    pub fn step_fill(&mut self, d: i32) -> String {
        self.set_fill(self.view().fill + d as f64 / 10.0)
    }

    fn guess_3d(&self) -> (ThreeD, bool) {
        let name = self.current.as_ref().map_or(String::new(), |c| {
            let file = c.path.as_deref().and_then(Path::file_name);
            file.map_or(c.title.clone(), |f| f.to_string_lossy().into_owned())
        });
        view::guess(
            &name,
            self.player.shape().aspect,
            &self.player.state().stereo,
        )
    }

    /// The 3D video as it is watched, or would be: what it seems to be, until
    /// something else is chosen.
    pub fn three_d(&self) -> ThreeD {
        let now = self.player.view().three_d;
        if self.three_d_known {
            return now;
        }
        ThreeD {
            on: now.on,
            ..self.guess_3d().0
        }
    }

    fn change_3d(&mut self, f: impl FnOnce(&mut ThreeD)) {
        let mut t = self.three_d();
        f(&mut t);
        self.change_view(|v, _| {
            let old = v.three_d;
            v.three_d = t;
            // (What was zoomed into is elsewhere now.)
            if (old.on, old.projection, old.layout) != (t.on, t.projection, t.layout) {
                v.reset();
            }
        });
    }

    /// Watches it as 3D, or the frame as it is.
    pub fn set_3d(&mut self, on: bool) {
        self.change_3d(|t| t.on = on);
    }
    pub fn set_projection(&mut self, p: Projection) {
        self.change_3d(|t| t.projection = p);
        self.three_d_known = true;
    }
    pub fn set_layout(&mut self, l: Layout) {
        self.change_3d(|t| t.layout = l);
        self.three_d_known = true;
    }
    pub fn set_second_eye(&mut self, second: bool) {
        self.change_3d(|t| t.second = second);
        self.three_d_known = true;
    }
    pub fn set_squeezed(&mut self, on: bool) {
        self.change_3d(|t| t.squeezed = on);
        self.three_d_known = true;
    }

    /// The shape of the video is known now, and with it what 3D it may be.
    fn settle_3d(&mut self) {
        let now = self.player.view().three_d;
        if now.on && !self.three_d_known && self.three_d() != now {
            self.change_3d(|_| {});
        }
    }

    /// A 360° camera's file: what it holds is known now, and is watched as
    /// such from the start.
    fn settle_sphere(&mut self) {
        let Some(camera) = &self.camera else { return };
        let state = self.player.state();
        if !(state.loaded || self.player.held()) || !self.player.can_view() {
            return;
        }
        let videos: Vec<(u32, u32)> = state
            .of("video")
            .filter(|t| !t.art)
            .map(|t| t.size)
            .collect();
        if videos.is_empty() || videos.contains(&(0, 0)) {
            return;
        }
        let sphere = camera.sphere(&videos);
        let other = camera.other.clone();
        // Once in one piece, nothing changes any more.
        if !sphere.is_some_and(|s| s.lacks_other) {
            self.camera = None;
            self.player
                .keep_frames(sphere.is_some_and(|s| s.join.is_some()));
        } else if !self.other {
            self.other = true;
            if let Some(o) = other {
                self.player.add_video(&files::url(&o));
                if self.player.held() {
                    return self.settle_sphere();
                }
            }
        }
        if sphere == self.sphere {
            return;
        }
        let first = self.sphere.is_none();
        self.sphere = sphere;
        let Some(s) = sphere else { return };
        if let Some(how) = s.join {
            self.player.join(how, s.swapped);
        }
        let on = first || self.player.view().three_d.on;
        self.change_view(|v, _| {
            v.lenses = s.lenses;
            v.three_d = ThreeD {
                on,
                layout: Layout::Mono,
                projection: s.projection,
                second: false,
                squeezed: false,
            };
            if first {
                v.reset();
            }
        });
        self.three_d_known = true;
    }

    // ------------------------------------------------- subtitles and sound

    fn tell_languages(&mut self) {
        let s = &self.settings;
        self.player
            .set_languages(&s.audio_language, &s.subtitle_language);
    }

    /// The language to choose from now on ("" for the video's own choice),
    /// and at once for the video that is open.
    pub fn set_audio_language(&mut self, code: &str) {
        self.settings.audio_language = code.into();
        self.tell_languages();
        self.changed();
        let state = self.player.state();
        let id = state
            .of("audio")
            .find(|t| lang::is(code, &t.lang))
            .map(|t| t.id);
        let is = state
            .of("audio")
            .any(|t| t.selected && lang::is(code, &t.lang));
        if id.is_some() && !is {
            self.player.select("audio", id);
        }
    }

    /// The same for the subtitles (or `lang::NONE`).
    pub fn set_subtitle_language(&mut self, code: &str) {
        self.settings.subtitle_language = code.into();
        self.tell_languages();
        self.changed();
        if code == lang::NONE {
            self.player.select("sub", None);
        } else {
            self.pick_subtitle_language();
        }
    }

    /// Shows subtitles in the language preferred, if there are any: in the
    /// video, beside it, or online (those people wrote before a machine's).
    fn pick_subtitle_language(&mut self) -> bool {
        let want = self.settings.subtitle_language.clone();
        let state = self.player.state();
        if state
            .of("sub")
            .any(|t| t.selected && lang::is(&want, &t.lang))
        {
            return true;
        }
        let video = self.file().map(Path::to_path_buf).unwrap_or_default();
        let all = self.subtitles();
        let find = |machine: bool| {
            all.iter().position(|(_, s)| match s {
                SubItem::Track(id) => state
                    .of("sub")
                    .any(|t| t.id == *id && lang::is(&want, &t.lang) && !machine),
                SubItem::File(f) => lang::file_is(&want, f, &video) && !machine,
                SubItem::Online(s) => lang::is(&want, &s.lang) && s.auto == machine,
            })
        };
        let found = find(false).or_else(|| find(true));
        if found.is_some() {
            self.pick_subtitle(found);
        }
        found.is_some()
    }

    /// Every subtitle there is to choose: in the video, beside it, online.
    pub fn subtitles(&self) -> Vec<(String, SubItem)> {
        let state = self.player.state();
        let mut out: Vec<(String, SubItem)> = Vec::new();
        let mut added: Vec<&str> = Vec::new();
        for t in state.of("sub") {
            added.extend(t.external.as_deref());
            out.push((t.label(), SubItem::Track(t.id)));
        }
        let Some(c) = &self.current else {
            return out;
        };
        let is_added = |from: &str, ttml: bool| match ttml {
            true => added.contains(&ttml::converted(from).to_string_lossy().as_ref()),
            false => added.contains(&from),
        };
        for f in c.path.iter().flat_map(|p| subs::find(p)) {
            let from = match ttml::is_ttml(&f) {
                true => f.to_string_lossy().into_owned(),
                false => files::url(&f),
            };
            if !is_added(&from, ttml::is_ttml(&f)) {
                let name = f.file_name().unwrap_or_default().to_string_lossy();
                out.push((name.into_owned(), SubItem::File(f)));
            }
        }
        for s in &c.online_subs {
            if !is_added(&s.url, s.ttml) {
                let auto = if s.auto { " (automatic)" } else { "" };
                out.push((format!("{}{auto}", s.label), SubItem::Online(s.clone())));
            }
        }
        out
    }

    /// Which of `subtitles()` shows.
    pub fn subtitle(&self) -> Option<usize> {
        self.player.state().of("sub").position(|t| t.selected)
    }

    pub fn pick_subtitle(&mut self, i: Option<usize>) {
        self.show_subtitles(true);
        match i.and_then(|i| self.subtitles().into_iter().nth(i)) {
            None => self.player.select("sub", None),
            Some((_, SubItem::Track(id))) => self.player.select("sub", Some(id)),
            Some((_, SubItem::File(f))) => self.add_subtitle_file(&f),
            Some((label, SubItem::Online(s))) if s.ttml => {
                self.convert_online(Subtitle { label, ..s });
            }
            Some((label, SubItem::Online(s))) => self.player.add_subtitle(&s.url, &label, &s.lang),
        }
    }

    /// Fetched and converted in the background, then shown.
    fn convert_online(&self, s: Subtitle) {
        let Some(c) = &self.current else { return };
        let (id, headers) = (c.id.clone(), c.source.headers.clone());
        let (tx, wake) = (self.news_tx.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let r = ttml::convert_url(&s.url, &headers).map_err(|e| format!("{e:#}"));
            let _ = tx.send(JobNews::Subtitle(id, s, r));
            wake();
        });
    }

    pub fn add_subtitle_file(&mut self, path: &Path) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let made = match ttml::is_ttml(path) {
            true => ttml::convert_file(path).map_err(|e| format!("{e:#}")),
            false => Ok(path.to_path_buf()),
        };
        match made {
            Ok(p) => self.player.add_subtitle(&files::url(&p), &name, ""),
            Err(e) => {
                let s = Subtitle {
                    label: name,
                    ..Subtitle::default()
                };
                let id = self.current.as_ref().map(|c| c.id.clone());
                let _ = self
                    .news_tx
                    .send(JobNews::Subtitle(id.unwrap_or_default(), s, Err(e)));
                // (Paused, nothing else may come to have it read.)
                (self.wake)();
            }
        }
    }

    /// The next of the subtitles (1) or the one before (-1); none is one of
    /// them. Says which.
    pub fn step_subtitle(&mut self, d: i32) -> String {
        let all = self.subtitles();
        // (Of those online there may be hundreds: only what people wrote.)
        let use_it = |s: &SubItem| !matches!(s, SubItem::Online(s) if s.auto);
        let some: Vec<usize> = (0..all.len()).filter(|i| use_it(&all[*i].1)).collect();
        if some.is_empty() {
            return "There are no subtitles".into();
        }
        let now = self.subtitle();
        let at = now.map_or(0, |n| {
            some.iter().position(|i| *i == n).map_or(0, |p| p + 1)
        });
        let to = (at as i32 + d).rem_euclid(some.len() as i32 + 1) as usize;
        if to == 0 {
            self.pick_subtitle(None);
            return "Subtitles: off".into();
        }
        self.pick_subtitle(Some(some[to - 1]));
        format!(
            "Subtitles: {} ({to} of {})",
            all[some[to - 1]].0,
            some.len()
        )
    }

    fn show_subtitles(&mut self, on: bool) {
        self.subs_hidden = !on;
        self.player.show_subtitles(on);
    }

    /// They are chosen, but don't show.
    pub fn subtitles_hidden(&self) -> bool {
        self.subs_hidden
    }

    pub fn toggle_subtitles(&mut self) -> String {
        if self.subtitle().is_none() {
            return "No subtitles are chosen".into();
        }
        self.show_subtitles(self.subs_hidden);
        let how = if self.subs_hidden { "hidden" } else { "shown" };
        format!("Subtitles {how}")
    }

    /// The next of the sound tracks.
    pub fn step_sound(&mut self) -> String {
        let all = self.sounds();
        match all.len() {
            0 => "This video has no sound".into(),
            1 => format!("Sound: {} (the only one)", all[0]),
            n => {
                let to = self.sound().map_or(0, |i| (i + 1) % n);
                self.pick_sound(to);
                format!("Sound: {} ({} of {n})", all[to], to + 1)
            }
        }
    }

    pub fn sounds(&self) -> Vec<String> {
        self.player.state().of("audio").map(|t| t.label()).collect()
    }
    pub fn sound(&self) -> Option<usize> {
        self.player.state().of("audio").position(|t| t.selected)
    }
    pub fn pick_sound(&mut self, i: usize) {
        let id = self.player.state().of("audio").nth(i).map(|t| t.id);
        self.player.select("audio", id);
    }

    pub fn sub_delay(&self) -> f64 {
        self.sub_delay
    }
    pub fn audio_delay(&self) -> f64 {
        self.audio_delay
    }
    /// By tenths of a second.
    pub fn step_sub_delay(&mut self, d: i32) {
        self.sub_delay = ((self.sub_delay * 10.0).round() + d as f64) / 10.0;
        self.player.set_sub_delay(self.sub_delay);
    }
    pub fn step_audio_delay(&mut self, d: i32) {
        self.audio_delay = ((self.audio_delay * 20.0).round() + d as f64) / 20.0;
        self.player.set_audio_delay(self.audio_delay);
    }
    pub fn step_sub_size(&mut self, d: i32) {
        let v = (self.settings.subtitle_size * 10.0).round() + d as f32;
        self.settings.subtitle_size = (v / 10.0).clamp(0.3, 4.0);
        self.player.set_sub_scale(self.settings.subtitle_size);
        self.changed();
    }

    // -------------------------------------------------------- enhancements

    pub fn enhance(&mut self, f: impl FnOnce(&mut Enhancements)) {
        f(&mut self.settings.enhancements);
        // (Reset, or forgotten.)
        if self.settings.enhancements.own == 0 {
            self.own_on.clear();
        }
        if !self.settings.enhancements.preset {
            self.preset_on = None;
        }
        if !self.settings.enhancements.script {
            self.script_on = None;
        }
        self.tell_enhancements();
        self.changed();
    }

    /// The equalizer's bands back to 0, and nothing else.
    pub fn flatten_eq(&mut self) {
        self.enhance(|e| e.flatten_eq());
    }

    /// The effects back where they start, filling the screen among them.
    pub fn reset_effects(&mut self) {
        self.enhance(|e| e.reset_effects());
        if self.view().fill > 0.0 {
            self.set_fill(0.0);
        }
    }

    /// The upscaling and every shader off.
    pub fn shaders_off(&mut self) {
        self.enhance(|e| e.shaders_off());
    }

    /// The upscaling and the shaders by kind, in the order they are applied
    /// in: the upscaling is a filter of the decoded picture, the rest follow
    /// as it is drawn. Last, though it comes first of all, VapourSynth.
    pub fn shader_groups(&self) -> [ShaderGroup; 5] {
        let e = &self.settings.enhancements;
        let group = |label, detail: String| ShaderGroup {
            label,
            on: e.enabled && !detail.is_empty(),
            detail,
        };
        let upscaler = if e.upscaler.on() {
            e.upscaler.label().into()
        } else {
            String::new()
        };
        let own = match self.own_on.as_slice() {
            [] => String::new(),
            [one] => file_stem(one),
            more => format!("{} on", more.len()),
        };
        let looks: Vec<&str> = Look::ALL
            .iter()
            .filter(|l| e.look(**l))
            .map(|l| l.label())
            .collect();
        let preset = self.preset_on.as_ref();
        [
            group("AI Upscaling", upscaler),
            group("MPV Shaders", own),
            group("Filters", looks.join(" · ")),
            group(
                "RetroArch Shaders",
                preset.map_or(String::new(), |p| file_stem(Path::new(p))),
            ),
            group(
                "VapourSynth",
                self.script_on.as_deref().map_or(String::new(), file_stem),
            ),
        ]
    }

    /// Counts up whenever the enhancements, or the lists of shaders, may have
    /// changed: for an interface to know that what it shows of them is old.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn deinterlace(&self) -> Deinterlace {
        self.settings.enhancements.deinterlace
    }

    /// Says what comes of it.
    pub fn set_deinterlace(&mut self, d: Deinterlace) -> String {
        self.enhance(|e| e.deinterlace = d);
        let s = self.player.state();
        let to = match (d, s.shape.interlaced) {
            _ if !s.has_video() => "",
            (Deinterlace::Auto, true) => " (this video is interlaced)",
            (Deinterlace::Auto, false) => " (this video isn't interlaced)",
            _ => "",
        };
        format!("Deinterlacing: {}{to}", d.label())
    }

    /// Auto, on, off, and around again.
    pub fn cycle_deinterlace(&mut self) -> String {
        self.set_deinterlace(self.deinterlace().next())
    }

    /// The video as the enhancements get it.
    pub(crate) fn shape(&self) -> VideoShape {
        let shape = self.player.state().shape;
        if self.caps.filters {
            self.settings.enhancements.prepared(&shape)
        } else {
            shape
        }
    }

    /// It is being deinterlaced.
    pub fn deinterlacing(&self) -> bool {
        let e = &self.settings.enhancements;
        let s = self.player.state();
        self.caps.filters && s.has_video() && e.deinterlaces(&s.shape)
    }

    /// Phones' decoders don't say which pictures are interlaced: the file is
    /// asked, in the background.
    fn ask_fields(&mut self) {
        let s = self.player.state();
        if self.asked_fields || !s.loaded || !s.hwdec.contains("mediacodec") {
            return;
        }
        self.asked_fields = true;
        let Some(c) = &self.current else { return };
        // (What has more lines, or comes from the web, never is; and an
        // address lent by another app can be read only once.)
        if s.shape.height > 1088 || c.path.is_none() {
            return;
        }
        let (source, n) = (c.source.clone(), self.opened);
        let (tx, wake) = (self.news_tx.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let p = viddy_core::probe::probe(&source);
            if p.is_ok_and(|p| p.video().is_some_and(|v| v.interlaced)) {
                let _ = tx.send(JobNews::Interlaced(n));
                wake();
            }
        });
    }

    /// Looks for the black bars, in the background, once they are wanted.
    fn ask_bars(&mut self) {
        let e = &self.settings.enhancements;
        let s = self.player.state();
        if !e.enabled || !e.auto_crop || self.bars != Bars::Unasked {
            return;
        }
        if !s.loaded || !s.has_video() || s.shape.width == 0 {
            return;
        }
        let Some(c) = &self.current else { return };
        // (What another app lends can be read only once, a disc not at all.)
        if ["fdclose://", "dvd://", "bd://"]
            .iter()
            .any(|p| c.source.url.starts_with(p))
        {
            self.bars = Bars::Found(None);
            return;
        }
        self.bars = Bars::Looking;
        let (source, n) = (c.source.clone(), self.opened);
        let (duration, size) = (s.duration, (s.shape.width, s.shape.height));
        let (tx, wake) = (self.news_tx.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let found = viddy_core::bars::find(&source, duration, size);
            let _ = tx.send(JobNews::Bars(n, found));
            wake();
        });
    }

    /// The enhancements with the black bars in place of the crop, if it is so
    /// chosen.
    fn with_bars(&self) -> Enhancements {
        let mut e = self.settings.enhancements;
        if e.auto_crop {
            let found = match self.bars {
                Bars::Found(Some(b)) => b,
                _ => [0.0; 4],
            };
            [e.crop_left, e.crop_right, e.crop_top, e.crop_bottom] = found;
        }
        e
    }

    /// What became of the looking for black bars, in words; "" while it is off.
    pub fn bars_note(&self) -> String {
        let e = &self.settings.enhancements;
        if !e.auto_crop {
            return String::new();
        }
        match self.bars {
            _ if !e.enabled => "The enhancements are switched off.".into(),
            Bars::Unasked => "Looked for once a video plays.".into(),
            Bars::Looking => "Looking for black bars…".into(),
            Bars::Found(None) => "This video can't be looked into.".into(),
            Bars::Found(Some(b)) if b == [0.0; 4] => "No black bars found.".into(),
            Bars::Found(Some(_)) => format!("Cut: {}", self.with_bars().crop_summary()),
        }
    }

    /// To the player. How fast Real-ESRGAN is here is tried first, when it is
    /// first wanted, and it starts once that is known.
    fn tell_enhancements(&mut self) {
        self.revision += 1;
        self.settings.enhancements.script = self.script_on.is_some();
        self.try_script();
        let mut e = self.with_bars();
        let untried = self.untried();
        #[cfg(not(target_os = "android"))]
        if untried && !self.trying {
            self.trying = true;
            let drawn = e.upscaler == Upscaler::EsrganDrawn;
            let (tx, wake) = (self.news_tx.clone(), self.wake.clone());
            std::thread::spawn(move || {
                let _ = tx.send(JobNews::Speed(drawn, crate::try_esrgan(drawn)));
                wake();
            });
        }
        if untried {
            e.upscaler = Upscaler::Off;
        }
        e.own = self.own_on.len() as u32;
        e.preset = self.preset_on.is_some();
        self.settings.enhancements.preset = e.preset;
        self.player.set_own_shaders(self.own_shaders());
        self.player.set_enhancements(&e);
        self.player
            .set_preset(self.preset().map(|p| (p, e.look_lines)));
    }

    /// The RetroArch preset that is to be drawn with.
    fn preset(&self) -> Option<PathBuf> {
        let e = &self.settings.enhancements;
        let folder = self.settings.preset_folder.as_ref()?;
        e.enabled
            .then_some(self.preset_on.as_ref())
            .flatten()
            .map(|p| folder.join(p))
    }

    // ------------------------------------------------- RetroArch's presets

    pub fn set_preset_folder(&mut self, dir: Option<PathBuf>) {
        self.settings.preset_folder = dir;
        self.preset_on = None;
        self.presets_at.clear();
        self.presets_search.clear();
        self.rescan_presets();
        self.changed();
    }

    /// Looks in the folder again.
    pub fn rescan_presets(&mut self) {
        self.presets_found = self
            .settings
            .preset_folder
            .as_deref()
            .map_or_else(Vec::new, presets::find);
        if self.preset_rows().is_empty() {
            self.presets_at.clear();
        }
        self.tell_enhancements();
    }

    /// The folders and presets listed now, and which of them is on.
    pub fn preset_rows(&self) -> Vec<(presets::Row, bool)> {
        presets::rows(&self.presets_found, &self.presets_at, &self.presets_search)
            .into_iter()
            .map(|r| {
                let on = self.preset_on.as_ref() == Some(&r.path);
                (r, on)
            })
            .collect()
    }

    /// The folder being looked at, "" at the top.
    pub fn presets_at(&self) -> &str {
        &self.presets_at
    }

    pub fn presets_up(&mut self) {
        self.presets_at = presets::above(&self.presets_at);
        self.changed();
    }

    pub fn search_presets(&mut self, words: &str) {
        self.presets_search = words.to_string();
        self.changed();
    }

    pub fn presets_search(&self) -> &str {
        &self.presets_search
    }

    /// Opens the folder, or turns the preset on, or off again. Says what to
    /// tell of it.
    pub fn pick_preset(&mut self, i: usize) -> Option<&'static str> {
        let (row, on) = self.preset_rows().into_iter().nth(i)?;
        if row.folder {
            self.presets_at = row.path;
            self.changed();
            return None;
        }
        self.preset_on = (!on).then_some(row.path);
        let loading = (!on).then_some("Loading the preset: a large one takes a while");
        self.tell_enhancements();
        self.changed();
        loading
    }

    /// What is to be said above them.
    pub fn preset_note(&self) -> String {
        match &self.settings.preset_folder {
            None => "Choose the folder of RetroArch's slang shaders, here or in Settings.".into(),
            Some(d) if self.presets_found.is_empty() => format!(
                "No .slangp presets in {}. RetroArch's older .glslp ones can't be run.",
                d.display()
            ),
            Some(_) if self.preset_rows().is_empty() => "Nothing found.".into(),
            Some(_) => "For watching: exports are made without it.".into(),
        }
    }

    // ------------------------------------------------------------ mpv's shaders

    /// The folder looked in (none: not chosen).
    pub fn set_shader_folder(&mut self, dir: Option<PathBuf>) {
        self.settings.shader_folder = dir;
        self.own_on.clear();
        self.rescan_shaders();
        self.changed();
    }

    /// Looks in the folder again. (Only when asked: it may be on a share.)
    pub fn rescan_shaders(&mut self) {
        self.own_found = self
            .settings
            .shader_folder
            .as_deref()
            .map_or_else(Vec::new, own_shaders::find);
        let found = &self.own_found;
        self.own_on.retain(|p| found.iter().any(|s| s.path == *p));
        self.tell_own();
        self.scripts_found = self
            .settings
            .script_folder
            .as_deref()
            .filter(|_| !cfg!(target_os = "android"))
            .map_or_else(Vec::new, vapoursynth::find);
        let found = &self.scripts_found;
        let gone = |p: &PathBuf| !found.iter().any(|s| s.path == *p);
        if self.script_on.as_ref().is_some_and(gone) {
            self.set_script(None);
        }
        self.rescan_presets();
    }

    fn tell_own(&mut self) {
        self.settings.enhancements.own = self.own_on.len() as u32;
        self.tell_enhancements();
    }

    /// Those that are on, in the order they were turned on.
    fn own_shaders(&self) -> Vec<Shader> {
        self.own_on
            .iter()
            .filter_map(|p| own_shaders::load(p))
            .collect()
    }

    pub fn shader_rows(&self) -> Vec<ShaderRow> {
        let computes = self.caps.compute && self.player.computes();
        self.own_found
            .iter()
            .map(|s| ShaderRow {
                name: s.name.clone(),
                order: self
                    .own_on
                    .iter()
                    .position(|p| *p == s.path)
                    .map_or(0, |i| i as u32 + 1),
                enabled: computes || !s.computes,
            })
            .collect()
    }

    pub fn toggle_shader(&mut self, i: usize) {
        let Some(path) = self.own_found.get(i).map(|s| s.path.clone()) else {
            return;
        };
        match self.own_on.iter().position(|p| *p == path) {
            Some(at) => {
                self.own_on.remove(at);
            }
            None if self.shader_rows()[i].enabled => self.own_on.push(path),
            None => return,
        }
        self.tell_own();
        self.changed();
    }

    /// What is to be said below them.
    pub fn shader_note(&self) -> String {
        match &self.settings.shader_folder {
            None => "Choose a folder with shaders made for mpv, here or in Settings.".into(),
            Some(d) if self.own_found.is_empty() => {
                format!("No shaders made for mpv in {}.", d.display())
            }
            Some(_) if self.own_on.len() > 1 => "They run in the order of their numbers.".into(),
            Some(_) => String::new(),
        }
    }

    // ------------------------------------------------------- VapourSynth scripts

    /// The folder they are in (none: not chosen). Nothing in it is run before it
    /// is picked.
    pub fn set_script_folder(&mut self, dir: Option<PathBuf>) {
        self.settings.script_folder = dir;
        self.set_script(None);
        self.rescan_shaders();
        self.changed();
    }

    fn set_script(&mut self, script: Option<PathBuf>) {
        self.script_on = script;
        // (Also the same again: it may have been changed.)
        self.script_tried = None;
        self.settings.enhancements.scripted = None;
        self.tell_enhancements();
        self.changed();
    }

    /// Scripts can be run here.
    fn runs_scripts(&self) -> bool {
        self.caps.vapoursynth && !cfg!(target_os = "android")
    }

    /// Their names, and which is on.
    pub fn script_rows(&self) -> Vec<(String, bool)> {
        self.scripts_found
            .iter()
            .map(|s| (s.name.clone(), self.script_on.as_ref() == Some(&s.path)))
            .collect()
    }

    /// Turns it on, and the one before off; or off again.
    pub fn pick_script(&mut self, i: usize) {
        let Some(path) = self.scripts_found.get(i).map(|s| s.path.clone()) else {
            return;
        };
        let off = self.script_on.as_ref() == Some(&path);
        if off || self.runs_scripts() {
            self.set_script((!off).then_some(path));
        }
    }

    /// What is to be said below them.
    pub fn script_note(&self) -> String {
        if cfg!(target_os = "android") {
            return "On the desktop only: there is no VapourSynth for phones, nor its plugins."
                .into();
        }
        if !self.caps_known {
            return String::new();
        }
        if !self.caps.vapoursynth {
            return "Its filter is missing from Viddy's package, or FFmpeg can't run it.".into();
        }
        const SHUT_IN: &str = "Scripts are programs. Viddy runs them shut in: they can't reach the network, change anything, or read your files outside this folder.";
        let e = &self.settings.enhancements;
        let Some(dir) = &self.settings.script_folder else {
            return format!("Choose a folder with VapourSynth scripts (.vpy). {SHUT_IN}");
        };
        if let Some(why) = vapoursynth::folder_problem(dir) {
            return why;
        }
        if self.scripts_found.is_empty() {
            return format!("No .vpy scripts in {}.", dir.display());
        }
        match (self.script_on.is_some(), e.scripted) {
            (true, _) if !e.enabled => SWITCHED_OFF.into(),
            (true, None) if self.script_tried.is_some() => "Starting the script…".into(),
            (true, None) => "It starts with the next video.".into(),
            (true, Some(s)) => {
                let ((w, h), (ow, oh)) = (s.input, s.output);
                let mut out = vec!["The script is running".to_string()];
                if (w, h) != (ow, oh) {
                    out.push(format!("{w}×{h} → {ow}×{oh}"));
                }
                if s.factor > 1 {
                    out.push(format!("{}× the frames", s.factor));
                }
                out.join(" · ")
            }
            (false, _) => SHUT_IN.into(),
        }
    }

    /// Tries the script that is on with the video that is open, once for each
    /// size and rate: what it makes has to be known before it can be played.
    fn try_script(&mut self) {
        let e = &self.settings.enhancements;
        let shape = e.deinterlaced(&self.player.state().shape);
        let wanted = self
            .script_on
            .clone()
            .filter(|_| e.enabled && self.runs_scripts() && shape.fps > 0.0)
            .zip(vapoursynth::input_size(&shape))
            .map(|(path, size)| (path, size, shape.fps));
        // (Nothing open, or switched off: what is known may be of use again.)
        if wanted.is_none() && self.script_on.is_some() || wanted == self.script_tried {
            return;
        }
        self.script_tried = wanted.clone();
        self.script_number += 1;
        self.settings.enhancements.scripted = None;
        #[cfg(not(target_os = "android"))]
        if let Some(((path, size, fps), folder)) = wanted.zip(self.settings.script_folder.clone()) {
            let number = self.script_number;
            let (tx, wake) = (self.news_tx.clone(), self.wake.clone());
            std::thread::spawn(move || {
                let r = vapoursynth::what(&folder, &path, fps).and_then(|what| {
                    let said = crate::mpv::try_script(what, size)?;
                    Scripted::new(what, size, fps, &said)
                });
                let _ = tx.send(JobNews::Script(number, r));
                wake();
            });
        }
    }

    /// The script is off, as it does not work.
    fn script_failed(&mut self, why: &str) -> Notice {
        let name = self.script_on.as_deref().map_or(String::new(), file_stem);
        self.set_script(None);
        let why: String = why.chars().take(200).collect();
        Notice::Toast(format!("The script {name} is off: {why}"), true)
    }

    /// Real-ESRGAN is on, and how fast it is here is not known yet.
    fn untried(&self) -> bool {
        let e = &self.settings.enhancements;
        let drawn = e.upscaler == Upscaler::EsrganDrawn;
        e.enabled
            && e.upscaler.on()
            && self.caps.esrgan
            && self.caps.esrgan_speed[drawn as usize] == 0
    }

    /// All of them off, as every session starts.
    pub fn forget_enhancements(&mut self) {
        self.enhance(|e| *e = Enhancements::default());
    }

    /// By family: each says what the version of it that is on, or would be,
    /// does.
    pub fn upscalers(&self) -> Vec<Choice> {
        let on = self.settings.enhancements.upscaler;
        Upscaler::FAMILIES
            .iter()
            .enumerate()
            .map(|(i, all)| {
                let u = on.pick(i);
                let missing = self.upscaler_missing(u);
                Choice {
                    label: u.family(),
                    enabled: missing.is_none(),
                    detail: missing.unwrap_or_else(|| u.detail().into()),
                    versions: if all.len() > 1 {
                        all.iter().map(|u| u.version()).collect()
                    } else {
                        Vec::new()
                    },
                }
            })
            .collect()
    }

    /// Why an upscaler can't be had here.
    fn upscaler_missing(&self, u: Upscaler) -> Option<String> {
        if !u.on() {
            return None;
        }
        let phone = cfg!(target_os = "android");
        if phone {
            Some("On the desktop only: it is too much for phones.".into())
        } else if !self.caps_known {
            Some("Looking for a GPU…".into())
        } else if !self.caps.esrgan {
            Some(match &self.gpu {
                Err(why) => why.clone(),
                Ok(_) => "Its filter is missing from Viddy's package.".into(),
            })
        } else {
            None
        }
    }

    pub fn pick_upscaler(&mut self, family: usize) {
        self.enhance(|e| e.upscaler = e.upscaler.pick(family));
    }
    pub fn pick_upscaler_version(&mut self, version: usize) {
        self.enhance(|e| e.upscaler = e.upscaler.pick_version(version));
    }

    pub fn upscale_height_index(&self) -> usize {
        let on = self.settings.enhancements.upscale_height;
        UPSCALE_HEIGHTS.iter().position(|h| *h == on).unwrap_or(0)
    }

    pub fn interpolations(&self) -> Vec<Choice> {
        Interpolation::ALL
            .iter()
            .map(|i| {
                let (mut detail, mut enabled) = (i.detail().to_string(), true);
                match i {
                    Interpolation::Rife if !self.caps_known => {
                        detail = "Looking for a GPU…".into();
                        enabled = false;
                    }
                    Interpolation::Rife if !self.caps.rife => {
                        detail = if cfg!(target_os = "android") {
                            "On the desktop only, so far.".into()
                        } else {
                            self.gpu.as_ref().err().cloned().unwrap_or_default()
                        };
                        enabled = false;
                    }
                    Interpolation::Motion if !self.caps.filters => {
                        detail = "Follows the motion, in exports only.".into()
                    }
                    _ => {}
                }
                Choice {
                    label: i.label(),
                    detail,
                    enabled,
                    versions: Vec::new(),
                }
            })
            .collect()
    }

    /// What the motion interpolation does now, in words.
    pub fn motion_status(&self) -> String {
        let e = &self.settings.enhancements;
        let s = self.player.state();
        let mut out = Vec::new();
        let works = self.interpolations()[e.interpolation as usize].enabled;
        match e.interpolation {
            _ if !e.enabled => return SWITCHED_OFF.into(),
            Interpolation::Motion if !self.caps.filters => {
                out.push("The motion is followed when exporting".into());
            }
            Interpolation::Motion | Interpolation::Rife if works && s.shape.fps > 0.0 => {
                let from = self.shape().fps;
                let to = from * e.factor as f64;
                out.push(format!(
                    "{} → {} frames a second",
                    fps_label(from),
                    fps_label(to)
                ));
                if let (Interpolation::Rife, Ok(g)) = (e.interpolation, &self.gpu) {
                    out.push(format!("on {g}"));
                }
                out.push("If it stutters, choose a smaller picture".into());
            }
            _ => {}
        }
        out.join(". ")
    }

    /// The same of the upscaling.
    pub fn upscale_status(&self) -> String {
        let e = &self.settings.enhancements;
        let s = self.player.state();
        let mut out = Vec::new();
        if !e.enabled {
            return SWITCHED_OFF.into();
        }
        if e.upscaler.on() && self.caps.esrgan && s.shape.height > 0 {
            match e.redrawn(&self.shape(), self.caps) {
                Some(_) if self.untried() => {
                    out.push("Trying how fast Real-ESRGAN is on this GPU…".into());
                }
                Some((w, h)) => {
                    let to = format!("Redrawn from {} to {h} lines ({w}×{h})", h / 2);
                    out.push(match e.upscale_keeps_up(&self.shape(), self.caps) {
                        Some(false) => format!("{to}: more than this GPU can do as it plays"),
                        _ => to,
                    });
                }
                None => out.push(
                    "This video is too large to gain from it: choose a larger one to redraw".into(),
                ),
            }
        }
        out.join(". ")
    }

    /// What RIFE runs on, or why it can't; none while that is looked into.
    pub fn gpu(&self) -> Option<std::result::Result<&str, &str>> {
        let known = self.caps_known;
        known.then(|| self.gpu.as_deref().map_err(String::as_str))
    }

    pub fn interpolation_height_index(&self) -> usize {
        INTERPOLATION_HEIGHTS
            .iter()
            .position(|h| *h == self.settings.enhancements.interpolation_height)
            .unwrap_or(1)
    }

    pub(crate) fn caps(&self) -> Caps {
        self.caps
    }

    // -------------------------------------------------- a picture of it

    /// How large a picture of what shows is made (None: there is nothing): as
    /// large as the video, or as it is shown if that is larger.
    pub fn picture_size(&self) -> Option<(u32, u32)> {
        let s = self.player.state();
        let [w, h] = s.window.map(f64::from);
        if !s.loaded || !s.has_video() || s.shape.height == 0 || w < 1.0 || h < 1.0 {
            return None;
        }
        let v = self.view();
        let shape = self.player.shape();
        // Come nearer to, or filling the window: what of it one sees. Else the
        // whole picture, without the bars beside it.
        let aspect = if v.changed() && (v.zoom > 1.0 || v.inside()) || v.fill > 0.0 {
            w / h
        } else {
            v.aspect(&shape)
        };
        let [l, r, t, b] = shape.crop;
        let (mut vw, mut vh) = (s.shape.width as f64, s.shape.height as f64);
        if self.player.turn() % 180 == 90 {
            (vw, vh) = (vh, vw);
        }
        // (Pixels that aren't square make it wider, never less high.)
        let lines = (vh * (1.0 - t - b)).max(vw * (1.0 - l - r) / aspect);
        let shown = h.min(w / aspect);
        let high = lines
            .max(shown)
            .min(PICTURE_MOST)
            .min(PICTURE_MOST / aspect);
        Some((
            ((high * aspect).round() as u32).max(1),
            (high.round() as u32).max(1),
        ))
    }

    /// Writes such a picture (four bytes for each pixel, the top line first)
    /// among the user's own. What comes of it is a `Notice`.
    #[cfg(not(target_os = "android"))]
    pub fn save_picture(&self, w: u32, h: u32, mut pixels: Vec<u8>) {
        let name = self.picture_name();
        let users = directories::UserDirs::new();
        let pictures = users.and_then(|u| u.picture_dir().map(Path::to_path_buf));
        let dir = pictures.unwrap_or_else(|| self.settings.local_dir());
        let dir = dir.join("Viddy");
        let (tx, wake) = (self.news_tx.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let mut write = || -> Result<PathBuf> {
                std::fs::create_dir_all(&dir)?;
                let path = export::free_name(&dir, &name, "png");
                pixels.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
                let file = std::io::BufWriter::new(std::fs::File::create(&path)?);
                let mut png = png::Encoder::new(file, w, h);
                png.set_color(png::ColorType::Rgba);
                png.set_depth(png::BitDepth::Eight);
                let mut png = png.write_header()?;
                png.write_image_data(&pixels)?;
                png.finish()?;
                Ok(path)
            };
            let _ = tx.send(JobNews::Picture(write().map_err(|e| format!("{e:#}"))));
            wake();
        });
    }

    /// "The Film 1.02.03", the moment in it.
    pub fn picture_name(&self) -> String {
        let at = time::clock(self.player.state().position).replace(':', ".");
        format!("{} {at}", self.title())
    }

    // ---------------------------------------------------------- an address

    pub fn address(&self) -> &Address {
        &self.address
    }

    /// Looks what is behind an address; the answer comes into `address()`.
    pub fn look_up(&mut self, url: &str, cookies: Cookies) {
        let outside = self.address.outside;
        self.forget_address();
        let number = self.address.number;
        let cancel = Cancel::default();
        self.address = Address {
            url: url.trim().to_string(),
            cookies: cookies.clone(),
            busy: true,
            outside,
            cancel: cancel.clone(),
            number,
            ..Address::default()
        };
        let (tx, wake) = (self.news_tx.clone(), self.wake.clone());
        let url = self.address.url.clone();
        std::thread::spawn(move || {
            let r = online::scan(&url, &cookies, &cancel).map_err(|e| format!("{e:#}"));
            let _ = tx.send(JobNews::Address(number, r));
            wake();
        });
    }

    /// The address about to be looked up was given from outside Viddy.
    pub fn address_from_outside(&mut self) {
        self.address.outside = true;
    }

    pub fn forget_address(&mut self) {
        self.address.cancel.cancel();
        self.address = Address {
            number: self.address.number + 1,
            ..Address::default()
        };
    }

    /// The sound to start with: in the language preferred, if there is one.
    pub fn first_sound(&self) -> Option<usize> {
        let m = self.address.media.as_ref()?;
        m.first_sound(&self.settings.audio_language)
    }

    /// Plays what was found, without writing it to disk.
    pub fn stream_address(
        &mut self,
        v: Option<usize>,
        a: Option<usize>,
        subtitles: bool,
    ) -> Result<()> {
        let mut m = self
            .address
            .media
            .clone()
            .context("Look the address up first")?;
        if !subtitles {
            m.subtitles.clear();
        }
        self.open_media(&m, v, a)?;
        if self.address.outside {
            self.from_outside();
        }
        self.forget_address();
        Ok(())
    }

    /// Saves what was found to disk, as `online::SAVE_AS[container]`.
    pub fn save_address(
        &mut self,
        v: Option<usize>,
        a: Option<usize>,
        container: usize,
        subtitles: bool,
    ) -> Result<()> {
        let media = self
            .address
            .media
            .clone()
            .context("Look the address up first")?;
        if v.is_none() && a.is_none() {
            bail!("Choose a video or a sound format");
        }
        let save = Save {
            media,
            video: v,
            audio: a,
            container,
            subtitles,
            dir: self.settings.save_dir(&self.settings.download_dir),
            cookies: self.address.cookies.clone(),
        };
        self.forget_address();
        self.run_job(
            save.media.title.clone(),
            PathBuf::new(),
            move |cancel, progress| {
                let file = online::save(&save, cancel, |p| progress(p.fraction, p.text))?;
                Ok((file, None))
            },
        );
        Ok(())
    }

    // ---------------------------------------------------------------- jobs

    pub fn jobs(&self) -> &[JobInfo] {
        &self.jobs
    }

    /// Stops one under way, or puts one away that is over.
    pub fn close_job(&mut self, id: i32) {
        if let Some(j) = self.jobs.iter().find(|j| j.id == id) {
            j.cancel.cancel();
        }
        self.jobs.retain(|j| j.id != id);
    }

    /// Stops all of them and waits until they have tidied up.
    pub fn stop_jobs(&mut self) {
        for j in &self.jobs {
            j.cancel.cancel();
        }
        self.forget_estimate();
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
        self.jobs.clear();
    }

    pub fn job_file(&self, id: i32) -> Option<PathBuf> {
        self.jobs.iter().find(|j| j.id == id)?.file.clone()
    }

    pub fn busy(&self) -> bool {
        self.jobs.iter().any(|j| j.state == JobState::Running)
    }

    fn run_job(
        &mut self,
        title: String,
        target: PathBuf,
        work: impl FnOnce(&Cancel, &mut dyn FnMut(f32, String)) -> Result<(PathBuf, Option<String>)>
            + Send
            + 'static,
    ) {
        let id = self.next_job;
        self.next_job += 1;
        let cancel = Cancel::default();
        self.jobs.push(JobInfo {
            id,
            title,
            text: "Starting…".into(),
            fraction: -1.0,
            state: JobState::Running,
            file: None,
            target,
            cancel: cancel.clone(),
        });
        let (tx, wake) = (self.news_tx.clone(), self.wake.clone());
        self.workers.retain(|w| !w.is_finished());
        self.workers.push(std::thread::spawn(move || {
            let mut last: Option<Instant> = None;
            let r = work(&cancel, &mut |f, text| {
                if last.is_none_or(|t| t.elapsed().as_millis() > 150) {
                    last = Some(Instant::now());
                    let _ = tx.send(JobNews::Progress(id, f, text));
                    wake();
                }
            });
            let _ = tx.send(JobNews::Done(id, r.map_err(|e| format!("{e:#}"))));
            wake();
        }));
    }

    // -------------------------------------------------------------- export

    pub fn export_choices(&self) -> ExportChoices {
        let sound = !self.player.state().has_video();
        ExportChoices {
            encode: true,
            enhance: self.settings.enhancements.enabled,
            container: if sound { 4 } else { 0 },
            codec: 0,
            quality: 1,
            height: 0,
            hardware: true,
            range: self.ab_range().is_some(),
            name: self.title(),
            dir: self.export_dir(),
        }
    }

    /// The folder set for exports, if it is there (a drive may not be), else
    /// the video's own (also only if it can be written to by its path).
    fn export_dir(&self) -> PathBuf {
        let set = self.settings.export_dir.as_deref();
        let beside = self.file().and_then(Path::parent);
        set.filter(|d| d.is_dir())
            .or(beside.filter(|d| d.is_dir()))
            .map_or_else(
                || self.settings.save_dir(&self.settings.download_dir),
                Path::to_path_buf,
            )
    }

    /// Where exports go from now on (none: beside the video).
    pub fn set_export_dir(&mut self, dir: Option<PathBuf>) {
        self.settings.export_dir = dir;
        self.changed();
    }

    pub fn ab_range(&self) -> Option<(f64, f64)> {
        let (a, b) = self.player.state().ab;
        a.zip(b)
    }

    /// What changes in an export, with the enhancements or without them:
    /// "Noise 40 · RIFE 2× · speed 1.25×".
    pub fn export_summary(&self, enhance: bool) -> String {
        let mut parts = Vec::new();
        let e = Enhancements {
            enabled: enhance,
            ..self.settings.enhancements.for_export()
        };
        let e = e.summary();
        if !e.is_empty() {
            parts.push(e);
        }
        if self
            .settings
            .enhancements
            .deinterlaces(&self.player.state().shape)
        {
            parts.push("deinterlaced".into());
        }
        if self.speed != 1.0 {
            parts.push(format!(
                "speed {}",
                viddy_core::settings::speed_label(self.speed)
            ));
        }
        if self.pitch != 0 {
            parts.push(format!(
                "pitch {}",
                viddy_core::settings::pitch_label(self.pitch)
            ));
        }
        if parts.is_empty() {
            if enhance {
                "None are set: the picture stays as it is."
            } else {
                "Left out: the picture stays as it is."
            }
            .into()
        } else {
            parts.join(" · ")
        }
    }

    /// Why it can't be exported like this.
    pub fn export_problem(&self, c: &ExportChoices) -> Option<String> {
        let Some(cur) = &self.current else {
            return Some("Nothing is open".into());
        };
        if cur.source.url.starts_with("edl://") {
            return Some(
                "This stream comes in pieces: save it to disk, then export the file".into(),
            );
        }
        if cur.source.url.starts_with("fdclose://") {
            return Some(
                "Another app only lends this file: save it to a folder, then open it from there"
                    .into(),
            );
        }
        if ["dvd://", "bd://"]
            .iter()
            .any(|s| cur.source.url.starts_with(s))
        {
            return Some("A disc is only played, not exported".into());
        }
        let to = c.container();
        if self.sphere.is_some_and(|s| s.join.is_some()) && !to.audio_only() {
            return Some(
                "This camera's file has its picture in two halves, which an export does not join"
                    .into(),
            );
        }
        if !c.encode {
            return export::remux_problem(&self.probe(), to);
        }
        let codec = c.codec();
        match to {
            Container::Webm if !matches!(codec, VideoCodec::Av1 | VideoCodec::Vp9) => {
                Some("WebM holds AV1 or VP9 video: choose one of them".into())
            }
            Container::Mov if codec == VideoCodec::Vp9 => {
                Some("MOV does not hold VP9 video: choose another".into())
            }
            _ => None,
        }
    }

    /// What the player knows of the streams.
    fn probe(&self) -> Probe {
        let s = self.player.state();
        Probe {
            duration: s.duration,
            streams: s
                .tracks
                .iter()
                .filter(|t| t.external.is_none() || t.kind != "sub")
                .map(|t| Stream {
                    kind: if t.kind == "sub" { "subtitle" } else { &t.kind }.to_string(),
                    codec: t.codec.clone(),
                    cover: t.art,
                    ..Stream::default()
                })
                .collect(),
            ..Probe::default()
        }
    }

    fn export_job(&self, c: &ExportChoices, output: PathBuf) -> Result<Job> {
        let cur = self.current.as_ref().context("Nothing is open")?;
        let mut enhancements = self.with_bars().for_export();
        enhancements.enabled = c.enhance;
        // (For the script, which is to get the frame as it does in playing.)
        enhancements.turned = self.player.state().turned;
        // (The crop is of the frame as the file holds it; an export gets it
        // turned already.)
        let e = enhancements;
        let [l, r, t, b] = [e.crop_left, e.crop_right, e.crop_top, e.crop_bottom];
        [
            enhancements.crop_left,
            enhancements.crop_right,
            enhancements.crop_top,
            enhancements.crop_bottom,
        ] = match self.player.state().turned {
            90 => [b, t, l, r],
            180 => [r, l, b, t],
            270 => [t, b, r, l],
            _ => [l, r, t, b],
        };
        // (Where RIFE can't run it is left out, as in playing.)
        if enhancements.interpolation == Interpolation::Rife && !self.caps.rife {
            enhancements.interpolation = Interpolation::Off;
        }
        if enhancements.upscaler.on() && !self.caps.esrgan {
            enhancements.upscaler = Upscaler::Off;
        }
        Ok(Job {
            source: cur.source.clone(),
            output,
            container: c.container(),
            encode: c.encode.then(|| Encode {
                codec: c.codec(),
                quality: c.quality,
                hardware: c.hardware,
                height: export::HEIGHTS[c.height.min(export::HEIGHTS.len() - 1)],
                own_shaders: if enhancements.enabled {
                    self.own_shaders()
                } else {
                    Vec::new()
                },
                enhancements,
                interlaced: self.player.state().shape.interlaced,
                speed: self.speed,
                pitch: self.pitch,
                caps: Caps {
                    motion: self.caps.motion && export::motion_exports(),
                    ..self.caps
                },
            }),
            range: self.ab_range().filter(|_| c.range),
        })
    }

    /// How large it will be, in words. Reckoned anew when the choices have
    /// changed: to be asked again after a `wake`, until `estimating` ends.
    pub fn estimate(&mut self, c: &ExportChoices) -> &str {
        let job = match self.export_problem(c) {
            None => self.export_job(c, PathBuf::new()).ok(),
            Some(_) => None,
        };
        if job != self.estimate.job {
            self.forget_estimate();
            if let Some(job) = job {
                self.begin_estimate(job);
            }
        }
        &self.estimate.text
    }

    pub fn estimate_text(&self) -> &str {
        &self.estimate.text
    }
    pub fn estimating(&self) -> bool {
        self.estimate.busy
    }

    /// The export dialog is closed.
    pub fn forget_estimate(&mut self) {
        self.estimate.cancel.cancel();
        self.estimate = Estimate {
            number: self.estimate.number + 1,
            ..Estimate::default()
        };
    }

    fn begin_estimate(&mut self, job: Job) {
        let e = &mut self.estimate;
        e.text = "Working out the size…".into();
        e.busy = true;
        e.job = Some(job.clone());
        let (number, cancel) = (e.number, e.cancel.clone());
        let (tx, wake) = (self.news_tx.clone(), self.wake.clone());
        std::thread::spawn(move || {
            // More may be changed at once: this one is for nothing then.
            std::thread::sleep(std::time::Duration::from_millis(350));
            if cancel.is_cancelled() {
                return;
            }
            let say = |text: String, last| {
                let _ = tx.send(JobNews::Estimate(number, text, last));
                wake();
            };
            let mut last = String::new();
            let r = estimate::estimate(&job, &cancel, |s| {
                last = size_text(&s);
                if !s.sure {
                    say(format!("{last} · measuring…"), false);
                }
            });
            match r {
                Ok(()) => say(last, true),
                Err(_) if cancel.is_cancelled() => {}
                Err(e) => {
                    log::warn!("no size: {e:#}");
                    // (The guess, if there was one, is better than nothing.)
                    if last.is_empty() {
                        last = "The size can't be told beforehand".into();
                    }
                    say(last, true);
                }
            }
        });
    }

    pub fn start_export(&mut self, c: &ExportChoices) -> Result<()> {
        if let Some(p) = self.export_problem(c) {
            bail!(p);
        }
        anyhow::ensure!(!c.name.trim().is_empty(), "the file needs a name");
        // (Nor the name of one still being made.)
        let (name, ext) = (c.name.trim(), c.container().ext());
        let mut output = export::free_name(&c.dir, name, ext);
        for n in 2.. {
            let taken = |j: &JobInfo| j.state == JobState::Running && j.target == output;
            if !self.jobs.iter().any(taken) {
                break;
            }
            output = export::free_name(&c.dir, &format!("{name} ({n})"), ext);
        }
        let job = self.export_job(c, output.clone())?;
        self.forget_estimate();
        let title = output
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.run_job(title, output.clone(), move |cancel, progress| {
            let note = export::run(&job, cancel, |p| {
                let mut text = match p.fraction {
                    f if f >= 0.0 => format!("{:.0} %", f * 100.0),
                    _ => "Exporting…".into(),
                };
                if p.speed > 0.0 {
                    text += &format!(" · {:.2}× · {} left", p.speed, time::clock(p.left as f64));
                }
                progress(p.fraction, text)
            })?;
            Ok((output, note))
        });
        Ok(())
    }

    // -------------------------------------------------------------- events

    /// Takes in what happened: to be called after every `wake`.
    pub fn poll(&mut self) -> Vec<Notice> {
        let mut out = Vec::new();
        for e in self.player.poll() {
            match e {
                Event::Loaded => self.loaded(),
                Event::Ended => {
                    // (Not while something is being exported or saved.)
                    let outside = self.current.as_ref().is_some_and(|c| c.outside);
                    let wanted = self.close_this_time
                        || self.settings.close_at_end
                            && (outside || !self.settings.close_only_outside);
                    if wanted && !self.settings.repeat && !self.busy() {
                        out.push(Notice::Close);
                    }
                }
                Event::Failed(why) => {
                    let what = self.title();
                    #[cfg(not(target_os = "android"))]
                    let why = match self.disc().map(|d| d.0.kind) {
                        None => why,
                        Some(disc::Kind::Dvd) => {
                            format!("{why}. If it is copy-protected, that needs libdvdcss")
                        }
                        Some(disc::Kind::Bluray) => {
                            format!(
                                "{why}. If it is copy-protected, that needs libaacs and its keys"
                            )
                        }
                    };
                    self.current = None;
                    out.push(Notice::Toast(
                        format!("{what} can't be played: {why}"),
                        true,
                    ));
                }
                Event::Trouble(why) => out.push(Notice::Toast(why, true)),
                Event::Preset(why) => {
                    self.preset_on = None;
                    self.tell_enhancements();
                    self.changed();
                    let why: String = why.chars().take(160).collect();
                    out.push(Notice::Toast(
                        format!("That preset can't be used: {why}"),
                        true,
                    ));
                }
                Event::ShaderFailed => {
                    self.own_on.clear();
                    self.tell_own();
                    out.push(Notice::Toast(
                        "The mpv shaders are off: one of them doesn't work here".into(),
                        true,
                    ));
                }
            }
        }
        self.settle_sphere();
        // (Whether Dolby Vision's colours can be converted may still be
        // looked into.)
        if self.caps_known || !self.player.own_colours() {
            self.player.go_on();
        }
        self.settle_3d();
        // (Another video, or its size is known by now.)
        let tried = self.script_number;
        self.try_script();
        if tried != self.script_number {
            self.tell_enhancements();
        }
        #[cfg(not(target_os = "android"))]
        if self.settings.enhancements.scripted.is_some() {
            if let Some(why) = crate::mpv::script_trouble() {
                out.push(self.script_failed(&why));
            }
        }
        self.ask_fields();
        self.ask_bars();
        if !self.told_colours
            && self.caps_known
            && !cfg!(target_os = "android")
            && self.player.own_colours()
            && !self.player.converts()
        {
            self.told_colours = true;
            out.push(Notice::Toast(
                "This Dolby Vision has colours of its own: without a graphics card with Vulkan they are wrong".into(),
                true,
            ));
        }
        while let Ok(n) = self.news_rx.try_recv() {
            match n {
                JobNews::Caps(caps, gpu) => {
                    self.caps = caps;
                    self.gpu = gpu;
                    self.caps_known = true;
                    self.player.set_caps(caps);
                    self.tell_enhancements();
                    self.player.go_on();
                }
                JobNews::Script(n, r) if n == self.script_number && self.script_on.is_some() => {
                    match r {
                        Ok(s) => {
                            self.settings.enhancements.scripted = Some(s);
                            self.tell_enhancements();
                        }
                        Err(why) => out.push(self.script_failed(&why)),
                    }
                }
                JobNews::Script(..) => {}
                JobNews::Interlaced(n) if n == self.opened => self.player.saw_interlaced(),
                JobNews::Interlaced(_) => {}
                JobNews::Bars(n, found) if n == self.opened => {
                    self.bars = Bars::Found(found);
                    self.tell_enhancements();
                }
                JobNews::Bars(..) => {}
                JobNews::Picture(r) => out.push(match r {
                    Ok(p) => Notice::Toast(saved_text(&p), false),
                    Err(e) => Notice::Toast(format!("The picture can't be saved: {e}"), true),
                }),
                JobNews::Speed(drawn, speed) => {
                    self.trying = false;
                    self.caps.esrgan_speed[drawn as usize] = speed;
                    self.player.set_caps(self.caps);
                    self.tell_enhancements();
                }
                JobNews::Address(n, r) if n == self.address.number => {
                    self.address.busy = false;
                    match r {
                        Ok(m) => {
                            self.address.media = Some(m);
                        }
                        Err(e) => self.address.error = e,
                    }
                }
                JobNews::Address(..) => {}
                JobNews::Subtitle(id, s, r) => {
                    // (Not for a video opened since.)
                    if self.current.as_ref().is_some_and(|c| c.id == id) {
                        match r {
                            Ok(p) => {
                                let p = p.to_string_lossy();
                                self.player.add_subtitle(&p, &s.label, &s.lang);
                            }
                            Err(e) => out.push(Notice::Toast(
                                format!("{} can't be shown: {e}", s.label),
                                true,
                            )),
                        }
                    }
                }
                JobNews::Estimate(n, text, last) if n == self.estimate.number => {
                    self.estimate.text = text;
                    self.estimate.busy = !last;
                }
                JobNews::Estimate(..) => {}
                JobNews::Progress(id, f, text) => {
                    if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
                        (j.fraction, j.text) = (f, text);
                    }
                }
                JobNews::Done(id, r) => {
                    if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
                        match r {
                            Ok((file, note)) => {
                                j.text = note.unwrap_or_else(|| {
                                    let dir = file.parent().and_then(Path::file_name);
                                    format!(
                                        "Saved in {}",
                                        dir.unwrap_or_default().to_string_lossy()
                                    )
                                });
                                j.file = Some(file);
                                j.state = JobState::Done;
                                j.fraction = 1.0;
                            }
                            Err(e) => {
                                j.text = e;
                                j.state = JobState::Failed;
                            }
                        }
                    }
                }
            }
        }
        out
    }

    fn loaded(&mut self) {
        if self.settings.subtitle_language == lang::NONE || self.pick_subtitle_language() {
            return;
        }
        // The subtitles beside the file, unless it brings its own.
        let beside = self
            .current
            .as_ref()
            .and_then(|c| c.path.as_deref())
            .and_then(|p| subs::find(p).into_iter().next());
        if let Some(f) = beside {
            if self.subtitle().is_none() {
                self.add_subtitle_file(&f);
            }
        }
    }

    /// What the HDR settings do to this video.
    pub fn hdr_note(&self) -> String {
        match self.hdr() {
            Some(kind) => format!("This video is {kind}: fitted to your screen as chosen here."),
            None => "These change HDR videos; this one isn't HDR.".into(),
        }
    }

    /// What kind of HDR the video is, if it is.
    pub(crate) fn hdr(&self) -> Option<String> {
        let s = self.player.state();
        if let Some(p) = s.video().and_then(|t| t.dolby_vision) {
            return Some(format!("Dolby Vision {p}"));
        }
        match s.gamma.as_str() {
            "pq" if s.bright_scenes => Some("HDR10+".into()),
            "pq" => Some("HDR10".into()),
            "hlg" => Some("HDR (HLG)".into()),
            _ => None,
        }
    }

    /// "1920×1080 · 23.976 fps · HDR10 · H.265 · VAAPI", or the sound's
    /// codec.
    pub fn info(&self) -> String {
        let s = self.player.state();
        let mut parts = Vec::new();
        if s.has_video() && s.shape.height > 0 {
            let e = &self.settings.enhancements;
            let size = format!("{}×{}", s.shape.width, s.shape.height);
            let upscales = e.redrawn(&self.shape(), self.caps).is_some() && !self.untried();
            parts.push(if upscales {
                format!("{size} {}", e.upscaler.label())
            } else {
                size
            });
            if s.shape.fps > 0.0 {
                let shape = self.shape();
                let fps = fps_label(shape.fps);
                parts.push(if e.moves(&self.shape(), self.caps) {
                    let to = fps_label(shape.fps * e.factor as f64);
                    format!("{fps}→{to} fps {}", e.interpolation.short())
                } else {
                    format!("{fps} fps")
                });
            }
            if e.runs_script(&e.deinterlaced(&s.shape)) {
                parts.push("VapourSynth".into());
            }
            if self.deinterlacing() {
                parts.push("deinterlaced".into());
            }
            parts.extend(self.hdr());
            parts.push(s.video_codec.clone());
            if !matches!(s.hwdec.as_str(), "" | "no") {
                parts.push(s.hwdec.trim_end_matches("-copy").to_uppercase());
            }
        } else if !s.audio_codec.is_empty() {
            parts.push(s.audio_codec.to_uppercase());
        }
        parts.retain(|p| !p.is_empty());
        parts.join(" · ")
    }

    /// Where the upscaling and the motion are worked out at the moment:
    /// "Upscaling on the GPU · motion on the CPU"; "" for neither.
    pub fn worked_out(&self) -> String {
        match self.works() {
            (None, None) => String::new(),
            (Some(u), None) => format!("Upscaling on the {u}"),
            (None, Some(m)) => format!("Motion on the {m}"),
            (Some(u), Some(m)) if u == m => format!("Upscaling and motion on the {u}"),
            (Some(u), Some(m)) => format!("Upscaling on the {u} · motion on the {m}"),
        }
    }

    /// Where the upscaling is worked out, and the motion: "GPU" or "CPU", None
    /// where there is none.
    pub(crate) fn works(&self) -> (Option<&'static str>, Option<&'static str>) {
        let s = self.player.state();
        let e = &self.settings.enhancements;
        if !e.enabled || !s.has_video() || s.shape.height == 0 {
            return (None, None);
        }
        let on = |cpu: bool| if cpu { "CPU" } else { "GPU" };
        // (Real-ESRGAN and RIFE both by Vulkan.)
        let vulkan = on(self.gpu.as_deref().is_ok_and(crate::is_cpu));
        let redraws = e.redrawn(&self.shape(), self.caps).is_some() && !self.untried();
        let upscaling = redraws.then_some(vulkan);
        let motion = match e.interpolation {
            i if e.moves(&self.shape(), self.caps) => Some(match i {
                Interpolation::Rife => vulkan,
                Interpolation::Motion if self.caps.motion && crate::motion_draws_on_gpu() => {
                    "CPU and GPU"
                }
                _ => "CPU",
            }),
            _ => None,
        };
        (upscaling, motion)
    }
}

/// The longest side of a picture made of a video.
const PICTURE_MOST: f64 = 8192.0;

fn file_stem(p: &Path) -> String {
    p.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// "Saved in Pictures/Viddy: The Film 1.02.03.png".
fn saved_text(p: &Path) -> String {
    let name = |p: Option<&Path>| {
        let n = p.and_then(Path::file_name).unwrap_or_default();
        n.to_string_lossy().into_owned()
    };
    let dir = p.parent();
    let above = name(dir.and_then(Path::parent));
    format!("Saved in {above}/{}: {}", name(dir), name(Some(p)))
}

/// "About 120 MB (the original: 340 MB)".
fn size_text(s: &estimate::Size) -> String {
    let about = if s.sure { "About" } else { "Roughly" };
    let mut out = format!("{about} {}", time::size(s.bytes));
    if s.original > 0 {
        out += &format!(" (the original: {})", time::size(s.original));
    }
    out
}

/// "25", "23.976".
pub(crate) fn fps_label(v: f64) -> String {
    let t = format!("{v:.3}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The sliders' places along their ways, 0..1.
pub fn slider_at(index: usize, v: f32) -> f32 {
    let (_, _, lo, hi, _) = enhance::SLIDERS[index];
    (v - lo) / (hi - lo)
}
/// How far a notch of the mouse's wheel goes, along the way.
pub fn slider_step(index: usize) -> f32 {
    let (id, _, lo, hi, _) = enhance::SLIDERS[index];
    let step = match id {
        id if id.starts_with("crop") || id.starts_with("eq-") => 1.0,
        _ => 2.0,
    };
    step / (hi - lo)
}
pub fn slider_value(index: usize, at: f32) -> f32 {
    let (_, _, lo, hi, _) = enhance::SLIDERS[index];
    lo + at.clamp(0.0, 1.0) * (hi - lo)
}
