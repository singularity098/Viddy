//! The video enhancements: what they are, and how each is done, both while
//! playing (mpv properties, GPU shaders and filters) and in an export (FFmpeg
//! filters), so that an export looks like what was on screen.
//!
//! Standard effects are cheap. The AI ones are not: upscaling with a neural
//! network runs as GPU shaders at the screen's size, or, for the larger
//! Real-ESRGAN, as an FFmpeg filter (`native/esrgan`), as RIFE's motion
//! interpolation does (`native/rife`).

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Upscaler {
    #[default]
    Off,
    /// AMD FidelityFX Super Resolution 1: not a network, very light.
    Fsr1,
    /// ArtCNN, small and large: networks for film and drawn video alike.
    ArtCnn,
    ArtCnnHq,
    /// Real-ESRGAN's compact networks, for drawn video and for film: they
    /// restore the picture too, and need a graphics card with Vulkan.
    EsrganDrawn,
    EsrganFilm,
    /// FSRCNNX: a network for film and TV.
    Fsrcnnx,
    /// Anime4K: a network for drawn video.
    Anime4k,
}

impl Upscaler {
    pub const ALL: [Upscaler; 8] = [
        Upscaler::Off,
        Upscaler::Fsr1,
        Upscaler::Anime4k,
        Upscaler::Fsrcnnx,
        Upscaler::ArtCnn,
        Upscaler::ArtCnnHq,
        Upscaler::EsrganDrawn,
        Upscaler::EsrganFilm,
    ];
    /// As they are chosen from: versions of the same one together, and what
    /// asks the least of the GPU first.
    pub const FAMILIES: [&'static [Upscaler]; 6] = [
        &[Upscaler::Off],
        &[Upscaler::Fsr1],
        &[Upscaler::Anime4k],
        &[Upscaler::Fsrcnnx],
        &[Upscaler::ArtCnn, Upscaler::ArtCnnHq],
        &[Upscaler::EsrganDrawn, Upscaler::EsrganFilm],
    ];
    /// Which of the `FAMILIES` it is in, and which version there.
    pub fn place(self) -> (usize, usize) {
        Self::FAMILIES
            .iter()
            .enumerate()
            .find_map(|(f, all)| Some((f, all.iter().position(|u| *u == self)?)))
            .unwrap_or_default()
    }
    /// A family chosen: its usual version, unless one of it is on already.
    pub fn pick(self, family: usize) -> Upscaler {
        match Self::FAMILIES.get(family) {
            Some(all) if !all.contains(&self) => match all[0] {
                // (Most videos are filmed.)
                Upscaler::EsrganDrawn => Upscaler::EsrganFilm,
                u => u,
            },
            _ => self,
        }
    }
    /// Another version of the same.
    pub fn pick_version(self, version: usize) -> Upscaler {
        let all = Self::FAMILIES[self.place().0];
        *all.get(version).unwrap_or(&self)
    }
    /// What all its versions are called.
    pub fn family(self) -> &'static str {
        match self {
            Upscaler::ArtCnnHq => "ArtCNN",
            Upscaler::EsrganFilm | Upscaler::EsrganDrawn => "Real-ESRGAN",
            u => u.label(),
        }
    }
    /// Its name among them.
    pub fn version(self) -> &'static str {
        match self {
            Upscaler::ArtCnn => "Standard",
            Upscaler::ArtCnnHq => "HQ",
            Upscaler::EsrganFilm => "Film",
            Upscaler::EsrganDrawn => "Drawn",
            _ => "",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Upscaler::Off => "Off",
            Upscaler::Fsr1 => "AMD FSR 1",
            Upscaler::ArtCnn => "ArtCNN",
            Upscaler::ArtCnnHq => "ArtCNN HQ",
            Upscaler::EsrganFilm => "Real-ESRGAN (film)",
            Upscaler::EsrganDrawn => "Real-ESRGAN (drawn)",
            Upscaler::Fsrcnnx => "FSRCNNX",
            Upscaler::Anime4k => "Anime4K",
        }
    }
    /// Beside the video's size, where there is little room.
    pub fn short(self) -> &'static str {
        match self {
            Upscaler::Fsr1 => "FSR",
            u => u.label(),
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            Upscaler::Off => "The player's own scaling.",
            Upscaler::Fsr1 => {
                "Edge-aware upscaling and sharpening. The lightest: runs on anything."
            }
            Upscaler::ArtCnn => "A neural network for film and animation alike, then sharpening.",
            Upscaler::ArtCnnHq => "The larger network: finer lines, for a fast GPU.",
            Upscaler::EsrganFilm => "Redraws film and TV, and cleans it up. For a strong GPU.",
            Upscaler::EsrganDrawn => {
                "Redraws anime and cartoons, and cleans them up. Half the work."
            }
            Upscaler::Fsrcnnx => "A neural network trained on photographs: film and TV.",
            Upscaler::Anime4k => "A neural network for anime and other drawn video.",
        }
    }
    /// It is made of compute shaders.
    pub fn computes(self) -> bool {
        matches!(self, Upscaler::ArtCnn | Upscaler::ArtCnnHq)
    }
    /// Its shader works where the video is shown this much larger than it is.
    pub fn works_from(self) -> f64 {
        match self {
            Upscaler::Anime4k | Upscaler::Fsrcnnx => 1.2,
            _ => 1.05,
        }
    }
    /// It is an FFmpeg filter, not a shader.
    pub fn filters(self) -> bool {
        matches!(self, Upscaler::EsrganFilm | Upscaler::EsrganDrawn)
    }
    fn shader(self) -> Option<&'static str> {
        match self {
            Upscaler::Off | Upscaler::EsrganFilm | Upscaler::EsrganDrawn => None,
            Upscaler::Fsr1 => Some(include_str!("../shaders/fsr1.glsl")),
            Upscaler::ArtCnn => Some(include_str!("../shaders/ArtCNN_C4F16.glsl")),
            Upscaler::ArtCnnHq => Some(include_str!("../shaders/ArtCNN_C4F32.glsl")),
            Upscaler::Fsrcnnx => Some(include_str!("../shaders/FSRCNNX_x2_8-0-4-1.glsl")),
            Upscaler::Anime4k => Some(include_str!("../shaders/Anime4K_Upscale_CNN_x2_M.glsl")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Interpolation {
    #[default]
    Off,
    /// Neighbouring frames blended, in step with the display.
    Blend,
    /// MVTools' motion estimation, on the processor, with the pictures drawn by
    /// the graphics chip where there is a quick one (or FFmpeg's, far slower,
    /// where its filter is not).
    Motion,
    /// RIFE, a neural network, on the GPU.
    Rife,
}

impl Interpolation {
    /// What asks the least of the computer first.
    pub const ALL: [Interpolation; 4] = [
        Interpolation::Off,
        Interpolation::Blend,
        Interpolation::Motion,
        Interpolation::Rife,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Interpolation::Off => "Off",
            Interpolation::Blend => "Blend",
            Interpolation::Motion => "Motion (CPU)",
            Interpolation::Rife => "RIFE (AI)",
        }
    }
    /// Beside the frame rate, where there is little room.
    pub fn short(self) -> &'static str {
        match self {
            Interpolation::Off => "",
            Interpolation::Blend => "blended",
            Interpolation::Motion => "Motion",
            Interpolation::Rife => "RIFE",
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            Interpolation::Off => "The video's own frame rate.",
            Interpolation::Blend => {
                "Blends neighbouring frames to the screen's rate. Light, a little soft."
            }
            Interpolation::Motion => {
                "Follows the motion on the processor; a graphics chip only helps to draw. Much lighter than RIFE, a little less fine."
            }
            Interpolation::Rife => "A neural network draws the frames in between, on the GPU.",
        }
    }
}

/// Older video made for television holds two moments in each picture, on every
/// other line: shown as it is, whatever moves has combs at its edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Deinterlace {
    /// Where the video says that it is like that.
    #[default]
    Auto,
    /// Always: some don't say it.
    On,
    Off,
}

impl Deinterlace {
    pub const ALL: [Deinterlace; 3] = [Deinterlace::Auto, Deinterlace::On, Deinterlace::Off];
    pub fn label(self) -> &'static str {
        match self {
            Deinterlace::Auto => "Auto",
            Deinterlace::On => "On",
            Deinterlace::Off => "Off",
        }
    }
    /// The one after it: Auto, On, Off, and around again.
    pub fn next(self) -> Deinterlace {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }
}

/// What this device can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Caps {
    /// The player can run FFmpeg filters.
    pub filters: bool,
    /// The motion filter (MVTools) is there; without it FFmpeg's own does that.
    pub motion: bool,
    /// The RIFE filter is there, with a GPU for it.
    pub rife: bool,
    /// The Real-ESRGAN filter is there, with a GPU for it.
    pub esrgan: bool,
    /// How many thousand pixels of a video a second its networks redraw here,
    /// the one for film and the one for drawn video; 0 before it was tried.
    pub esrgan_speed: [u32; 2],
    /// Compute shaders can draw (OpenGL ES, which phones have, can't).
    pub compute: bool,
    /// Filters can make usual colours of Dolby Vision's own (on the GPU).
    pub dolby_vision: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Enhancements {
    /// Off, everything below is kept but not applied (to compare). Not so the
    /// deinterlacing, which mends the picture.
    pub enabled: bool,
    /// (Not kept: every start is with Auto.)
    #[serde(skip)]
    pub deinterlace: Deinterlace,
    /// 0..100.
    pub noise: f32,
    pub sharpen: f32,
    pub deband: f32,
    pub denoise: f32,
    /// -100..100.
    pub hue: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub gamma: f32,
    /// Percent cut off each side, 0..45.
    pub crop_left: f32,
    pub crop_right: f32,
    pub crop_top: f32,
    pub crop_bottom: f32,

    pub upscaler: Upscaler,
    /// Real-ESRGAN gets the video this tall at most, and makes it twice that
    /// (0: as tall as the GPU can keep up with).
    pub upscale_height: u32,
    pub interpolation: Interpolation,
    /// Frames for each one of the video: 2..4.
    pub factor: u32,
    /// RIFE looks for motion at full size, not at half: slower.
    pub rife_full: bool,
    /// The video is made this tall at most before interpolating (0: as it is).
    pub interpolation_height: u32,
}

impl Default for Enhancements {
    fn default() -> Self {
        Enhancements {
            enabled: true,
            deinterlace: Deinterlace::Auto,
            noise: 0.0,
            sharpen: 0.0,
            deband: 0.0,
            denoise: 0.0,
            hue: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            gamma: 0.0,
            crop_left: 0.0,
            crop_right: 0.0,
            crop_top: 0.0,
            crop_bottom: 0.0,
            upscaler: Upscaler::Off,
            upscale_height: 0,
            interpolation: Interpolation::Off,
            factor: 2,
            rife_full: false,
            interpolation_height: 1080,
        }
    }
}

/// The sliders of the effects tab: id, name, least, most. What asks the least
/// of the computer comes first: the colours and the crop next to nothing. Noise
/// removal is last: it works on the processor, on frames copied to memory.
pub const SLIDERS: &[(&str, &str, f32, f32)] = &[
    ("brightness", "Brightness", -100.0, 100.0),
    ("contrast", "Contrast", -100.0, 100.0),
    ("saturation", "Saturation", -100.0, 100.0),
    ("gamma", "Gamma", -100.0, 100.0),
    ("hue", "Hue", -100.0, 100.0),
    ("crop-left", "Crop left", 0.0, 45.0),
    ("crop-right", "Crop right", 0.0, 45.0),
    ("crop-top", "Crop top", 0.0, 45.0),
    ("crop-bottom", "Crop bottom", 0.0, 45.0),
    ("noise", "Noise", 0.0, 100.0),
    ("sharpen", "Sharpening", 0.0, 100.0),
    ("deband", "Banding removal", 0.0, 100.0),
    ("denoise", "Noise removal", 0.0, 100.0),
];

/// The playing video, as far as the enhancements depend on it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct VideoShape {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    /// Each picture is two moments', on every other line.
    pub interlaced: bool,
}

/// A shader to give the player: a name for its file, and what goes in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Shader {
    pub name: String,
    pub code: String,
}

/// How the player gets the enhancements.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Playback {
    /// mpv properties to set.
    pub props: Vec<(&'static str, String)>,
    pub shaders: Vec<Shader>,
    /// mpv's `vf` ("" for none).
    pub vf: String,
}

impl Enhancements {
    pub fn get(&self, id: &str) -> f32 {
        match id {
            "noise" => self.noise,
            "sharpen" => self.sharpen,
            "deband" => self.deband,
            "denoise" => self.denoise,
            "hue" => self.hue,
            "brightness" => self.brightness,
            "contrast" => self.contrast,
            "saturation" => self.saturation,
            "gamma" => self.gamma,
            "crop-left" => self.crop_left,
            "crop-right" => self.crop_right,
            "crop-top" => self.crop_top,
            "crop-bottom" => self.crop_bottom,
            _ => 0.0,
        }
    }

    pub fn set(&mut self, id: &str, v: f32) {
        let Some(&(_, _, lo, hi)) = SLIDERS.iter().find(|s| s.0 == id) else {
            return;
        };
        let v = if v.is_finite() { v.clamp(lo, hi) } else { lo }.round();
        *match id {
            "noise" => &mut self.noise,
            "sharpen" => &mut self.sharpen,
            "deband" => &mut self.deband,
            "denoise" => &mut self.denoise,
            "hue" => &mut self.hue,
            "brightness" => &mut self.brightness,
            "contrast" => &mut self.contrast,
            "saturation" => &mut self.saturation,
            "gamma" => &mut self.gamma,
            "crop-left" => &mut self.crop_left,
            "crop-right" => &mut self.crop_right,
            "crop-top" => &mut self.crop_top,
            _ => &mut self.crop_bottom,
        } = v;
    }

    /// A slider back where it starts.
    pub fn reset(&mut self, id: &str) {
        self.set(id, Enhancements::default().get(id));
    }

    pub fn reset_effects(&mut self) {
        for s in SLIDERS {
            self.reset(s.0);
        }
    }

    /// Any of the standard effects is on.
    pub fn effects_on(&self) -> bool {
        SLIDERS.iter().any(|s| self.get(s.0) != 0.0)
    }

    pub fn ai_on(&self) -> bool {
        self.upscaler != Upscaler::Off || self.interpolation != Interpolation::Off
    }

    /// Anything changes the picture.
    pub fn active(&self) -> bool {
        self.enabled && (self.effects_on() || self.ai_on())
    }

    /// What is on, in words: "Noise 40 · RIFE (AI) 2×"; "" for nothing.
    pub fn summary(&self) -> String {
        if !self.enabled {
            return String::new();
        }
        let mut out: Vec<String> = SLIDERS
            .iter()
            .filter(|s| self.get(s.0) != 0.0)
            .map(|s| format!("{} {}", s.1, value_label(s.0, self.get(s.0))))
            .collect();
        if self.upscaler != Upscaler::Off {
            out.push(format!("{} upscaling", self.upscaler.label()));
        }
        if self.interpolation != Interpolation::Off {
            out.push(format!("{} {}×", self.interpolation.label(), self.factor));
        }
        out.join(" · ")
    }

    /// Whether this video is deinterlaced.
    pub fn deinterlaces(&self, v: &VideoShape) -> bool {
        match self.deinterlace {
            Deinterlace::Auto => v.interlaced,
            Deinterlace::On => true,
            Deinterlace::Off => false,
        }
    }

    /// The video as all that follows gets it: of each picture's two moments
    /// there is a picture then. (Some files give the rate of those already.)
    pub fn deinterlaced(&self, v: &VideoShape) -> VideoShape {
        let twice = self.deinterlaces(v) && !(v.interlaced && v.fps > 40.0);
        VideoShape {
            fps: if twice { v.fps * 2.0 } else { v.fps },
            interlaced: v.interlaced && !self.deinterlaces(v),
            ..*v
        }
    }

    /// The filter that does it. Pictures that are whole already stay so,
    /// unless it was turned on by hand.
    fn deinterlace_filter(&self, v: &VideoShape) -> Option<String> {
        let which = if self.deinterlace == Deinterlace::On {
            "all"
        } else {
            "interlaced"
        };
        self.deinterlaces(v)
            .then(|| format!("bwdif=mode=send_field:parity=auto:deint={which}"))
    }

    /// FFmpeg's hqdn3d: it smooths what flickers from one picture to the next,
    /// and within each, and leaves edges and what moves. At 25 it is as strong
    /// as FFmpeg has it usually.
    fn denoise_filter(&self) -> Option<String> {
        let s = self.denoise * 0.16;
        (s > 0.0).then(|| {
            format!(
                "hqdn3d={s:.2}:{:.2}:{:.2}:{:.2}",
                s * 0.75,
                s * 1.5,
                s * 1.125
            )
        })
    }

    fn cropped(&self) -> bool {
        self.crop_left + self.crop_right + self.crop_top + self.crop_bottom > 0.0
    }

    /// The part of a `w`×`h` picture that is kept: width, height, x, y (all
    /// even, as video needs).
    pub fn crop_rect(&self, w: u32, h: u32) -> (u32, u32, u32, u32) {
        let even = |v: f32| (v.round() as u32) & !1;
        let part = |of: u32, percent: f32| of as f32 * percent.clamp(0.0, 45.0) / 100.0;
        let (x, y) = (even(part(w, self.crop_left)), even(part(h, self.crop_top)));
        let cw = even(w as f32 - x as f32 - part(w, self.crop_right)).max(2);
        let ch = even(h as f32 - y as f32 - part(h, self.crop_bottom)).max(2);
        (cw.min(w - x), ch.min(h - y), x, y)
    }

    fn shaders(&self) -> Vec<Shader> {
        let mut out = Vec::new();
        let fill = |code: &str, amount: f32| code.replace("float(AMOUNT)", &format!("{amount:.5}"));
        if let Some(code) = self.upscaler.shader() {
            out.push(Shader {
                name: format!("up-{:?}.glsl", self.upscaler),
                code: code.to_string(),
            });
        }
        if self.upscaler.computes() {
            out.push(Shader {
                name: "crisp.glsl".into(),
                code: include_str!("../shaders/crisp.glsl").into(),
            });
        }
        if self.sharpen > 0.0 {
            out.push(Shader {
                name: format!("sharpen-{:.0}.glsl", self.sharpen),
                code: fill(include_str!("../shaders/sharpen.glsl"), self.sharpen * 0.03),
            });
        }
        if self.noise > 0.0 {
            out.push(Shader {
                name: format!("noise-{:.0}.glsl", self.noise),
                code: fill(include_str!("../shaders/noise.glsl"), self.noise_strays()),
            });
        }
        out
    }

    /// How far the noise strays (its standard deviation), of black to white.
    fn noise_strays(&self) -> f32 {
        0.12 * self.noise / 100.0
    }

    /// How tall Real-ESRGAN gets a video that is `height` at most: as chosen,
    /// or as the GPU keeps up with, if that can gain anything.
    fn upscale_limit(&self, v: &VideoShape, caps: Caps) -> u32 {
        if self.upscale_height > 0 {
            return self.upscale_height;
        }
        let speed = caps.esrgan_speed[(self.upscaler == Upscaler::EsrganDrawn) as usize];
        if speed == 0 {
            return UPSCALE_UNTRIED;
        }
        // (RIFE needs the same GPU, and so does everything else on the screen.)
        let rife = caps.rife && self.interpolation == Interpolation::Rife;
        let speed = speed as f64 * 1000.0 * if rife { 0.4 } else { 0.7 };
        let fps = if v.fps > 0.0 { v.fps } else { 30.0 };
        let sizes = UPSCALE_HEIGHTS.iter().copied().filter(|h| *h > 0);
        let mut gains = sizes.filter(|h| h * 2 >= v.height);
        let least = gains.clone().next_back();
        gains
            .find(|h| {
                let h = v.height.min(*h) as f64;
                h * h * v.width as f64 / v.height as f64 * fps <= speed
            })
            .or(least)
            .unwrap_or(UPSCALE_UNTRIED)
    }

    /// The GPU is too slow for the size chosen, or for any that is of use.
    /// None: that is not known.
    pub fn upscale_keeps_up(&self, v: &VideoShape, caps: Caps) -> Option<bool> {
        let speed = caps.esrgan_speed[(self.upscaler == Upscaler::EsrganDrawn) as usize];
        let (w, h) = self.redrawn(v, caps)?;
        (speed > 0 && v.fps > 0.0)
            .then_some((w / 2) as f64 * (h / 2) as f64 * v.fps <= speed as f64 * 1000.0)
    }

    /// The size Real-ESRGAN makes of a video (as it is once `deinterlaced`),
    /// if it is on and that is not smaller than the video is.
    pub fn redrawn(&self, v: &VideoShape, caps: Caps) -> Option<(u32, u32)> {
        if !self.enabled || !self.upscaler.filters() || !caps.esrgan {
            return None;
        }
        if v.width < 8 || v.height < 8 {
            return None;
        }
        let h = v.height.min(self.upscale_limit(v, caps).max(8));
        if h * 2 < v.height {
            return None;
        }
        let w = (v.width as f64 * h as f64 / v.height as f64).round() as u32;
        Some((w * 2, h * 2))
    }

    /// The filters that do that. Its filter gives a picture as large as it
    /// takes, so it is handed the small one in a corner of one that large. And
    /// it gives each `UPSCALE_DELAY` pictures later, to have several under way:
    /// so the last is repeated that often, each gets the time of the one it was
    /// made from, and the first, which are nothing yet, are left out.
    fn upscale_filters(&self, v: &VideoShape, caps: Caps) -> Vec<String> {
        let Some((w, h)) = self.redrawn(v, caps) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if (w / 2, h / 2) != (v.width, v.height) {
            out.push(format!("scale={}:{}:flags=bicubic", w / 2, h / 2));
        }
        out.push("format=rgba".into());
        const D: usize = UPSCALE_DELAY;
        out.push(format!("tpad=stop={D}:stop_mode=clone"));
        out.push(format!("pad={w}:{h}:0:0"));
        out.push(format!(
            "frei0r=filter_name=viddy_esrgan:filter_params={}",
            if self.upscaler == Upscaler::EsrganDrawn {
                "y"
            } else {
                "n"
            }
        ));
        // (Its registers 1 to D + 1 hold the last times, the newest first.)
        let times: String = (1..=D)
            .rev()
            .map(|i| format!("st({},ld({i}));", i + 1))
            .collect();
        out.push(format!("setpts='{times}st(1,PTS);ld({})'", D + 1));
        out.push(format!("select='gte(n,{D})'"));
        out
    }

    /// Frames are being made in between while this video (as it is once
    /// `deinterlaced`) plays.
    pub fn moves(&self, v: &VideoShape, caps: Caps) -> bool {
        self.enabled && caps.filters && !self.interpolation_filters(v, caps).is_empty()
    }

    /// The filters that make the frames in between; none when the frame rate
    /// is not known, or already high.
    fn interpolation_filters(&self, v: &VideoShape, caps: Caps) -> Vec<String> {
        let n = self.factor.clamp(2, 4);
        let kind = match self.interpolation {
            Interpolation::Rife if !caps.rife => return Vec::new(),
            k => k,
        };
        if !(1.0..=125.0).contains(&v.fps)
            || matches!(kind, Interpolation::Off | Interpolation::Blend)
        {
            return Vec::new();
        }
        let mut out = Vec::new();
        let limit = self.interpolation_height;
        if limit > 0 && v.height > limit {
            out.push(format!("scale=-2:{limit}:flags=bicubic"));
        }
        let fps = v.fps * n as f64;
        if kind == Interpolation::Rife {
            out.push(format!("fps={fps:.6}"));
            out.push(format!(
                "frei0r=filter_name=viddy_rife:filter_params={n}|{}",
                if self.rife_full { "n" } else { "y" }
            ));
            out.push(format!("setpts=PTS-{}/({fps:.6}*TB)", n - 1));
        } else if caps.motion {
            // It gives each picture `d` later, to have several under way: so the
            // last is repeated that often, and the first, which are nothing yet,
            // are left out.
            let d = MOTION_DELAY * n;
            out.push(format!("fps={fps:.6}"));
            out.push(format!("tpad=stop={d}:stop_mode=clone"));
            out.push(format!(
                "frei0r=filter_name=libviddy_motion:filter_params={n}|{d}"
            ));
            out.push(format!("setpts=PTS-{}/({fps:.6}*TB)", n - 1 + d));
            out.push(format!("select='gte(n,{d})'"));
        } else {
            out.push(format!(
                "minterpolate=fps={fps:.6}:mi_mode=mci:mc_mode=obmc:me_mode=bidir:me=epzs:mb_size=16"
            ));
        }
        out
    }

    pub fn playback(&self, video: &VideoShape, caps: Caps) -> Playback {
        let off = Enhancements {
            deinterlace: self.deinterlace,
            ..Enhancements::default()
        };
        let mut e = if self.enabled { *self } else { off };
        if e.upscaler.computes() && !caps.compute {
            // (It would leave a broken picture, or none.)
            e.upscaler = Upscaler::Off;
        }
        // Each line where it belongs, first of all. Then the upscaling: it has
        // fewer frames to do before those in between are made.
        let mut shape = *video;
        let mut vf = Vec::new();
        if caps.filters {
            vf.extend(e.deinterlace_filter(video));
            shape = e.deinterlaced(video);
            vf.extend(e.denoise_filter());
            vf.extend(e.upscale_filters(&shape, caps));
            if let Some((w, h)) = e.redrawn(&shape, caps) {
                (shape.width, shape.height) = (w, h);
            }
            vf.extend(e.interpolation_filters(&shape, caps));
        }
        let moved = caps.filters && !e.interpolation_filters(&shape, caps).is_empty();
        let vf = vf.join(",");
        let blend = e.interpolation == Interpolation::Blend;
        let n = |v: f32| format!("{v:.0}");
        let mut props = vec![
            ("brightness", n(e.brightness)),
            ("contrast", n(e.contrast)),
            ("saturation", n(e.saturation)),
            ("gamma", n(e.gamma)),
            ("hue", n(e.hue)),
            ("deband", if e.deband > 0.0 { "yes" } else { "no" }.into()),
            ("deband-iterations", e.deband_iterations().to_string()),
            ("deband-threshold", n(e.deband_threshold())),
            ("deband-range", "16".into()),
            ("deband-grain", "0".into()),
            // Filters need the frames in memory.
            (
                "hwdec",
                if vf.is_empty() { "auto" } else { "auto-copy" }.into(),
            ),
            (
                "video-sync",
                if blend { "display-resample" } else { "audio" }.into(),
            ),
            ("interpolation", if blend { "yes" } else { "no" }.into()),
            ("tscale", "linear".into()),
        ];
        // The crop is in the pixels of the filtered picture.
        if moved && e.interpolation_height > 0 && shape.height > e.interpolation_height {
            shape.width =
                (shape.width as f64 * e.interpolation_height as f64 / shape.height as f64 / 2.0)
                    .round() as u32
                    * 2;
            shape.height = e.interpolation_height;
        }
        props.push((
            "video-crop",
            if e.cropped() && shape.width > 0 && shape.height > 0 {
                let (w, h, x, y) = e.crop_rect(shape.width, shape.height);
                format!("{w}x{h}+{x}+{y}")
            } else {
                String::new()
            },
        ));
        Playback {
            props,
            shaders: e.shaders(),
            vf: if vf.is_empty() {
                vf
            } else {
                format!("@viddy:lavfi=[{vf}]")
            },
        }
    }

    fn deband_iterations(&self) -> u32 {
        1 + (self.deband / 34.0) as u32
    }
    /// In mpv's units, where 48 is usual.
    fn deband_threshold(&self) -> f32 {
        16.0 + self.deband * 0.9
    }

    /// The same for an export, as FFmpeg filters, to a picture of `size`.
    /// With `gpu`, libplacebo runs the very shaders of the player, from the
    /// file named (write `export_shader` there); without, FFmpeg's filters
    /// come close, but there is no AI upscaling.
    pub fn export_filters(
        &self,
        video: &VideoShape,
        size: (u32, u32),
        caps: Caps,
        gpu: Option<&Path>,
        ten_bit: bool,
    ) -> Vec<String> {
        let mut e = if self.enabled {
            *self
        } else {
            Enhancements {
                deinterlace: self.deinterlace,
                ..Enhancements::default()
            }
        };
        if e.upscale_height == 0 {
            // (There is time.)
            e.upscale_height = UPSCALE_EXPORT;
        }
        let mut out = Vec::from_iter(e.deinterlace_filter(video));
        let video = &e.deinterlaced(video);
        let mut shape = *video;
        if e.cropped() {
            let (w, h, x, y) = e.crop_rect(video.width, video.height);
            out.push(format!("crop={w}:{h}:{x}:{y}"));
            (shape.width, shape.height) = (w, h);
        }
        out.extend(e.denoise_filter());
        out.extend(e.upscale_filters(&shape, caps));
        if let Some((w, h)) = e.redrawn(&shape, caps) {
            (shape.width, shape.height) = (w, h);
        }
        out.extend(e.interpolation_filters(&shape, caps));
        if e.interpolation == Interpolation::Blend && (1.0..=125.0).contains(&video.fps) {
            out.push(format!(
                "minterpolate=fps={:.6}:mi_mode=blend",
                video.fps * e.factor.clamp(2, 4) as f64
            ));
        }
        let (w, h) = size;
        let format = if ten_bit { "yuv420p10le" } else { "yuv420p" };
        // As mpv understands its -100..100.
        let brightness = e.brightness / 100.0;
        let contrast = (e.contrast + 100.0) / 100.0;
        let saturation = (e.saturation + 100.0) / 100.0;
        let gamma = (8f32.ln() * e.gamma / 100.0).exp();
        let hue = e.hue / 100.0 * std::f32::consts::PI;
        if let Some(shader) = gpu {
            let mut f = format!(
                "libplacebo=w={w}:h={h}:reset_sar=1:format={format}:upscaler=ewa_lanczos:\
                 brightness={brightness:.4}:contrast={contrast:.4}:saturation={saturation:.4}:\
                 gamma={gamma:.4}:hue={hue:.4}"
            );
            if e.deband > 0.0 {
                f += &format!(
                    ":deband=1:deband_iterations={}:deband_threshold={:.3}:deband_radius=16:deband_grain=0",
                    e.deband_iterations(),
                    e.deband_threshold() / 16.384
                );
            }
            if !e.shaders().is_empty() {
                f += &format!(":custom_shader_path={}", escape(&shader.to_string_lossy()));
            }
            out.push(f);
            return out;
        }
        if e.deband > 0.0 {
            let t = 0.005 + e.deband * 0.00035;
            out.push(format!(
                "deband=1thr={t:.4}:2thr={t:.4}:3thr={t:.4}:range=16"
            ));
        }
        if (w, h) != (shape.width, shape.height) {
            out.push(format!("scale={w}:{h}:flags=lanczos,setsar=1"));
        }
        if e.sharpen > 0.0 {
            out.push(format!(
                "unsharp=3:3:{:.3}:3:3:0",
                (e.sharpen * 0.02).min(1.9)
            ));
        }
        if e.brightness != 0.0 || e.contrast != 0.0 || e.saturation != 0.0 || e.gamma != 0.0 {
            // (eq's contrast turns around the middle grey, mpv's around black.)
            out.push(format!(
                "eq=contrast={contrast:.4}:brightness={:.4}:saturation={saturation:.4}:gamma={:.4}",
                (brightness + 0.5 * (contrast - 1.0)).clamp(-1.0, 1.0),
                gamma.clamp(0.1, 10.0)
            ));
        }
        if e.hue != 0.0 {
            out.push(format!("hue=h={:.2}", hue.to_degrees()));
        }
        if e.noise > 0.0 {
            // (On the brightness alone, 16..235, and as strong as its
            // deviation times the root of 3.)
            out.push(format!(
                "format=yuv420p,noise=c0s={:.0}:c0f=t",
                (e.noise_strays() * 219.0 * 3f32.sqrt()).max(1.0)
            ));
        }
        out.push(format!("format={format}"));
        out
    }

    /// The shaders of an export, as one file.
    pub fn export_shader(&self) -> String {
        if !self.enabled {
            return String::new();
        }
        self.shaders()
            .into_iter()
            .map(|s| s.code + "\n")
            .collect::<String>()
    }
}

/// A slider's value as it reads: "40", "+12", "10 %".
pub fn value_label(id: &str, v: f32) -> String {
    match id {
        id if id.starts_with("crop") => format!("{v:.0} %"),
        id if SLIDERS.iter().any(|s| s.0 == id && s.2 < 0.0) && v > 0.0 => format!("+{v:.0}"),
        _ if v < 0.0 => format!("−{:.0}", -v),
        _ => format!("{v:.0}"),
    }
}

/// The heights the video may be made before interpolating (0: its own).
pub const INTERPOLATION_HEIGHTS: [u32; 5] = [0, 1080, 720, 540, 480];

/// The heights Real-ESRGAN may get the video in (0: what the GPU can do).
pub const UPSCALE_HEIGHTS: [u32; 6] = [0, 1080, 720, 540, 480, 360];
/// Until it is known what the GPU can do, and in an export.
const UPSCALE_UNTRIED: u32 = 540;
const UPSCALE_EXPORT: u32 = 720;
/// How many pictures its filter is behind (DELAY in `viddy_esrgan.cpp`).
const UPSCALE_DELAY: usize = 3;

/// How many of the video's pictures the motion filter is behind: enough to keep
/// all of a processor's cores at work.
const MOTION_DELAY: u32 = 5;

/// A value inside a filter graph: quoted against both the option's and the
/// graph's own special characters.
fn escape(s: &str) -> String {
    let mut once = String::new();
    for c in s.chars() {
        if "\\':".contains(c) {
            once.push('\\');
        }
        once.push(c);
    }
    let mut out = String::new();
    for c in once.chars() {
        if "\\'[],;".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD: VideoShape = VideoShape {
        width: 1920,
        height: 1080,
        fps: 23.976,
        interlaced: false,
    };
    const FULL: Caps = Caps {
        filters: true,
        motion: true,
        rife: true,
        esrgan: true,
        esrgan_speed: [0; 2],
        compute: true,
        dolby_vision: true,
    };

    fn prop(p: &Playback, name: &str) -> String {
        p.props.iter().find(|x| x.0 == name).unwrap().1.clone()
    }

    #[test]
    fn nothing_on_changes_nothing() {
        let e = Enhancements::default();
        assert!(!e.active());
        let p = e.playback(&HD, FULL);
        assert!(p.shaders.is_empty() && p.vf.is_empty());
        assert_eq!(prop(&p, "video-crop"), "");
        assert_eq!(prop(&p, "hwdec"), "auto");
        assert_eq!(
            e.export_filters(&HD, (1920, 1080), FULL, None, false),
            ["format=yuv420p"]
        );
    }

    #[test]
    fn deinterlaces_first() {
        let tv = VideoShape {
            width: 720,
            height: 576,
            fps: 25.0,
            interlaced: true,
        };
        let mut e = Enhancements::default();
        let vf = |e: &Enhancements, v: &VideoShape| e.playback(v, FULL).vf;
        const START: &str = "@viddy:lavfi=[bwdif=mode=send_field:parity=auto:deint=";
        assert_eq!(vf(&e, &tv), format!("{START}interlaced]"));
        assert_eq!(prop(&e.playback(&tv, FULL), "hwdec"), "auto-copy");
        assert_eq!(e.deinterlaced(&tv).fps, 50.0);
        // (That file counts them already.)
        assert_eq!(e.deinterlaced(&VideoShape { fps: 50.0, ..tv }).fps, 50.0);
        // What comes after it gets its pictures; and so it is in an export.
        e.interpolation = Interpolation::Motion;
        let whole = vf(&e, &tv);
        assert!(whole.starts_with(&format!("{START}interlaced,fps=100")));
        let f = e.export_filters(&tv, (720, 576), FULL, None, false);
        assert!(f[0].starts_with("bwdif") && f[1].starts_with("fps=100"));
        // It is not one of what is switched off to compare.
        e.enabled = false;
        assert_eq!(vf(&e, &tv), format!("{START}interlaced]"));
        assert!(e.export_filters(&tv, (720, 576), FULL, None, false)[0].starts_with("bwdif"));
        // On and off by hand.
        e.deinterlace = e.deinterlace.next();
        assert_eq!(vf(&e, &HD), format!("{START}all]"));
        assert_eq!(e.deinterlaced(&HD).fps, 23.976 * 2.0);
        e.deinterlace = e.deinterlace.next();
        assert!(vf(&e, &tv).is_empty() && e.deinterlaced(&tv) == tv);
        assert_eq!(e.deinterlace.next(), Deinterlace::Auto);
    }

    #[test]
    fn sliders_stay_in_range() {
        let mut e = Enhancements::default();
        for (id, _, lo, hi) in SLIDERS {
            e.set(id, 1e9);
            assert_eq!(e.get(id), *hi, "{id}");
            e.set(id, f32::NAN);
            assert_eq!(e.get(id), *lo, "{id}");
        }
        e.reset_effects();
        assert_eq!(e, Enhancements::default());
    }

    #[test]
    fn crop_is_even_and_inside() {
        let mut e = Enhancements::default();
        for s in ["crop-left", "crop-right", "crop-top", "crop-bottom"] {
            e.set(s, 45.0);
        }
        let (w, h, x, y) = e.crop_rect(1919, 1079);
        assert!(w > 0 && h > 0 && x + w <= 1919 && y + h <= 1079);
        assert!([w, h, x, y].iter().all(|v| v % 2 == 0));
    }

    #[test]
    fn motion_by_the_filter_there_is() {
        let e = Enhancements {
            interpolation: Interpolation::Motion,
            factor: 3,
            ..Default::default()
        };
        assert_eq!(
            e.playback(&HD, FULL).vf,
            "@viddy:lavfi=[fps=71.928000,tpad=stop=15:stop_mode=clone,\
             frei0r=filter_name=libviddy_motion:filter_params=3|15,\
             setpts=PTS-17/(71.928000*TB),select='gte(n,15)']"
        );
        let without = Caps {
            motion: false,
            ..FULL
        };
        assert!(e.playback(&HD, without).vf.contains("minterpolate=fps=71."));
        // (A phone's player without it has nothing at all.)
        assert!(!e.moves(&HD, Caps::default()));
    }

    #[test]
    fn rife_needs_its_filter() {
        let e = Enhancements {
            interpolation: Interpolation::Rife,
            interpolation_height: 720,
            ..Default::default()
        };
        let p = e.playback(&HD, FULL);
        assert_eq!(
            p.vf,
            "@viddy:lavfi=[scale=-2:720:flags=bicubic,fps=47.952000,\
             frei0r=filter_name=viddy_rife:filter_params=2|y,setpts=PTS-1/(47.952000*TB)]"
        );
        assert_eq!(prop(&p, "hwdec"), "auto-copy");
        assert!(e.playback(&HD, Caps::default()).vf.is_empty());
        assert!(e.moves(&HD, FULL) && !e.moves(&HD, Caps::default()));
        assert!(e
            .playback(&VideoShape { fps: 0.0, ..HD }, FULL)
            .vf
            .is_empty());
    }

    #[test]
    fn no_compute_shaders_where_they_cant_draw() {
        for u in Upscaler::ALL {
            let e = Enhancements {
                upscaler: u,
                ..Default::default()
            };
            let has = |c: Caps| !e.playback(&HD, c).shaders.is_empty();
            assert_eq!(has(FULL), u != Upscaler::Off && !u.filters());
            let compute = u.shader().is_some_and(|s| s.contains("//!COMPUTE"));
            assert_eq!(compute, u.computes());
            assert_eq!(has(Caps::default()), has(FULL) && !compute);
        }
    }

    #[test]
    fn shaders_work_from_where_they_say() {
        for u in Upscaler::ALL {
            let Some(code) = u.shader() else { continue };
            let when = code.lines().find(|l| l.starts_with("//!WHEN")).unwrap();
            assert!(when.contains(&u.works_from().to_string()), "{u:?}: {when}");
        }
    }

    #[test]
    fn every_upscaler_can_be_chosen() {
        for u in Upscaler::ALL {
            let (family, version) = u.place();
            assert_eq!(Upscaler::FAMILIES[family][version], u);
            assert_eq!(Upscaler::Off.pick(family).pick_version(version), u);
            // (Its family chosen again, the version stays.)
            assert_eq!(u.pick(family), u);
            assert_eq!(
                u.version().is_empty(),
                Upscaler::FAMILIES[family].len() == 1
            );
        }
    }

    #[test]
    fn esrgan_draws_twice_the_size() {
        let mut e = Enhancements {
            upscaler: Upscaler::EsrganDrawn,
            upscale_height: 720,
            crop_left: 10.0,
            ..Default::default()
        };
        let sd = VideoShape {
            width: 854,
            height: 480,
            fps: 25.0,
            interlaced: false,
        };
        let p = e.playback(&sd, FULL);
        assert_eq!(
            p.vf,
            "@viddy:lavfi=[format=rgba,\
             tpad=stop=3:stop_mode=clone,pad=1708:960:0:0,\
             frei0r=filter_name=viddy_esrgan:filter_params=y,\
             setpts='st(4,ld(3));st(3,ld(2));st(2,ld(1));st(1,PTS);ld(4)',select='gte(n,3)']"
        );
        assert_eq!(prop(&p, "video-crop"), "1538x960+170+0");
        // What is made smaller first must not end up smaller than it was.
        assert_eq!(e.redrawn(&HD, FULL), Some((2560, 1440)));
        let uhd = VideoShape {
            width: 3840,
            height: 2160,
            fps: 25.0,
            interlaced: false,
        };
        assert_eq!(e.redrawn(&uhd, FULL), None);
        e.upscale_height = 1080;
        assert_eq!(e.redrawn(&uhd, FULL), Some((3840, 2160)));
        // Without its filter, nothing.
        assert!(e.playback(&sd, Caps::default()).vf.is_empty());
        // Before the frames in between, which are of the larger picture.
        e.interpolation = Interpolation::Rife;
        let vf = e.playback(&HD, FULL).vf;
        assert!(vf.find("viddy_esrgan") < vf.find("scale=-2:1080"));
        assert!(vf.find("scale=-2:1080") < vf.find("viddy_rife"));
        let out = e.export_filters(&sd, (1280, 720), FULL, None, false);
        assert_eq!(out[0], "crop=770:480:84:0");
        assert!(out.contains(&"scale=1280:720:flags=lanczos,setsar=1".to_string()));
    }

    #[test]
    fn esrgan_takes_what_the_gpu_can_do() {
        let e = Enhancements {
            upscaler: Upscaler::EsrganFilm,
            ..Default::default()
        };
        let sd = VideoShape {
            width: 854,
            height: 480,
            fps: 25.0,
            interlaced: false,
        };
        let height = |e: &Enhancements, v: &VideoShape, speed: u32| {
            let caps = Caps {
                esrgan_speed: [speed, 0],
                ..FULL
            };
            let h = e.redrawn(v, caps).unwrap().1 / 2;
            (h, e.upscale_keeps_up(v, caps))
        };
        // Not tried yet; much too fast a GPU; one for 720 lines; none at all.
        assert_eq!(height(&e, &HD, 0), (540, None));
        assert_eq!(height(&e, &HD, 1_000_000), (1080, Some(true)));
        assert_eq!(height(&e, &HD, 40_000), (720, Some(true)));
        assert_eq!(height(&e, &HD, 1_000), (540, Some(false)));
        // Never more than the video has; less only where that is of use.
        assert_eq!(height(&e, &sd, 1_000_000), (480, Some(true)));
        assert_eq!(height(&e, &sd, 9_000), (360, Some(true)));
        // Beside RIFE there is less for it.
        let both = Enhancements {
            interpolation: Interpolation::Rife,
            ..e
        };
        assert_eq!(height(&both, &HD, 40_000).0, 540);
        // An export takes its time.
        let slow = Caps {
            esrgan_speed: [1; 2],
            ..FULL
        };
        let out = e.export_filters(&HD, (1920, 1080), slow, None, false);
        assert!(out.contains(&"pad=2560:1440:0:0".to_string()), "{out:?}");
    }

    #[test]
    fn noise_is_removed_before_the_rest() {
        let mut e = Enhancements {
            denoise: 25.0,
            interpolation: Interpolation::Motion,
            ..Default::default()
        };
        const FILTER: &str = "hqdn3d=4.00:3.00:6.00:4.50";
        let p = e.playback(&HD, FULL);
        assert!(p.vf.starts_with(&format!("@viddy:lavfi=[{FILTER},fps=")));
        assert_eq!(prop(&p, "hwdec"), "auto-copy");
        let out = e.export_filters(&HD, (1920, 1080), FULL, None, false);
        assert_eq!(out[0], FILTER);
        // Deinterlacing comes first: it needs the lines as they were.
        e.deinterlace = Deinterlace::On;
        let vf = e.playback(&HD, FULL).vf;
        assert!(vf.find("bwdif") < vf.find("hqdn3d"));
        e.enabled = false;
        assert!(!e.playback(&HD, FULL).vf.contains("hqdn3d"));
    }

    #[test]
    fn switched_off_is_off() {
        let mut e = Enhancements {
            enabled: false,
            upscaler: Upscaler::Fsr1,
            noise: 50.0,
            crop_left: 10.0,
            ..Default::default()
        };
        assert!(e.playback(&HD, FULL).shaders.is_empty());
        assert_eq!(prop(&e.playback(&HD, FULL), "video-crop"), "");
        e.enabled = true;
        assert_eq!(e.playback(&HD, FULL).shaders.len(), 2);
        assert!(!e.export_shader().contains("AMOUNT"));
    }

    #[test]
    fn says_what_is_on() {
        let mut e = Enhancements {
            interpolation: Interpolation::Rife,
            hue: -5.0,
            ..Default::default()
        };
        assert_eq!(e.summary(), "Hue −5 · RIFE (AI) 2×");
        e.enabled = false;
        assert_eq!(e.summary(), "");
    }

    #[test]
    fn paths_in_filters() {
        assert_eq!(escape("/tmp/a b:c"), "/tmp/a b\\\\:c");
    }
}
