//! Viddy's settings, kept as JSON in the user's config folder (`VIDDY_HOME`,
//! or `set_home`, overrides where).

use crate::enhance::Enhancements;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const VERSION: u32 = 2;

/// Plays everything as loud as its ReplayGain tags say: each track by
/// itself, or whole albums (keeping their quiet tracks quiet).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ReplayGain {
    #[default]
    Off,
    Track,
    Album,
}

impl ReplayGain {
    pub const ALL: [ReplayGain; 3] = [ReplayGain::Off, ReplayGain::Track, ReplayGain::Album];
    pub fn label(self) -> &'static str {
        match self {
            ReplayGain::Off => "Off",
            ReplayGain::Track => "By track",
            ReplayGain::Album => "By album",
        }
    }
    /// As mpv calls it.
    pub fn mpv(self) -> &'static str {
        match self {
            ReplayGain::Off => "no",
            ReplayGain::Track => "track",
            ReplayGain::Album => "album",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Of these settings: what an older Viddy wrote is brought up to date
    /// once (`load`). It wrote none itself.
    #[serde(default)]
    pub version: u32,
    /// Where the file browser starts, and the other folders it offers.
    pub video_dirs: Vec<PathBuf>,
    /// Which of them is home.
    pub home: usize,
    /// List every file, not only what plays.
    pub show_all_files: bool,
    /// A single click opens a file in the browser (else a double-click).
    pub single_click: bool,
    /// The browser comes in when the mouse rests on the left edge.
    pub hover_opens_browser: bool,
    pub browser_width: f32,
    /// 0..1.
    pub volume: f32,
    /// Every start is at full volume, whatever it was before.
    pub full_volume_at_start: bool,
    pub muted: bool,
    pub theme: String,
    pub fullscreen: bool,
    pub window_width: u32,
    pub window_height: u32,
    pub maximized: bool,
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    pub zoom: f32,
    /// Run as a native Wayland window rather than through XWayland.
    pub native_wayland: bool,
    /// Opening a file with Viddy plays it in the window already open.
    pub single_instance: bool,
    /// Go on where a video was left.
    pub resume: bool,
    pub repeat: bool,
    /// Close Viddy when the video ends.
    pub close_at_end: bool,
    /// But only one that was opened from outside Viddy: by a file manager,
    /// another app, the command line.
    pub close_only_outside: bool,
    pub hardware_decoding: bool,
    /// Android: a video plays on (its sound) with another app in front.
    pub play_in_background: bool,
    pub subtitle_size: f32,
    /// As in `lang`: chosen where the video has it ("": the video's own
    /// choice; for the subtitles also `lang::NONE`).
    pub audio_language: String,
    pub subtitle_language: String,
    pub replaygain: ReplayGain,
    /// (Not kept: every session starts with them off.)
    #[serde(skip)]
    pub enhancements: Enhancements,
    pub download_dir: Option<PathBuf>,
    /// Where exports go (none: beside the video).
    pub export_dir: Option<PathBuf>,
    /// (Whether to take Firefox's cookies is not kept on purpose: it is
    /// asked for each address.)
    pub recent_urls: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        let video = directories::UserDirs::new().map(|u| {
            let named = u.video_dir().map(PathBuf::from);
            named
                .or_else(|| Some(u.home_dir().join("Videos")))
                .filter(|d| d.is_dir())
                .unwrap_or_else(|| u.home_dir().into())
        });
        Settings {
            version: VERSION,
            video_dirs: video.into_iter().collect(),
            home: 0,
            show_all_files: false,
            single_click: true,
            hover_opens_browser: true,
            browser_width: 480.0,
            volume: 0.8,
            full_volume_at_start: false,
            muted: false,
            theme: "Azure".into(),
            fullscreen: false,
            window_width: 1280,
            window_height: 800,
            maximized: false,
            window_x: None,
            window_y: None,
            zoom: 1.0,
            native_wayland: false,
            single_instance: true,
            resume: true,
            repeat: false,
            close_at_end: false,
            close_only_outside: false,
            hardware_decoding: true,
            play_in_background: false,
            subtitle_size: 1.0,
            audio_language: String::new(),
            subtitle_language: String::new(),
            replaygain: ReplayGain::Off,
            enhancements: Enhancements::default(),
            download_dir: None,
            export_dir: None,
            recent_urls: Vec::new(),
        }
    }
}

static HOME: OnceLock<PathBuf> = OnceLock::new();

/// Keeps everything below this folder (Android's app folder).
pub fn set_home(dir: &Path) {
    let _ = HOME.set(dir.to_path_buf());
}

fn dir(name: &str, or: fn(&directories::ProjectDirs) -> &Path) -> PathBuf {
    if let Some(h) = HOME
        .get()
        .cloned()
        .or_else(|| std::env::var_os("VIDDY_HOME").map(PathBuf::from))
    {
        return h.join(name);
    }
    directories::ProjectDirs::from("", "", "viddy")
        .map(|d| or(&d).to_path_buf())
        .unwrap_or_else(|| std::env::temp_dir().join("viddy").join(name))
}

pub fn config_dir() -> PathBuf {
    dir("config", |d| d.config_dir())
}
pub fn data_dir() -> PathBuf {
    dir("data", |d| d.data_dir())
}
/// Made if it isn't there.
pub fn cache_dir() -> PathBuf {
    let d = dir("cache", |d| d.cache_dir());
    let _ = std::fs::create_dir_all(&d);
    d
}

impl Settings {
    pub fn path() -> PathBuf {
        config_dir().join("settings.json")
    }

    pub fn load() -> Settings {
        match std::fs::read_to_string(Settings::path()) {
            Ok(t) => Settings::read(&t),
            Err(_) => Settings::read("{}"),
        }
    }

    /// What a settings file says, with what can't be so put right.
    pub(crate) fn read(text: &str) -> Settings {
        let mut s: Settings = serde_json::from_str(text).unwrap_or_else(|e| {
            log::warn!("the settings can't be read ({e}): starting anew");
            Settings::default()
        });
        s.update();
        s.volume = if s.volume.is_finite() {
            s.volume.clamp(0.0, 1.0)
        } else {
            0.8
        };
        s.start_volume();
        s.home = s.home.min(s.video_dirs.len().saturating_sub(1));
        s.window_width = s.window_width.clamp(300, 16_384);
        s.window_height = s.window_height.clamp(200, 16_384);
        s
    }

    fn start_volume(&mut self) {
        if self.full_volume_at_start {
            (self.volume, self.muted) = (1.0, false);
        }
    }

    fn update(&mut self) {
        // Iris was the theme one had without choosing any.
        if self.version < 1 && self.theme == "Iris" {
            self.theme = "Azure".into();
        }
        // It was the folder of the last export, which nobody had set.
        if self.version < 2 {
            self.export_dir = None;
        }
        self.version = VERSION;
    }

    pub fn save(&self) -> std::io::Result<()> {
        write_whole(&Settings::path(), &serde_json::to_vec_pretty(self)?)
    }

    /// Where the file browser starts (perhaps on a network share).
    pub fn home_dir(&self) -> PathBuf {
        self.video_dirs
            .get(self.home)
            // (A share is not asked whether it is there: that wakes it.)
            .filter(|d| crate::smb::is_remote(d) || d.is_dir())
            .cloned()
            .unwrap_or_else(|| self.local_dir())
    }

    /// A folder of this device: the home folder, else another video folder,
    /// else the user's own.
    pub fn local_dir(&self) -> PathBuf {
        let home = self.video_dirs.get(self.home).into_iter();
        home.chain(&self.video_dirs)
            .find(|d| !crate::smb::is_remote(d) && d.is_dir())
            .cloned()
            .or_else(|| directories::UserDirs::new().map(|u| u.home_dir().into()))
            .unwrap_or_else(|| "/".into())
    }

    /// Where downloads go when nothing else was chosen.
    pub fn save_dir(&self, chosen: &Option<PathBuf>) -> PathBuf {
        chosen
            .clone()
            .filter(|d| d.is_dir())
            .unwrap_or_else(|| self.local_dir())
    }

    pub fn remember_url(&mut self, url: &str) {
        self.recent_urls.retain(|u| u != url);
        self.recent_urls.insert(0, url.to_string());
        self.recent_urls.truncate(12);
    }
}

/// Written beside and moved into place, so a crash leaves the old one.
fn write_whole(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

/// Where each video was left: the last few hundred, newest first.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Resume(Vec<(String, f64)>);

impl Resume {
    fn path() -> PathBuf {
        data_dir().join("resume.json")
    }
    pub fn load() -> Resume {
        std::fs::read_to_string(Resume::path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) -> std::io::Result<()> {
        write_whole(&Resume::path(), &serde_json::to_vec(self)?)
    }
    /// Notes the place, or forgets it near either end.
    pub fn note(&mut self, id: &str, at: f64, duration: f64) {
        self.0.retain(|(i, _)| i != id);
        if duration > 120.0 && at > 20.0 && at < duration * 0.96 {
            self.0.insert(0, (id.to_string(), at));
            self.0.truncate(400);
        }
    }
    pub fn at(&self, id: &str) -> Option<f64> {
        self.0.iter().find(|(i, _)| i == id).map(|(_, t)| *t)
    }
}

/// "1.25×".
pub fn speed_label(v: f64) -> String {
    let s = format!("{v:.2}");
    format!("{}×", s.trim_end_matches('0').trim_end_matches('.'))
}

/// "+2", "−3", "±0".
pub fn pitch_label(v: i32) -> String {
    match v {
        0 => "±0".into(),
        v if v > 0 => format!("+{v}"),
        v => format!("−{}", -v),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_and_broken_settings_load() {
        let s: Settings = serde_json::from_str(r#"{"volume":0.5,"gone":1}"#).unwrap();
        assert_eq!(s.volume, 0.5);
        assert_eq!(s.theme, "Azure");
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn sessions_start_without_enhancements() {
        let mut s = Settings::default();
        s.enhancements.noise = 40.0;
        s.replaygain = ReplayGain::Track;
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.enhancements, Enhancements::default());
        assert_eq!(back.replaygain, ReplayGain::Track);
        // What an older Viddy wrote is passed over as well.
        let old = r#"{"enhancements":{"grain":40.0,"interpolation":"Blend"}}"#;
        let s: Settings = serde_json::from_str(old).unwrap();
        assert_eq!(s.enhancements, Enhancements::default());
        assert_eq!(s.replaygain, ReplayGain::Off);
    }

    #[test]
    fn the_old_default_theme_goes_once() {
        let read = |t: &str| -> String {
            let mut s: Settings = serde_json::from_str(t).unwrap();
            s.update();
            assert_eq!(s.version, VERSION);
            s.theme
        };
        assert_eq!(read(r#"{"theme":"Iris"}"#), "Azure");
        assert_eq!(read(r#"{"theme":"Moss"}"#), "Moss");
        // Chosen since.
        assert_eq!(read(r#"{"theme":"Iris","version":1}"#), "Iris");
    }

    #[test]
    fn starts_at_full_volume_if_told_to() {
        let mut s = Settings {
            volume: 0.3,
            muted: true,
            ..Settings::default()
        };
        s.start_volume();
        assert_eq!((s.volume, s.muted), (0.3, true));
        s.full_volume_at_start = true;
        s.start_volume();
        assert_eq!((s.volume, s.muted), (1.0, false));
    }

    #[test]
    fn an_export_folder_is_one_that_was_set() {
        let read = |t: &str| {
            let mut s: Settings = serde_json::from_str(t).unwrap();
            s.update();
            s.export_dir
        };
        assert_eq!(read(r#"{"export_dir":"/v","version":1}"#), None);
        assert_eq!(
            read(r#"{"export_dir":"/v","version":2}"#),
            Some("/v".into())
        );
    }

    #[test]
    fn resumes_only_in_the_middle() {
        let mut r = Resume::default();
        r.note("a", 300.0, 1000.0);
        assert_eq!(r.at("a"), Some(300.0));
        r.note("a", 990.0, 1000.0);
        assert_eq!(r.at("a"), None);
        r.note("clip", 30.0, 60.0);
        assert_eq!(r.at("clip"), None);
    }

    #[test]
    fn labels() {
        assert_eq!(speed_label(1.0), "1×");
        assert_eq!(speed_label(1.25), "1.25×");
        assert_eq!(speed_label(0.5), "0.5×");
        assert_eq!(pitch_label(-3), "−3");
    }
}
