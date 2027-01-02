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
    /// NNEDI3, with 32 and 128 neurons: a small network that doubles the
    /// brightness, one way and then the other. It draws no compute shaders, so
    /// phones can run it.
    Nnedi3,
    /// ArtCNN, small and large: networks for film and drawn video alike.
    ArtCnn,
    Nnedi3Hq,
    ArtCnnHq,
    /// Real-ESRGAN's compact networks, for drawn video and for film: they
    /// restore the picture too, and need a graphics card with Vulkan.
    EsrganDrawn,
    EsrganFilm,
}

impl Upscaler {
    /// As they are chosen from: versions of the same one together, and what
    /// asks the least of the GPU first.
    pub const FAMILIES: [&'static [Upscaler]; 5] = [
        &[Upscaler::Off],
        &[Upscaler::Fsr1],
        &[Upscaler::Nnedi3, Upscaler::Nnedi3Hq],
        &[Upscaler::ArtCnn, Upscaler::ArtCnnHq],
        &[Upscaler::EsrganDrawn, Upscaler::EsrganFilm],
    ];
    /// What asks the least of the GPU first.
    pub const ALL: [Upscaler; 8] = [
        Upscaler::Off,
        Upscaler::Fsr1,
        Upscaler::Nnedi3,
        Upscaler::ArtCnn,
        Upscaler::Nnedi3Hq,
        Upscaler::ArtCnnHq,
        Upscaler::EsrganDrawn,
        Upscaler::EsrganFilm,
    ];
    /// The shaders work where the video is shown this much larger than it is.
    pub const WORKS_FROM: f64 = 1.05;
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
            Upscaler::Nnedi3Hq => "NNEDI3",
            Upscaler::ArtCnnHq => "ArtCNN",
            Upscaler::EsrganFilm | Upscaler::EsrganDrawn => "Real-ESRGAN",
            u => u.label(),
        }
    }
    /// Its name among them.
    pub fn version(self) -> &'static str {
        match self {
            Upscaler::Nnedi3 | Upscaler::ArtCnn => "Standard",
            Upscaler::Nnedi3Hq | Upscaler::ArtCnnHq => "HQ",
            Upscaler::EsrganFilm => "Film",
            Upscaler::EsrganDrawn => "Drawn",
            _ => "",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Upscaler::Off => "Off",
            Upscaler::Fsr1 => "AMD FSR 1",
            Upscaler::Nnedi3 => "NNEDI3",
            Upscaler::ArtCnn => "ArtCNN",
            Upscaler::Nnedi3Hq => "NNEDI3 HQ",
            Upscaler::ArtCnnHq => "ArtCNN HQ",
            Upscaler::EsrganFilm => "Real-ESRGAN (film)",
            Upscaler::EsrganDrawn => "Real-ESRGAN (drawn)",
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
            Upscaler::Nnedi3 => "A small neural network: smooth, clean edges, true to the video.",
            Upscaler::Nnedi3Hq => "The same with four times the neurons, for a fast GPU.",
            Upscaler::ArtCnn => "A neural network for film and animation alike, then sharpening.",
            Upscaler::ArtCnnHq => "The larger network: finer lines, for a fast GPU.",
            Upscaler::EsrganFilm => "Redraws film and TV, and cleans it up. For a strong GPU.",
            Upscaler::EsrganDrawn => {
                "Redraws anime and cartoons, and cleans them up. Half the work."
            }
        }
    }
    /// It is made of compute shaders.
    pub fn computes(self) -> bool {
        matches!(self, Upscaler::ArtCnn | Upscaler::ArtCnnHq)
    }
    /// It is an FFmpeg filter, not a shader.
    pub fn filters(self) -> bool {
        matches!(self, Upscaler::EsrganFilm | Upscaler::EsrganDrawn)
    }
    /// With `gather`, in the form that reads the picture four pixels at a
    /// time, which is quicker: only where the graphics can (OpenGL 4, Vulkan).
    fn shader(self, gather: bool) -> Option<&'static str> {
        match self {
            Upscaler::Off | Upscaler::EsrganFilm | Upscaler::EsrganDrawn => None,
            Upscaler::Fsr1 => Some(include_str!("../shaders/fsr1.glsl")),
            Upscaler::Nnedi3 if gather => Some(include_str!("../shaders/nnedi3_nns32_gather.glsl")),
            Upscaler::Nnedi3 => Some(include_str!("../shaders/nnedi3_nns32_plain.glsl")),
            Upscaler::Nnedi3Hq if gather => {
                Some(include_str!("../shaders/nnedi3_nns128_gather.glsl"))
            }
            Upscaler::Nnedi3Hq => Some(include_str!("../shaders/nnedi3_nns128_plain.glsl")),
            Upscaler::ArtCnn => Some(include_str!("../shaders/ArtCNN_C4F16.glsl")),
            Upscaler::ArtCnnHq => Some(include_str!("../shaders/ArtCNN_C4F32.glsl")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Interpolation {
    #[default]
    Off,
    /// MVTools' motion estimation, on the processor, with the pictures drawn by
    /// the graphics chip where there is a quick one (or FFmpeg's, far slower,
    /// where its filter is not).
    Motion,
    /// RIFE, a neural network, on the GPU.
    Rife,
}

impl Interpolation {
    /// What asks the least of the computer first.
    pub const ALL: [Interpolation; 3] = [
        Interpolation::Off,
        Interpolation::Motion,
        Interpolation::Rife,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Interpolation::Off => "Off",
            Interpolation::Motion => "Motion (CPU)",
            Interpolation::Rife => "RIFE (AI)",
        }
    }
    /// Beside the frame rate, where there is little room.
    pub fn short(self) -> &'static str {
        match self {
            Interpolation::Off => "",
            Interpolation::Motion => "Motion",
            Interpolation::Rife => "RIFE",
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            Interpolation::Off => "The video's own frame rate.",
            Interpolation::Motion => {
                "Follows the motion, mostly on the processor. Much lighter than RIFE."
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

/// The looks: screens and tapes of the past, for the picture to look as if
/// on, and your own shaders, in the order they are applied in. All but `Off`,
/// which turns all of them and the upscaling off, can be on together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Look {
    #[default]
    Off,
    /// Shaders made for mpv, from a folder of yours.
    Mpv,
    Vhs,
    Lcd,
    Crt,
    /// One of RetroArch's presets, from a folder of yours.
    RetroArch,
}

impl Look {
    pub const ALL: [Look; 6] = [
        Look::Off,
        Look::Mpv,
        Look::Vhs,
        Look::Lcd,
        Look::Crt,
        Look::RetroArch,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Look::Off => "None",
            Look::Mpv => "mpv shaders",
            Look::Vhs => "VHS",
            Look::Lcd => "LCD grid",
            Look::Crt => "CRT",
            Look::RetroArch => "RetroArch",
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            Look::Off => "The picture as it is.",
            Look::Mpv => "Shaders made for mpv, from your folder of them.",
            Look::Vhs => "A worn video tape: smeared colour, noise, bad tracking.",
            Look::Lcd => "A handheld's screen: square pixels with gaps between.",
            Look::Crt => "A picture tube: scanlines and stripes of colour.",
            Look::RetroArch => "One of RetroArch's shader presets, from your folder of them.",
        }
    }
}

/// How many lines a look may draw the picture in.
pub const LOOK_LINES: [u32; 4] = [240, 360, 480, 576];

/// How HDR's brightness is fitted to an ordinary screen: the curves mpv's
/// renderer has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ToneCurve {
    #[default]
    Auto,
    Hable,
    Mobius,
    Reinhard,
    Clip,
    Linear,
}

impl ToneCurve {
    pub const ALL: [ToneCurve; 6] = [
        ToneCurve::Auto,
        ToneCurve::Hable,
        ToneCurve::Mobius,
        ToneCurve::Reinhard,
        ToneCurve::Clip,
        ToneCurve::Linear,
    ];
    pub fn label(self) -> &'static str {
        match self {
            ToneCurve::Auto => "Automatic",
            ToneCurve::Hable => "Hable",
            ToneCurve::Mobius => "Mobius",
            ToneCurve::Reinhard => "Reinhard",
            ToneCurve::Clip => "Clip",
            ToneCurve::Linear => "Linear",
        }
    }
    pub fn detail(self) -> &'static str {
        match self {
            ToneCurve::Auto => "BT.2390, the broadcasters' standard curve.",
            ToneCurve::Hable => "Filmic: keeps detail in lights and shadows, a little flat.",
            ToneCurve::Mobius => "Keeps colours as they are, and only bends the brightest.",
            ToneCurve::Reinhard => "Gentle all the way: soft, with less contrast.",
            ToneCurve::Clip => "Bright and punchy; the brightest detail is lost.",
            ToneCurve::Linear => "Everything scaled alike: all detail, but dark.",
        }
    }
    fn mpv(self) -> &'static str {
        match self {
            ToneCurve::Auto => "auto",
            ToneCurve::Hable => "hable",
            ToneCurve::Mobius => "mobius",
            ToneCurve::Reinhard => "reinhard",
            ToneCurve::Clip => "clip",
            ToneCurve::Linear => "linear",
        }
    }
}

/// The shape the picture is shown in, whatever the file says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Aspect {
    #[default]
    Own,
    Wide,
    Old,
    Cinema,
    Flat,
    Scope,
    Square,
}

impl Aspect {
    pub const ALL: [Aspect; 7] = [
        Aspect::Own,
        Aspect::Wide,
        Aspect::Old,
        Aspect::Cinema,
        Aspect::Flat,
        Aspect::Scope,
        Aspect::Square,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Aspect::Own => "The video's own",
            Aspect::Wide => "16:9",
            Aspect::Old => "4:3",
            Aspect::Cinema => "21:9",
            Aspect::Flat => "1.85:1",
            Aspect::Scope => "2.39:1",
            Aspect::Square => "1:1",
        }
    }
    /// Width over height, as shown.
    pub fn ratio(self) -> Option<f64> {
        match self {
            Aspect::Own => None,
            Aspect::Wide => Some(16.0 / 9.0),
            Aspect::Old => Some(4.0 / 3.0),
            Aspect::Cinema => Some(64.0 / 27.0),
            Aspect::Flat => Some(1.85),
            Aspect::Scope => Some(2.39),
            Aspect::Square => Some(1.0),
        }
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
    pub deblock: f32,
    pub stabilize: f32,
    /// -100 (cooler) .. 100 (warmer).
    pub warmth: f32,
    pub vibrance: f32,
    /// -100..100, of HDR videos alone.
    pub hdr_brightness: f32,
    /// Of the sound, 0..100: noise removal, night mode, dialogue boost.
    pub hiss: f32,
    pub night: f32,
    pub dialogue: f32,
    /// The equalizer's bands (`EQ_BANDS`), -12..12 dB.
    pub eq: [f32; 10],
    /// The equalizer is in use: off, its bands are kept but not heard.
    pub eq_on: bool,
    pub crt: bool,
    pub lcd: bool,
    pub vhs: bool,
    /// A RetroArch preset is on (the session knows which).
    #[serde(skip)]
    pub preset: bool,
    /// How many shaders of your own are on (the session knows which).
    #[serde(skip)]
    pub own: u32,
    /// For the looks that are `lined`: one of `LOOK_LINES`.
    pub look_lines: u32,
    /// The CRT's glass is bent.
    pub curved: bool,
    /// -100..100.
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub gamma: f32,
    /// Percent cut off each side, 0..45.
    pub crop_left: f32,
    pub crop_right: f32,
    pub crop_top: f32,
    pub crop_bottom: f32,

    pub tone_curve: ToneCurve,
    /// HDR's brightness is measured scene by scene (where the graphics can).
    pub peak_detect: bool,
    /// Turned by this many degrees more, clockwise: 0, 90, 180 or 270.
    pub rotate: u32,
    /// Mirrored, as seen: left to right, top to bottom.
    pub flip_h: bool,
    pub flip_v: bool,
    pub aspect: Aspect,
    /// Black bars are looked for in each video, and cut off (the session puts
    /// what it finds in place of the crop).
    pub auto_crop: bool,
    /// Film shown on 30 pictures a second gets its own 24 back.
    pub ivtc: bool,
    /// What the player knows of the video, not chosen: how the file has it
    /// turned, and that it is HDR.
    #[serde(skip)]
    pub turned: u32,
    #[serde(skip)]
    pub hdr: bool,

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
            deblock: 0.0,
            stabilize: 0.0,
            warmth: 0.0,
            vibrance: 0.0,
            hdr_brightness: 0.0,
            hiss: 0.0,
            night: 0.0,
            dialogue: 0.0,
            eq: [0.0; 10],
            eq_on: false,
            crt: false,
            lcd: false,
            vhs: false,
            preset: false,
            own: 0,
            look_lines: LOOK_LINES[0],
            curved: true,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            gamma: 0.0,
            crop_left: 0.0,
            crop_right: 0.0,
            crop_top: 0.0,
            crop_bottom: 0.0,
            tone_curve: ToneCurve::Auto,
            peak_detect: true,
            rotate: 0,
            flip_h: false,
            flip_v: false,
            aspect: Aspect::Own,
            auto_crop: false,
            ivtc: false,
            turned: 0,
            hdr: false,
            upscaler: Upscaler::Off,
            upscale_height: 0,
            interpolation: Interpolation::Off,
            factor: 2,
            rife_full: false,
            interpolation_height: 1080,
        }
    }
}

/// The tabs the sliders and choices are sorted into.
pub const PICTURE: u8 = 0;
pub const REPAIR: u8 = 1;
pub const SHAPE: u8 = 2;
pub const HDR: u8 = 3;
pub const SOUND: u8 = 4;
pub const TABS: [&str; 5] = ["Picture", "Repair", "Shape", "HDR", "Sound"];

/// The equalizer's bands, in Hz.
pub const EQ_BANDS: [u32; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

/// The sliders: id, name, least, most, tab, as they are listed.
pub const SLIDERS: &[(&str, &str, f32, f32, u8)] = &[
    ("brightness", "Brightness", -100.0, 100.0, PICTURE),
    ("contrast", "Contrast", -100.0, 100.0, PICTURE),
    ("saturation", "Saturation", -100.0, 100.0, PICTURE),
    ("vibrance", "Vibrance", -100.0, 100.0, PICTURE),
    ("warmth", "Color temperature", -100.0, 100.0, PICTURE),
    ("gamma", "Gamma", -100.0, 100.0, PICTURE),
    ("sharpen", "Sharpening", 0.0, 100.0, PICTURE),
    ("noise", "Noise", 0.0, 100.0, PICTURE),
    ("denoise", "Noise removal", 0.0, 100.0, REPAIR),
    ("deblock", "Deblocking", 0.0, 100.0, REPAIR),
    ("deband", "Banding removal", 0.0, 100.0, REPAIR),
    ("stabilize", "Stabilization", 0.0, 100.0, REPAIR),
    ("crop-left", "Crop left", 0.0, 45.0, SHAPE),
    ("crop-right", "Crop right", 0.0, 45.0, SHAPE),
    ("crop-top", "Crop top", 0.0, 45.0, SHAPE),
    ("crop-bottom", "Crop bottom", 0.0, 45.0, SHAPE),
    ("hdr-brightness", "HDR brightness", -100.0, 100.0, HDR),
    ("night", "Night mode", 0.0, 100.0, SOUND),
    ("dialogue", "Dialogue boost", 0.0, 100.0, SOUND),
    ("hiss", "Noise removal", 0.0, 100.0, SOUND),
    ("eq-0", "31 Hz", -12.0, 12.0, SOUND),
    ("eq-1", "62 Hz", -12.0, 12.0, SOUND),
    ("eq-2", "125 Hz", -12.0, 12.0, SOUND),
    ("eq-3", "250 Hz", -12.0, 12.0, SOUND),
    ("eq-4", "500 Hz", -12.0, 12.0, SOUND),
    ("eq-5", "1 kHz", -12.0, 12.0, SOUND),
    ("eq-6", "2 kHz", -12.0, 12.0, SOUND),
    ("eq-7", "4 kHz", -12.0, 12.0, SOUND),
    ("eq-8", "8 kHz", -12.0, 12.0, SOUND),
    ("eq-9", "16 kHz", -12.0, 12.0, SOUND),
];

/// Which band of the equalizer a slider is.
pub fn band(id: &str) -> Option<usize> {
    let i = id.strip_prefix("eq-")?.parse().ok()?;
    (i < EQ_BANDS.len()).then_some(i)
}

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

/// The sound's filters, as mpv's `af` has them.
pub const SOUND_LABEL: &str = "@viddy-sound:lavfi=[";

impl Enhancements {
    pub fn get(&self, id: &str) -> f32 {
        if let Some(i) = band(id) {
            return self.eq[i];
        }
        match id {
            "noise" => self.noise,
            "sharpen" => self.sharpen,
            "deband" => self.deband,
            "denoise" => self.denoise,
            "deblock" => self.deblock,
            "stabilize" => self.stabilize,
            "warmth" => self.warmth,
            "vibrance" => self.vibrance,
            "hdr-brightness" => self.hdr_brightness,
            "hiss" => self.hiss,
            "night" => self.night,
            "dialogue" => self.dialogue,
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
        let Some(&(_, _, lo, hi, _)) = SLIDERS.iter().find(|s| s.0 == id) else {
            return;
        };
        let v = if v.is_finite() { v.clamp(lo, hi) } else { lo }.round();
        if let Some(i) = band(id) {
            self.eq[i] = v;
            return;
        }
        *match id {
            "noise" => &mut self.noise,
            "sharpen" => &mut self.sharpen,
            "deband" => &mut self.deband,
            "denoise" => &mut self.denoise,
            "deblock" => &mut self.deblock,
            "stabilize" => &mut self.stabilize,
            "warmth" => &mut self.warmth,
            "vibrance" => &mut self.vibrance,
            "hdr-brightness" => &mut self.hdr_brightness,
            "hiss" => &mut self.hiss,
            "night" => &mut self.night,
            "dialogue" => &mut self.dialogue,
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

    /// A slider that does something: not a band of an equalizer that is off.
    fn counts(&self, id: &str) -> bool {
        self.get(id) != 0.0 && (self.eq_on || band(id).is_none())
    }

    /// A slider back where it starts.
    pub fn reset(&mut self, id: &str) {
        self.set(id, Enhancements::default().get(id));
    }

    /// All sliders and choices of the effects back; the shaders, the
    /// upscaling and the motion stay.
    pub fn reset_effects(&mut self) {
        *self = Enhancements {
            enabled: self.enabled,
            deinterlace: self.deinterlace,
            upscaler: self.upscaler,
            upscale_height: self.upscale_height,
            crt: self.crt,
            curved: self.curved,
            lcd: self.lcd,
            vhs: self.vhs,
            look_lines: self.look_lines,
            preset: self.preset,
            own: self.own,
            interpolation: self.interpolation,
            factor: self.factor,
            rife_full: self.rife_full,
            interpolation_height: self.interpolation_height,
            turned: self.turned,
            hdr: self.hdr,
            ..Enhancements::default()
        };
    }

    /// The looks and shaders that are on, in words.
    fn looks_words(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (on, look) in [
            (self.crt, Look::Crt),
            (self.lcd, Look::Lcd),
            (self.vhs, Look::Vhs),
            (self.preset, Look::RetroArch),
        ] {
            if on {
                out.push(format!("{} look", look.label()));
            }
        }
        match self.own {
            0 => {}
            1 => out.push("1 mpv shader".into()),
            n => out.push(format!("{n} mpv shaders")),
        }
        out
    }

    /// The other choices that are not as they were, in words.
    fn choices_on(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.rotate != 0 {
            out.push(format!("Rotated {}°", self.rotate));
        }
        if self.flip_h {
            out.push("Mirrored".into());
        }
        if self.flip_v {
            out.push("Upside down".into());
        }
        if self.aspect != Aspect::Own {
            out.push(format!("Shown as {}", self.aspect.label()));
        }
        if self.auto_crop {
            out.push("Black bars cut".into());
        }
        if self.ivtc {
            out.push("Inverse telecine".into());
        }
        if self.tone_curve != ToneCurve::Auto {
            out.push(format!("{} tone mapping", self.tone_curve.label()));
        }
        if !self.peak_detect {
            out.push("Scene-by-scene HDR off".into());
        }
        out
    }

    /// The effects that are on, each in words.
    pub fn effects(&self) -> Vec<String> {
        let mut out: Vec<String> = SLIDERS
            .iter()
            .filter(|s| self.counts(s.0))
            .map(|s| {
                let of = if s.0.starts_with("eq-") {
                    "Equalizer "
                } else if s.0 == "hiss" {
                    "Sound "
                } else {
                    ""
                };
                format!("{of}{} {}", s.1, value_label(s.0, self.get(s.0)))
            })
            .collect();
        out.extend(self.looks_words());
        out.extend(self.choices_on());
        out
    }

    /// Without what is only for watching: how HDR is fitted to this screen.
    /// An export keeps the HDR as it is.
    pub fn for_export(&self) -> Enhancements {
        let d = Enhancements::default();
        Enhancements {
            hdr_brightness: d.hdr_brightness,
            tone_curve: d.tone_curve,
            peak_detect: d.peak_detect,
            ..*self
        }
    }

    /// Any of the standard effects is on (the looks are not among them).
    pub fn effects_on(&self) -> bool {
        SLIDERS.iter().any(|s| self.counts(s.0)) || !self.choices_on().is_empty()
    }

    /// Any of the shaders is on, or the upscaling.
    pub fn shaders_on(&self) -> bool {
        self.upscaler != Upscaler::Off || !self.looks_words().is_empty()
    }

    pub fn ai_on(&self) -> bool {
        self.upscaler != Upscaler::Off || self.interpolation != Interpolation::Off
    }

    /// Anything changes the picture.
    pub fn active(&self) -> bool {
        self.enabled && (!self.effects().is_empty() || self.ai_on())
    }

    /// The sides cut, in words: "Left 5 % · Top 10 %"; "Off" for none.
    pub fn crop_summary(&self) -> String {
        let cut: Vec<String> = [
            ("Left", self.crop_left),
            ("Right", self.crop_right),
            ("Top", self.crop_top),
            ("Bottom", self.crop_bottom),
        ]
        .iter()
        .filter(|(_, v)| *v > 0.0)
        .map(|(side, v)| format!("{side} {v:.0} %"))
        .collect();
        if cut.is_empty() {
            "Off".into()
        } else {
            cut.join(" · ")
        }
    }

    /// What is on, in words: "Noise 40 · RIFE (AI) 2×"; "" for nothing.
    pub fn summary(&self) -> String {
        if !self.enabled {
            return String::new();
        }
        let mut out = self.effects();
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
        if self.telecine(v) {
            return VideoShape {
                fps: v.fps * 0.8,
                interlaced: false,
                ..*v
            };
        }
        let twice = self.deinterlaces(v) && !(v.interlaced && v.fps > 40.0);
        VideoShape {
            fps: if twice { v.fps * 2.0 } else { v.fps },
            interlaced: v.interlaced && !self.deinterlaces(v),
            ..*v
        }
    }

    /// Whether film is taken out of this video's 30 pictures a second. (Of
    /// any other rate one in five would be a loss.)
    pub fn telecine(&self, v: &VideoShape) -> bool {
        self.enabled && self.ivtc && (29.0..30.5).contains(&v.fps)
    }

    /// Deinterlacing, or in its place the inverse telecine: it puts the two
    /// halves of each film picture together again, mends what is left, and
    /// drops the one in five that says the same twice.
    fn field_filters(&self, v: &VideoShape) -> Vec<String> {
        if self.telecine(v) {
            return vec![
                "fieldmatch=order=auto:combmatch=full".into(),
                "bwdif=mode=send_frame:parity=auto:deint=interlaced".into(),
                "decimate".into(),
            ];
        }
        self.deinterlace_filter(v).into_iter().collect()
    }

    /// What mends the picture before anything makes it larger or adds to it:
    /// the blocks of hard compression smoothed, then noise, then the camera's
    /// shake.
    fn repair_filters(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.deblock > 0.0 {
            let t = self.deblock / 100.0;
            out.push(format!(
                "deblock=filter=strong:block=8:alpha={:.3}:beta={b:.3}:gamma={b:.3}:delta={b:.3}",
                0.25 * t,
                b = 0.15 * t
            ));
        }
        out.extend(self.denoise_filter());
        if self.stabilize > 0.0 {
            // (It searches in steps of 16 pixels, up to 64.)
            let r = 16 * (self.stabilize / 25.0).ceil().min(4.0) as u32;
            out.push(format!("deshake=rx={r}:ry={r}:edge=mirror"));
        }
        out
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

    /// How far the picture is turned as it is shown.
    pub fn turn(&self) -> u32 {
        (self.turned + if self.enabled { self.rotate } else { 0 }) % 360
    }

    /// Mirrored left to right and top to bottom, of the frame before it is
    /// turned: on its side, the one is the other.
    fn frame_flips(&self) -> (bool, bool) {
        if !self.enabled {
            (false, false)
        } else if self.turn() % 180 == 90 {
            (self.flip_v, self.flip_h)
        } else {
            (self.flip_h, self.flip_v)
        }
    }

    /// Red, green and blue as the color temperature has them.
    fn gains(&self) -> [f32; 3] {
        let t = self.warmth / 100.0;
        let to = if t > 0.0 {
            [1.0, 0.85, 0.65]
        } else {
            [0.7, 0.85, 1.0]
        };
        to.map(|g| 1.0 + (g - 1.0) * t.abs())
    }

    /// The crop's sides as the frame holds them. Those chosen by hand are the
    /// ones seen, so of a mirrored picture they are on the other side; the
    /// black bars found are the frame's already.
    fn in_the_frame(&self) -> Enhancements {
        let mut e = *self;
        let (flip_x, flip_y) = self.frame_flips();
        if flip_x && !self.auto_crop {
            std::mem::swap(&mut e.crop_left, &mut e.crop_right);
        }
        if flip_y && !self.auto_crop {
            std::mem::swap(&mut e.crop_top, &mut e.crop_bottom);
        }
        e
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

    fn shaders(&self, gather: bool) -> Vec<Shader> {
        let mut out = Vec::new();
        let fill = |code: &str, amount: f32| code.replace("float(AMOUNT)", &format!("{amount:.5}"));
        if let Some(code) = self.upscaler.shader(gather) {
            let form = if gather { "-gather" } else { "" };
            out.push(Shader {
                name: format!("up-{:?}{form}.glsl", self.upscaler),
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
        if self.warmth != 0.0 || self.vibrance != 0.0 {
            let [r, g, b] = self.gains();
            let mut code = include_str!("../shaders/color.glsl").to_string();
            for (name, v) in [
                ("GAIN_R", r),
                ("GAIN_G", g),
                ("GAIN_B", b),
                ("VIBRANCE", self.vibrance / 100.0),
            ] {
                code = code.replace(&format!("float({name})"), &format!("{v:.5}"));
            }
            out.push(Shader {
                name: format!("color-{:.0}-{:.0}.glsl", self.warmth, self.vibrance),
                code,
            });
        }
        if self.noise > 0.0 {
            out.push(Shader {
                name: format!("noise-{:.0}.glsl", self.noise),
                code: fill(include_str!("../shaders/noise.glsl"), self.noise_strays()),
            });
        }
        // Last: a tape, then the screens it is seen on, which show all that
        // came before. (RetroArch's presets are run by the player, after
        // all of these.)
        out.extend(self.look_shaders());
        out
    }

    fn look_shaders(&self) -> Vec<Shader> {
        let lines = self.look_lines.clamp(120, 1080);
        let lined = |name: &str, code: &str| {
            let code = code.replace("float(LINES)", &format!("{lines}.0"));
            (format!("{name}-{lines}"), code)
        };
        let mut out = Vec::new();
        let mut put = |(name, code): (String, String)| {
            out.push(Shader {
                name: name + ".glsl",
                code,
            })
        };
        if self.vhs {
            let code = include_str!("../shaders/vhs.glsl");
            put(("look-vhs".into(), code.into()));
        }
        if self.lcd {
            put(lined("look-lcd", include_str!("../shaders/lcd.glsl")));
        }
        if self.crt {
            let (name, code) = lined("look-crt", include_str!("../shaders/crt.glsl"));
            let curved = self.curved as u8;
            let code = code.replace("#if CURVED", &format!("#if {curved}"));
            put((format!("{name}-{curved}"), code));
        }
        out
    }

    /// Something on draws the picture in lines, and how many is a choice.
    pub fn lined(&self) -> bool {
        self.crt || self.lcd || self.preset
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
        // (Or larger than any video is: a broken file may claim anything.)
        if v.width < 8 || v.height < 8 || v.width.max(v.height) > LARGEST {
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
        if !(1.0..=125.0).contains(&v.fps) || kind == Interpolation::Off {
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
        let mut e = self.applied();
        if e.upscaler.computes() && !caps.compute {
            // (It would leave a broken picture, or none.)
            e.upscaler = Upscaler::Off;
        }
        // Each line where it belongs, first of all. Then the upscaling: it has
        // fewer frames to do before those in between are made.
        let mut shape = *video;
        let mut vf = Vec::new();
        if caps.filters {
            vf.extend(e.field_filters(video));
            shape = e.deinterlaced(video);
            vf.extend(e.repair_filters());
            vf.extend(e.upscale_filters(&shape, caps));
            if let Some((w, h)) = e.redrawn(&shape, caps) {
                (shape.width, shape.height) = (w, h);
            }
            vf.extend(e.interpolation_filters(&shape, caps));
        }
        let moved = caps.filters && !e.interpolation_filters(&shape, caps).is_empty();
        let vf = vf.join(",");
        let n = |v: f32| format!("{v:.0}");
        let mut props = vec![
            ("brightness", n(e.brightness)),
            ("contrast", n(e.contrast)),
            ("saturation", n(e.saturation)),
            ("gamma", n(e.gamma)),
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
            ("video-sync", "audio".into()),
            ("video-rotate", e.rotate.to_string()),
            ("video-aspect-override", e.aspect_override()),
            ("tone-mapping", e.tone_curve.mpv().into()),
            (
                "hdr-compute-peak",
                if e.peak_detect { "auto" } else { "no" }.into(),
            ),
            ("target-peak", e.target_peak()),
        ];
        // The crop is in the pixels of the filtered picture.
        if moved && e.interpolation_height > 0 && shape.height > e.interpolation_height {
            let half =
                shape.width as f64 * e.interpolation_height as f64 / shape.height as f64 / 2.0;
            shape.width = (half.round() as u32).saturating_mul(2);
            shape.height = e.interpolation_height;
        }
        props.push((
            "video-crop",
            if e.cropped() && shape.width > 0 && shape.height > 0 {
                let (w, h, x, y) = e.in_the_frame().crop_rect(shape.width, shape.height);
                format!("{w}x{h}+{x}+{y}")
            } else {
                String::new()
            },
        ));
        // (Where compute shaders draw, textureGather does too.)
        let mut shaders = e.shaders(caps.compute);
        let (flip_x, flip_y) = e.frame_flips();
        if flip_x || flip_y {
            let axis = |on: bool, a: &str| {
                if on {
                    format!("1.0 - HOOKED_pos.{a}")
                } else {
                    format!("HOOKED_pos.{a}")
                }
            };
            let code = include_str!("../shaders/flip.glsl")
                .replace("FLIP_X", &axis(flip_x, "x"))
                .replace("FLIP_Y", &axis(flip_y, "y"));
            // (First: what follows works on what is seen.)
            shaders.insert(
                0,
                Shader {
                    name: format!("flip-{}{}.glsl", flip_x as u8, flip_y as u8),
                    code,
                },
            );
        }
        Playback {
            props,
            shaders,
            vf: if vf.is_empty() {
                vf
            } else {
                format!("@viddy:lavfi=[{vf}]")
            },
        }
    }

    /// What is applied: everything, or switched off only what mends.
    fn applied(&self) -> Enhancements {
        if self.enabled {
            *self
        } else {
            Enhancements {
                deinterlace: self.deinterlace,
                turned: self.turned,
                hdr: self.hdr,
                ..Enhancements::default()
            }
        }
    }

    /// For mpv, which takes it for the frame before it is turned.
    fn aspect_override(&self) -> String {
        match self.aspect.ratio() {
            Some(r) if self.turn() % 180 == 90 => format!("{:.6}", 1.0 / r),
            Some(r) => format!("{r:.6}"),
            None => "-1".into(),
        }
    }

    /// The screen's brightness HDR is fitted to, in nits (203 is usual): the
    /// less of it mpv is told of, the brighter the picture.
    fn target_peak(&self) -> String {
        if !self.hdr || self.hdr_brightness == 0.0 {
            return "auto".into();
        }
        format!("{:.0}", 203.0 * 2f32.powf(-self.hdr_brightness / 100.0))
    }

    /// The sound's filters, for one with `channels` of them; "" for none.
    pub fn sound_filters(&self, channels: u32) -> String {
        let e = self.applied();
        let mut out = Vec::new();
        if e.hiss > 0.0 {
            out.push(format!("afftdn=nr={:.1}:nf=-40:tn=1", 1.0 + e.hiss * 0.29));
        }
        let eq = if e.eq_on { e.eq } else { [0.0; 10] };
        for (i, &gain) in eq.iter().enumerate() {
            if gain != 0.0 {
                out.push(format!("equalizer=f={}:t=o:w=1:g={gain:.0}", EQ_BANDS[i]));
            }
        }
        if e.dialogue > 0.0 {
            let d = e.dialogue / 100.0;
            if channels >= 6 {
                // The voices are in the middle speaker: it up, the rest a
                // little down.
                let side = 1.0 - 0.3 * d;
                out.push("aformat=channel_layouts=5.1".into());
                out.push(format!(
                    "pan=5.1|c0={side:.2}*c0|c1={side:.2}*c1|c2={:.2}*c2|c3={side:.2}*c3|c4={side:.2}*c4|c5={side:.2}*c5",
                    1.0 + d
                ));
            } else {
                // They are what both ears get alike.
                out.push("aformat=channel_layouts=stereo".into());
                out.push(format!(
                    "stereotools=mlev={:.2}:slev={:.2}",
                    1.0 + 0.6 * d,
                    1.0 - 0.5 * d
                ));
            }
            out.push(format!("equalizer=f=2500:t=o:w=2:g={:.1}", 5.0 * d));
        }
        if e.night > 0.0 {
            let n = e.night / 100.0;
            out.push(format!(
                "acompressor=threshold={:.4}:ratio={:.1}:attack=20:release=300:makeup={:.2}",
                10f32.powf((-14.0 - 20.0 * n) / 20.0),
                2.0 + 6.0 * n,
                1.0 + 2.5 * n
            ));
        }
        if e.dialogue > 0.0 || e.night > 0.0 || eq.iter().any(|&g| g > 0.0) {
            // (What was raised must not clip.)
            out.push("alimiter=limit=0.95:level=0".into());
        }
        out.join(",")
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
        let mut e = self.applied();
        // (An export's frames come turned already, as the file says.)
        e.turned = 0;
        if e.upscale_height == 0 {
            // (There is time.)
            e.upscale_height = UPSCALE_EXPORT;
        }
        let mut out = e.field_filters(video);
        let video = &e.deinterlaced(video);
        let mut shape = *video;
        if e.cropped() {
            let (w, h, x, y) = e.in_the_frame().crop_rect(video.width, video.height);
            out.push(format!("crop={w}:{h}:{x}:{y}"));
            (shape.width, shape.height) = (w, h);
        }
        match e.rotate {
            90 => out.push("transpose=clock".into()),
            180 => out.push("hflip,vflip".into()),
            270 => out.push("transpose=cclock".into()),
            _ => {}
        }
        if e.rotate % 180 == 90 {
            (shape.width, shape.height) = (shape.height, shape.width);
        }
        if e.flip_h {
            out.push("hflip".into());
        }
        if e.flip_v {
            out.push("vflip".into());
        }
        out.extend(e.repair_filters());
        out.extend(e.upscale_filters(&shape, caps));
        if let Some((w, h)) = e.redrawn(&shape, caps) {
            (shape.width, shape.height) = (w, h);
        }
        out.extend(e.interpolation_filters(&shape, caps));
        let (w, h) = size;
        let format = if ten_bit { "yuv420p10le" } else { "yuv420p" };
        // As mpv understands its -100..100.
        let brightness = e.brightness / 100.0;
        let contrast = (e.contrast + 100.0) / 100.0;
        let saturation = (e.saturation + 100.0) / 100.0;
        let gamma = (8f32.ln() * e.gamma / 100.0).exp();
        if let Some(shader) = gpu {
            let mut f = format!(
                "libplacebo=w={w}:h={h}:reset_sar=1:format={format}:upscaler=ewa_lanczos:\
                 brightness={brightness:.4}:contrast={contrast:.4}:saturation={saturation:.4}:\
                 gamma={gamma:.4}"
            );
            if e.deband > 0.0 {
                f += &format!(
                    ":deband=1:deband_iterations={}:deband_threshold={:.3}:deband_radius=16:deband_grain=0",
                    e.deband_iterations(),
                    e.deband_threshold() / 16.384
                );
            }
            if !e.shaders(true).is_empty() || e.own > 0 {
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
        if e.warmth != 0.0 {
            let [r, g, b] = e.gains();
            out.push(format!("colorchannelmixer=rr={r:.4}:gg={g:.4}:bb={b:.4}"));
        }
        if e.vibrance != 0.0 {
            out.push(format!("vibrance=intensity={:.3}", e.vibrance / 100.0));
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

    /// The shaders of an export, as one file; `own` are those from your folder.
    pub fn export_shader(&self, own: &[Shader]) -> String {
        if !self.enabled {
            return String::new();
        }
        // (libplacebo, by Vulkan.)
        let mut shaders = self.shaders(true);
        add_own(&mut shaders, own);
        shaders
            .into_iter()
            .map(|s| s.code + "\n")
            .collect::<String>()
    }
}

/// Puts your own shaders in their place: after all but the looks, which are
/// the screens they are seen on.
pub fn add_own(shaders: &mut Vec<Shader>, own: &[Shader]) {
    let at = shaders.iter().position(|s| s.name.starts_with("look-"));
    let at = at.unwrap_or(shaders.len());
    shaders.splice(at..at, own.iter().cloned());
}

/// A slider's value as it reads: "40", "+12", "10 %".
pub fn value_label(id: &str, v: f32) -> String {
    match id {
        id if id.starts_with("crop") => format!("{v:.0} %"),
        id if id.starts_with("eq-") && v > 0.0 => format!("+{v:.0} dB"),
        id if id.starts_with("eq-") && v < 0.0 => format!("−{:.0} dB", -v),
        id if id.starts_with("eq-") => "0 dB".into(),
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
/// No side of a video that plays is longer than this.
const LARGEST: u32 = 1 << 16;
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
    fn a_video_of_any_claimed_size() {
        let e = Enhancements {
            upscaler: Upscaler::EsrganFilm,
            interpolation: Interpolation::Motion,
            interpolation_height: 480,
            crop_top: 10.0,
            ..Enhancements::default()
        };
        let caps = Caps {
            filters: true,
            motion: true,
            esrgan: true,
            ..Caps::default()
        };
        for (width, height) in [(u32::MAX, 8), (u32::MAX, u32::MAX), (8, u32::MAX)] {
            let v = VideoShape {
                width,
                height,
                fps: 25.0,
                interlaced: false,
            };
            assert_eq!(e.redrawn(&v, caps), None);
            e.playback(&v, caps);
            e.export_filters(&v, (640, 360), caps, None, false);
        }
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
        for (id, _, lo, hi, _) in SLIDERS {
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
            let compute = u.shader(true).is_some_and(|s| s.contains("//!COMPUTE"));
            assert_eq!(compute, u.computes());
            assert_eq!(has(Caps::default()), has(FULL) && !compute);
        }
    }

    #[test]
    fn shaders_work_from_where_they_say() {
        for (u, gather) in Upscaler::ALL.iter().flat_map(|&u| [(u, false), (u, true)]) {
            let Some(code) = u.shader(gather) else {
                continue;
            };
            for when in code.lines().filter(|l| l.starts_with("//!WHEN")) {
                assert!(
                    when.contains(&Upscaler::WORKS_FROM.to_string()),
                    "{u:?}: {when}"
                );
            }
        }
    }

    #[test]
    fn the_list_is_in_order() {
        // (The interfaces find the one chosen by its number.)
        for (i, u) in Upscaler::ALL.iter().enumerate() {
            assert_eq!(*u as usize, i);
        }
    }

    #[test]
    fn nnedi3_in_the_form_that_runs_here() {
        for u in [Upscaler::Nnedi3, Upscaler::Nnedi3Hq] {
            let e = Enhancements {
                upscaler: u,
                ..Default::default()
            };
            // (Phones have neither compute shaders nor, for certain,
            // textureGather.)
            let code = |compute| {
                let caps = Caps { compute, ..FULL };
                let p = e.playback(&HD, caps);
                assert_eq!(p.shaders.len(), 1);
                p.shaders[0].code.clone()
            };
            assert!(!code(false).contains("textureGatherOffset"));
            assert!(code(false).contains("precision highp float;"));
            assert!(code(true).contains("textureGatherOffset"));
        }
    }

    #[test]
    fn says_what_is_cropped() {
        let mut e = Enhancements::default();
        assert_eq!(e.crop_summary(), "Off");
        e.set("crop-left", 5.0);
        e.set("crop-bottom", 10.0);
        assert_eq!(e.crop_summary(), "Left 5 % · Bottom 10 %");
    }

    #[test]
    fn upscalers_by_family() {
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
    fn repairs_in_their_order() {
        let e = Enhancements {
            deblock: 100.0,
            denoise: 25.0,
            stabilize: 30.0,
            ..Default::default()
        };
        let vf = e.playback(&HD, FULL).vf;
        assert!(vf.starts_with("@viddy:lavfi=[deblock="), "{vf}");
        assert!(vf.ends_with("hqdn3d=4.00:3.00:6.00:4.50,deshake=rx=32:ry=32:edge=mirror]"));
    }

    #[test]
    fn film_gets_its_own_rate_back() {
        let tv = VideoShape {
            width: 720,
            height: 480,
            fps: 29.97,
            interlaced: true,
        };
        let e = Enhancements {
            ivtc: true,
            ..Default::default()
        };
        let vf = e.playback(&tv, FULL).vf;
        assert!(
            vf.contains("fieldmatch") && vf.ends_with("decimate]"),
            "{vf}"
        );
        assert!((e.deinterlaced(&tv).fps - 23.976).abs() < 0.001);
        // Not of other rates.
        assert!(e.playback(&HD, FULL).vf.is_empty());
    }

    #[test]
    fn turned_and_mirrored() {
        let mut e = Enhancements {
            flip_h: true,
            crop_left: 10.0,
            aspect: Aspect::Old,
            ..Default::default()
        };
        let p = e.playback(&HD, FULL);
        assert!(p.shaders[0]
            .code
            .contains("1.0 - HOOKED_pos.x, HOOKED_pos.y"));
        assert_eq!(prop(&p, "video-crop"), "1728x1080+0+0");
        assert_eq!(prop(&p, "video-aspect-override"), "1.333333");
        // On its side, what is mirrored of the frame is the other axis.
        e.turned = 90;
        let p = e.playback(&HD, FULL);
        assert!(p.shaders[0]
            .code
            .contains("HOOKED_pos.x, 1.0 - HOOKED_pos.y"));
        assert_eq!(prop(&p, "video-aspect-override"), "0.750000");
        e.rotate = 90;
        assert_eq!(e.turn(), 180);
        assert_eq!(prop(&e.playback(&HD, FULL), "video-rotate"), "90");
        let out = e.export_filters(&HD, (1080, 1728), FULL, None, false);
        assert_eq!(
            out[..3],
            // (Turned here, "left" is what mirrors top with bottom.)
            ["crop=1728:1080:192:0", "transpose=clock", "hflip"]
        );
        // An export cuts the side that playing cuts.
        let mut m = Enhancements {
            flip_h: true,
            crop_left: 10.0,
            ..Default::default()
        };
        let cut =
            |m: &Enhancements| m.export_filters(&HD, (1728, 1080), FULL, None, false)[0].clone();
        assert_eq!(prop(&m.playback(&HD, FULL), "video-crop"), "1728x1080+0+0");
        assert_eq!(cut(&m), "crop=1728:1080:0:0");
        // Bars that were found are cut where they are.
        m.auto_crop = true;
        assert_eq!(
            prop(&m.playback(&HD, FULL), "video-crop"),
            "1728x1080+192+0"
        );
        assert_eq!(cut(&m), "crop=1728:1080:192:0");
        e.enabled = false;
        assert_eq!(prop(&e.playback(&HD, FULL), "video-rotate"), "0");
    }

    #[test]
    fn colors_and_hdr() {
        let mut e = Enhancements {
            warmth: 100.0,
            vibrance: 50.0,
            hdr_brightness: 100.0,
            tone_curve: ToneCurve::Hable,
            ..Default::default()
        };
        let p = e.playback(&HD, FULL);
        assert!(!p.shaders[0].code.contains("GAIN"));
        assert!(!p.shaders[0].code.contains("float(VIBRANCE)"));
        assert_eq!(prop(&p, "tone-mapping"), "hable");
        // Only an HDR video has its brightness moved.
        assert_eq!(prop(&p, "target-peak"), "auto");
        e.hdr = true;
        assert_eq!(prop(&e.playback(&HD, FULL), "target-peak"), "102");
        let out = e.export_filters(&HD, (1920, 1080), FULL, None, false);
        assert!(out
            .iter()
            .any(|f| f.starts_with("colorchannelmixer=rr=1.0000:gg=0.8500")));
        assert!(out.iter().any(|f| f == "vibrance=intensity=0.500"));
        assert_eq!(e.for_export().tone_curve, ToneCurve::Auto);
    }

    #[test]
    fn an_equalizer_that_is_off_is_not_heard() {
        // (As it is at first.)
        let mut e = Enhancements::default();
        e.set("eq-0", 6.0);
        assert!(!e.effects_on());
        e.eq_on = true;
        assert!(e.effects_on() && e.sound_filters(2).contains("equalizer"));
        e.eq_on = false;
        assert!(!e.effects_on() && e.effects().is_empty());
        assert_eq!(e.sound_filters(2), "");
        assert_eq!(e.get("eq-0"), 6.0);
    }

    #[test]
    fn sound_filters_as_chosen() {
        let mut e = Enhancements::default();
        assert_eq!(e.sound_filters(2), "");
        e.eq_on = true;
        e.set("eq-9", -3.0);
        assert_eq!(e.sound_filters(2), "equalizer=f=16000:t=o:w=1:g=-3");
        e.dialogue = 50.0;
        e.night = 50.0;
        e.hiss = 50.0;
        let two = e.sound_filters(2);
        assert!(
            two.starts_with("afftdn=") && two.contains("stereotools="),
            "{two}"
        );
        assert!(two.ends_with("alimiter=limit=0.95:level=0"));
        assert!(e.sound_filters(6).contains("pan=5.1|"));
        e.enabled = false;
        assert_eq!(e.sound_filters(2), "");
        e.enabled = true;
        e.reset_effects();
        assert_eq!(e, Enhancements::default());
    }

    #[test]
    fn looks_stack_and_come_last() {
        let mut e = Enhancements {
            noise: 10.0,
            upscaler: Upscaler::Fsr1,
            crt: true,
            lcd: true,
            vhs: true,
            ..Default::default()
        };
        let p = e.playback(&HD, FULL);
        let names: Vec<&str> = p.shaders.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names[2..],
            ["look-vhs.glsl", "look-lcd-240.glsl", "look-crt-240-1.glsl"]
        );
        // Nothing is left to be filled in.
        assert!(p
            .shaders
            .iter()
            .all(|s| !s.code.contains("LINES)") && !s.code.contains("#if CURVED")));
        // Each form of a look has a file of its own.
        (e.curved, e.look_lines) = (false, 480);
        let p = e.playback(&HD, FULL);
        assert_eq!(p.shaders[4].name, "look-crt-480-0.glsl");
        assert!(p.shaders[4].code.contains("480.0"));
        (e.own, e.preset) = (1, true);
        assert_eq!(
            e.effects(),
            [
                "Noise 10",
                "CRT look",
                "LCD grid look",
                "VHS look",
                "RetroArch look",
                "1 mpv shader"
            ]
        );
        let own = Shader {
            name: "own-1.glsl".into(),
            code: "// mine\n".into(),
        };
        let all = e.export_shader(std::slice::from_ref(&own));
        assert!(all.find("// mine").unwrap() < all.find("Viddy VHS look").unwrap());
        // The looks are not the effects': they stay when those are reset.
        assert!(e.shaders_on());
        e.reset_effects();
        assert!(e.crt && e.lcd && e.vhs && e.preset && e.own == 1);
        assert!(e.shaders_on() && !e.effects_on() && e.noise == 0.0);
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
        assert!(!e.export_shader(&[]).contains("AMOUNT"));
    }

    #[test]
    fn says_what_is_on() {
        let mut e = Enhancements {
            interpolation: Interpolation::Rife,
            gamma: -5.0,
            ..Default::default()
        };
        assert_eq!(e.summary(), "Gamma −5 · RIFE (AI) 2×");
        e.enabled = false;
        assert_eq!(e.summary(), "");
    }

    #[test]
    fn paths_in_filters() {
        assert_eq!(escape("/tmp/a b:c"), "/tmp/a b\\\\:c");
    }
}
