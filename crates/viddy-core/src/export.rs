//! Exporting what is open: into another container as it is (a remux: quick,
//! nothing lost), or re-encoded with the enhancements that are on.

use crate::enhance::{Caps, Enhancements, Interpolation, Shader, VideoShape};
use crate::probe::{Probe, Stream};
use crate::process::{self, Cancel};
use crate::tools;
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Where the video comes from: a file or an address, with a second one when
/// the sound is on its own (as on YouTube), and what the server wants to see.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Source {
    pub url: String,
    pub audio: Option<String>,
    pub headers: Vec<(String, String)>,
    /// Set-Cookie lines.
    pub cookies: Vec<String>,
}

impl Source {
    pub fn file(path: &Path) -> Source {
        Source {
            url: crate::files::url(path),
            ..Source::default()
        }
    }

    pub fn remote(&self) -> bool {
        crate::formats::is_url(&self.url)
    }

    /// FFmpeg's options for each input.
    pub fn input_options(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.remote() {
            return out;
        }
        if !self.headers.is_empty() {
            let h: String = self
                .headers
                .iter()
                .map(|(k, v)| format!("{k}: {v}\r\n"))
                .collect();
            out.extend(["-headers".into(), h]);
        }
        if !self.cookies.is_empty() {
            out.extend(["-cookies".into(), self.cookies.join("\n")]);
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    Mp4,
    Mkv,
    Mov,
    Webm,
    Mp3,
    M4a,
    Opus,
    Flac,
    Wav,
}

impl Container {
    pub const ALL: [Container; 9] = [
        Container::Mp4,
        Container::Mkv,
        Container::Mov,
        Container::Webm,
        Container::Mp3,
        Container::M4a,
        Container::Opus,
        Container::Flac,
        Container::Wav,
    ];
    pub fn ext(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::Mkv => "mkv",
            Container::Mov => "mov",
            Container::Webm => "webm",
            Container::Mp3 => "mp3",
            Container::M4a => "m4a",
            Container::Opus => "opus",
            Container::Flac => "flac",
            Container::Wav => "wav",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Container::Mp4 => "MP4 (plays everywhere)",
            Container::Mkv => "MKV (holds anything)",
            Container::Mov => "MOV (QuickTime)",
            Container::Webm => "WebM (for the web)",
            Container::Mp3 => "MP3 (sound only)",
            Container::M4a => "M4A (sound only)",
            Container::Opus => "Opus (sound only)",
            Container::Flac => "FLAC (sound only)",
            Container::Wav => "WAV (sound only)",
        }
    }
    pub fn audio_only(self) -> bool {
        !matches!(
            self,
            Container::Mp4 | Container::Mkv | Container::Mov | Container::Webm
        )
    }

    /// Whether a stream can go in as it is.
    pub fn holds(self, kind: &str, codec: &str) -> bool {
        let list: &[&str] = match (self, kind) {
            (Container::Mkv, _) => return codec != "mov_text",
            (Container::Mp4, "video") => &[
                "h264",
                "hevc",
                "av1",
                "vp9",
                "mpeg4",
                "mpeg2video",
                "mpeg1video",
                "vvc",
                "mjpeg",
            ],
            (Container::Mp4, "audio") => &[
                "aac", "mp3", "mp2", "ac3", "eac3", "opus", "flac", "alac", "dts", "truehd",
            ],
            (Container::Mov, "video") => &[
                "h264",
                "hevc",
                "av1",
                "mpeg4",
                "mpeg2video",
                "mjpeg",
                "prores",
                "dnxhd",
            ],
            (Container::Mov, "audio") => &[
                "aac",
                "mp3",
                "ac3",
                "eac3",
                "alac",
                "pcm_s16le",
                "pcm_s24le",
            ],
            (Container::Webm, "video") => &["vp8", "vp9", "av1"],
            (Container::Webm, "audio") => &["opus", "vorbis"],
            (Container::Mp3, "audio") => &["mp3"],
            (Container::M4a, "audio") => &["aac", "alac"],
            (Container::Opus, "audio") => &["opus"],
            (Container::Flac, "audio") => &["flac"],
            (Container::Wav, "audio") => &["pcm_s16le", "pcm_s24le", "pcm_s32le", "pcm_f32le"],
            _ => &[],
        };
        list.contains(&codec)
    }

    /// The subtitle codec text subtitles become in it.
    fn text_subs(self) -> Option<&'static str> {
        match self {
            Container::Mp4 | Container::Mov => Some("mov_text"),
            Container::Webm => Some("webvtt"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoCodec {
    H264,
    Hevc,
    Av1,
    Vp9,
}

impl VideoCodec {
    pub const ALL: [VideoCodec; 4] = [
        VideoCodec::H264,
        VideoCodec::Hevc,
        VideoCodec::Av1,
        VideoCodec::Vp9,
    ];
    pub fn label(self) -> &'static str {
        match self {
            VideoCodec::H264 => "H.264 (plays everywhere)",
            VideoCodec::Hevc => "H.265 (smaller)",
            VideoCodec::Av1 => "AV1 (smallest)",
            VideoCodec::Vp9 => "VP9",
        }
    }
    fn name(self) -> &'static str {
        match self {
            VideoCodec::H264 => "h264",
            VideoCodec::Hevc => "hevc",
            VideoCodec::Av1 => "av1",
            VideoCodec::Vp9 => "vp9",
        }
    }
    /// Encoders in the graphics card, best first; then in software.
    fn encoders(self) -> (&'static [&'static str], &'static str) {
        match self {
            VideoCodec::H264 => (
                &[
                    "h264_nvenc",
                    "h264_vaapi",
                    "h264_qsv",
                    "h264_amf",
                    "h264_mediacodec",
                ],
                "libx264",
            ),
            VideoCodec::Hevc => (
                &[
                    "hevc_nvenc",
                    "hevc_vaapi",
                    "hevc_qsv",
                    "hevc_amf",
                    "hevc_mediacodec",
                ],
                "libx265",
            ),
            VideoCodec::Av1 => (
                &[
                    "av1_nvenc",
                    "av1_vaapi",
                    "av1_qsv",
                    "av1_amf",
                    "av1_mediacodec",
                ],
                "libsvtav1",
            ),
            VideoCodec::Vp9 => (&["vp9_vaapi", "vp9_qsv"], "libvpx-vp9"),
        }
    }
}

pub const QUALITIES: [&str; 4] = ["Small file", "Balanced", "High", "Nearly lossless"];

/// The heights offered (0: the video's own).
pub const HEIGHTS: [u32; 7] = [0, 480, 720, 1080, 1440, 2160, 4320];

#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub source: Source,
    pub output: PathBuf,
    pub container: Container,
    /// None: a remux, nothing re-encoded.
    pub encode: Option<Encode>,
    /// Only from here to there, in seconds.
    pub range: Option<(f64, f64)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Encode {
    pub codec: VideoCodec,
    /// Into `QUALITIES`.
    pub quality: usize,
    pub hardware: bool,
    /// 0: the video's own.
    pub height: u32,
    pub enhancements: Enhancements,
    /// Your own shaders that are on.
    pub own_shaders: Vec<Shader>,
    /// The player saw that the video is interlaced (not every file says so).
    pub interlaced: bool,
    pub speed: f64,
    /// In semitones.
    pub pitch: i32,
    pub caps: Caps,
}

impl Encode {
    /// The video that goes in.
    pub(crate) fn shape(&self, v: &Stream) -> VideoShape {
        let mut s = v.shape();
        s.interlaced |= self.interlaced;
        s
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Progress {
    /// 0..1, or below 0 when not known.
    pub fraction: f32,
    /// Seconds of video done for each second gone.
    pub speed: f32,
    /// Seconds left, 0 when not known.
    pub left: f32,
}

/// Why the streams can't just be copied into the container, if so.
pub fn remux_problem(p: &Probe, to: Container) -> Option<String> {
    if to.audio_only() {
        let a = p.of("audio").next()?;
        if p.of("audio").next().is_none() || !to.holds("audio", &a.codec) {
            return Some(format!(
                "{} sound can't go into {} as it is: re-encode it instead",
                a.codec.to_uppercase(),
                to.ext().to_uppercase()
            ));
        }
        return None;
    }
    p.streams
        .iter()
        .filter(|s| !s.cover && matches!(s.kind.as_str(), "video" | "audio"))
        .find(|s| !to.holds(&s.kind, &s.codec))
        .map(|s| {
            format!(
                "{} {} can't go into {} as it is: choose MKV, or re-encode",
                s.codec.to_uppercase(),
                if s.kind == "video" { "video" } else { "sound" },
                to.ext().to_uppercase()
            )
        })
}

/// A name for the export beside nothing it would overwrite.
pub fn free_name(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let stem: String = stem
        .chars()
        .map(|c| {
            if "/\\:*?\"<>|\0\n\r".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    // (File systems stop at 255 bytes.)
    let mut stem = stem.trim().trim_start_matches('.').to_string();
    while stem.len() > 200 {
        stem.pop();
    }
    if stem.is_empty() {
        stem = "video".into();
    }
    let mut p = dir.join(format!("{stem}.{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{stem} ({n}).{ext}"));
        n += 1;
    }
    p
}

/// The size a re-encoded video comes out at.
pub fn output_size(e: &Encode, v: &VideoShape, sar: f64) -> (u32, u32) {
    let x = &e.enhancements;
    // (As tall as a script makes it, if one is on.)
    let v = &x.exported(v);
    let ((mut w, mut h), mut sar) = if x.enabled {
        let (w, h, _, _) = x.crop_rect(v.width, v.height);
        // (The shape chosen is the whole picture's, as shown.)
        let sar = x.aspect.ratio().map_or(sar, |r| {
            let (w, h) = (v.width.max(1) as f64, v.height.max(1) as f64);
            if x.rotate % 180 == 90 {
                1.0 / (r * w / h)
            } else {
                r * h / w
            }
        });
        ((w, h), sar)
    } else {
        ((v.width, v.height), sar)
    };
    if x.enabled && x.rotate % 180 == 90 {
        (w, h) = (h, w);
        sar = 1.0 / sar;
    }
    // (A broken file may claim pixels of any shape.)
    let even = |x: f64| ((x / 2.0).round() as u32).saturating_mul(2).max(2);
    let height = if e.height > 0 {
        e.height as f64
    } else {
        h as f64
    };
    let width = height * (w as f64 * sar) / h.max(1) as f64;
    (even(width), even(height))
}

/// The frames a second it comes out with, about.
pub(crate) fn output_fps(e: &Encode, v: &VideoShape) -> f64 {
    let x = &e.enhancements;
    let fps = x.exported(v).fps;
    let more = if x.enabled && x.interpolation != Default::default() {
        x.factor as f64
    } else {
        1.0
    };
    fps.max(1.0) * more * e.speed
}

static HW: Mutex<Vec<(&'static str, bool)>> = Mutex::new(Vec::new());

/// Whether an encoder works here: it encodes a few frames to find out.
fn encoder_works(name: &'static str) -> bool {
    if let Some((_, ok)) = HW.lock().unwrap().iter().find(|(n, _)| *n == name) {
        return *ok;
    }
    let ok = tools::get().ffmpeg.is_some_and(|t| {
        let mut c = t.command();
        c.args(["-v", "error", "-nostdin"]);
        if name.ends_with("_vaapi") {
            c.args(["-vaapi_device", "/dev/dri/renderD128"]);
        }
        c.args(["-f", "lavfi", "-i", "color=black:s=640x360:r=30:d=0.2"]);
        if name.ends_with("_vaapi") {
            c.args(["-vf", "format=nv12,hwupload"]);
        } else {
            c.args(["-pix_fmt", "yuv420p"]);
        }
        c.args(["-c:v", name, "-f", "null", "-"]);
        c.output().is_ok_and(|o| o.status.success())
    });
    HW.lock().unwrap().push((name, ok));
    ok
}

/// Whether FFmpeg can run libplacebo here: it needs a Vulkan driver, and to
/// have been built with it (Android's was not).
pub fn gpu_filters_work() -> bool {
    static WORKS: Mutex<Option<bool>> = Mutex::new(None);
    let mut w = WORKS.lock().unwrap();
    *w.get_or_insert_with(|| {
        tools::get().ffmpeg.is_some_and(|t| {
            let mut c = t.command();
            c.args(["-v", "error", "-nostdin", "-f", "lavfi", "-i"]);
            c.args(["color=gray:s=64x64:d=0.04", "-vf", "libplacebo=w=128:h=128"]);
            c.args(["-frames:v", "1", "-f", "null", "-"]);
            process::try_out(c, TRY)
                .inspect_err(|e| log::info!("no libplacebo in FFmpeg: {e}"))
                .is_ok()
        })
    })
}

/// A driver may have to start first; one that hangs is not waited for.
const TRY: std::time::Duration = std::time::Duration::from_secs(20);

/// Whether the system's FFmpeg can run the RIFE filter: not every one is built
/// with frei0r. If not, why. (Where the filter is, `FREI0R_PATH` says.)
pub fn rife_works() -> Result<(), String> {
    filter_works(tools::get().ffmpeg, "viddy_rife:filter_params=2|n")
}

/// The same for the motion filter.
pub fn motion_works() -> Result<(), String> {
    motion_works_in(tools::get().ffmpeg)
}

/// The same with this FFmpeg.
pub fn motion_works_in(ffmpeg: Option<tools::Tool>) -> Result<(), String> {
    filter_works(ffmpeg, "libviddy_motion:filter_params=2|10")
}

/// The same for the one that runs VapourSynth scripts.
pub fn vapoursynth_works() -> Result<(), String> {
    filter_works(tools::get().ffmpeg, "viddy_vapoursynth")
}

/// Whether exports have the motion filter where the player has it: Android's
/// take another FFmpeg for that, if it runs.
pub fn motion_exports() -> bool {
    !cfg!(target_os = "android") || tools::get().ffmpeg_motion.is_some()
}

fn filter_works(ffmpeg: Option<tools::Tool>, filter: &str) -> Result<(), String> {
    let t = ffmpeg.ok_or("there is no FFmpeg")?;
    let mut c = t.command();
    c.args(["-v", "error", "-nostdin", "-f", "lavfi", "-i"]);
    c.args(["color=gray:s=64x64:d=0.04", "-vf"]);
    c.arg(format!("frei0r=filter_name={filter}"));
    c.args(["-frames:v", "1", "-f", "null", "-"]);
    process::try_out(c, TRY)
}

/// What makes of Dolby Vision without a usual picture in it (profile 5, whose
/// colours are its own) one that is HDR10: libplacebo, on the GPU.
pub const DOLBY_VISION: &str = "libplacebo=format=yuv420p10:colorspace=bt2020nc:\
     color_primaries=bt2020:color_trc=smpte2084:range=tv";

/// ffmpeg's arguments for a job, after its general ones.
pub(crate) fn arguments(
    job: &Job,
    p: &Probe,
    encoder: &str,
    gpu: Option<&Path>,
    dest: &Path,
) -> Result<Vec<String>> {
    let mut a: Vec<String> = Vec::new();
    let mut push = |s: &[&str]| a.extend(s.iter().map(|s| s.to_string()));
    let video = p.video().filter(|_| !job.container.audio_only());
    let encode = job.encode.as_ref();
    if encoder.ends_with("_vaapi") && video.is_some() {
        push(&["-vaapi_device", "/dev/dri/renderD128"]);
    }
    let options = job.source.input_options();
    let options: Vec<&str> = options.iter().map(String::as_str).collect();
    for url in [Some(&job.source.url), job.source.audio.as_ref()]
        .into_iter()
        .flatten()
    {
        if let Some((from, to)) = job.range {
            push(&[
                "-ss",
                &format!("{from:.3}"),
                "-t",
                &format!("{:.3}", to - from),
            ]);
        }
        if encode.is_some() && video.is_some() {
            push(&["-hwaccel", "auto"]);
        }
        push(&options);
        push(&["-i", url]);
    }
    let sound = if job.source.audio.is_some() {
        "1:a"
    } else {
        "0:a"
    };

    if let Some(v) = video {
        push(&["-map", &format!("0:{}", v.index)]);
        match encode {
            None => push(&["-c:v", "copy"]),
            Some(e) => {
                let ten = v.ten_bit && !matches!(e.codec, VideoCodec::H264);
                let shape = e.shape(v);
                let size = output_size(e, &shape, v.sar);
                let mut f = Vec::new();
                if v.own_colours {
                    f.push(DOLBY_VISION.to_string());
                }
                f.extend(
                    e.enhancements
                        .export_filters(&shape, size, e.caps, gpu, ten),
                );
                if e.enhancements.enabled && e.enhancements.aspect.ratio().is_some() {
                    // (The pixels are square now.)
                    f.push("setsar=1".into());
                }
                if e.speed != 1.0 {
                    f.push(format!("setpts=PTS/{:.4}", e.speed));
                }
                if encoder.ends_with("_vaapi") {
                    f.push(format!(
                        "format={},hwupload",
                        if ten { "p010" } else { "nv12" }
                    ));
                }
                push(&["-vf", &f.join(","), "-c:v", encoder]);
                let fps = output_fps(e, &shape);
                let q = quality_arguments(e, encoder, size, fps);
                push(&q.iter().map(String::as_str).collect::<Vec<_>>());
                if e.codec == VideoCodec::Hevc
                    && matches!(job.container, Container::Mp4 | Container::Mov)
                {
                    // The tag Apple's players look for.
                    push(&["-tag:v", "hvc1"]);
                }
            }
        }
    } else if !job.container.audio_only() && p.of("audio").next().is_none() {
        bail!("there is no video or sound in it");
    }

    // Every sound track, but only one where the file holds just sound.
    let retimed = encode.is_some_and(|e| e.speed != 1.0 || e.pitch != 0);
    let channels = p.of("audio").next().map_or(2, |a| a.channels);
    let effects = encode.map_or_else(String::new, |e| e.enhancements.sound_filters(channels));
    if p.of("audio").next().is_some() || job.source.audio.is_some() {
        push(&[
            "-map",
            &format!(
                "{sound}{}?",
                if job.container.audio_only() { ":0" } else { "" }
            ),
        ]);
        let fits = job.source.audio.is_none()
            && p.of("audio")
                .all(|s| job.container.holds("audio", &s.codec));
        if encode.is_none() || (fits && !retimed && effects.is_empty()) {
            push(&["-c:a", "copy"]);
        } else {
            push(match job.container {
                Container::Mp3 => &["-c:a", "libmp3lame", "-b:a", "256k"],
                Container::Opus | Container::Webm => &["-c:a", "libopus", "-b:a", "160k"],
                Container::Flac => &["-c:a", "flac"],
                Container::Wav => &["-c:a", "pcm_s16le"],
                _ => &["-c:a", "aac", "-b:a", "224k"],
            });
            let mut af = Vec::from_iter((!effects.is_empty()).then(|| effects.clone()));
            if let Some(e) = encode.filter(|_| retimed) {
                let pitch = 2f64.powf(e.pitch as f64 / 12.0);
                af.push(format!("rubberband=tempo={:.4}:pitch={pitch:.5}", e.speed));
            }
            if !af.is_empty() {
                push(&["-af", &af.join(",")]);
            }
        }
    }

    // Subtitles, where they fit; a changed speed would leave them behind.
    if video.is_some() && encode.is_none_or(|e| e.speed == 1.0) {
        for s in p.of("subtitle") {
            let picture = matches!(
                s.codec.as_str(),
                "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle" | "xsub"
            );
            if job.container.text_subs().is_none() || !picture {
                push(&["-map", &format!("0:{}", s.index)]);
            }
        }
        let codec = job.container.text_subs().unwrap_or(
            if p.of("subtitle").any(|s| s.codec == "mov_text") {
                "srt"
            } else {
                "copy"
            },
        );
        push(&["-c:s", codec]);
        if job.container == Container::Mkv && encode.is_none() {
            // Fonts and the like.
            push(&["-map", "0:t?", "-c:t", "copy"]);
        }
    }
    push(&[
        "-map_metadata",
        "0",
        "-map_chapters",
        if retimed { "-1" } else { "0" },
    ]);
    if matches!(
        job.container,
        Container::Mp4 | Container::Mov | Container::M4a
    ) {
        push(&["-movflags", "+faststart"]);
    }
    let format = match job.container {
        Container::Mkv => "matroska",
        Container::M4a => "ipod",
        c => c.ext(),
    };
    push(&["-max_muxing_queue_size", "4096", "-f", format]);
    a.push(dest.to_string_lossy().into_owned());
    Ok(a)
}

pub(crate) fn quality_arguments(
    e: &Encode,
    encoder: &str,
    size: (u32, u32),
    fps: f64,
) -> Vec<String> {
    let q = e.quality.min(3);
    let crf = match e.codec {
        VideoCodec::H264 => [26, 21, 17, 12],
        VideoCodec::Hevc => [28, 23, 19, 14],
        VideoCodec::Av1 => [40, 32, 25, 16],
        VideoCodec::Vp9 => [40, 32, 26, 18],
    }[q]
        .to_string();
    let v: Vec<&str> = match encoder {
        "libx264" | "libx265" => vec!["-crf", &crf, "-preset", "medium"],
        "libsvtav1" => vec!["-crf", &crf, "-preset", "7"],
        "libvpx-vp9" => vec!["-crf", &crf, "-b:v", "0", "-row-mt", "1", "-cpu-used", "3"],
        x if x.ends_with("_nvenc") => vec!["-rc", "vbr", "-cq", &crf, "-b:v", "0", "-preset", "p5"],
        x if x.ends_with("_vaapi") => vec!["-rc_mode", "CQP", "-global_quality", &crf],
        x if x.ends_with("_qsv") => vec!["-global_quality", &crf],
        x if x.ends_with("_amf") => vec!["-rc", "cqp", "-qp_i", &crf, "-qp_p", &crf],
        // These only know bitrates.
        _ => {
            let bits = [0.05, 0.09, 0.15, 0.25][q]
                * if e.codec == VideoCodec::H264 {
                    1.0
                } else {
                    0.65
                };
            let rate = (size.0 as f64 * size.1 as f64 * fps.min(120.0) * bits / 1000.0).max(500.0);
            return vec![
                "-b:v".into(),
                format!("{rate:.0}k"),
                "-g".into(),
                "120".into(),
            ];
        }
    };
    v.into_iter().map(String::from).collect()
}

/// How a job is done here: found out before it is.
pub(crate) struct Plan {
    pub(crate) encoder: &'static str,
    shader: Option<TempFile>,
    note: Option<String>,
}

impl Plan {
    pub(crate) fn new(job: &Job, p: &Probe) -> Result<Plan> {
        if let (None, Some(why)) = (&job.encode, remux_problem(p, job.container)) {
            bail!(why);
        }
        if job.container.audio_only()
            && p.of("audio").next().is_none()
            && job.source.audio.is_none()
        {
            bail!("there is no sound in it");
        }
        let mut plan = Plan {
            encoder: "",
            shader: None,
            note: None,
        };
        let (Some(e), Some(v)) = (
            &job.encode,
            p.video().filter(|_| !job.container.audio_only()),
        ) else {
            return Ok(plan);
        };
        if job.container == Container::Webm && !matches!(e.codec, VideoCodec::Av1 | VideoCodec::Vp9)
        {
            bail!("WebM holds AV1 or VP9 video: choose one of them");
        }
        if job.container == Container::Mov && e.codec == VideoCodec::Vp9 {
            bail!("MOV does not hold VP9 video: choose another");
        }
        if v.own_colours && !gpu_filters_work() {
            bail!("this Dolby Vision has colours of its own: making usual ones of them needs a graphics card with Vulkan");
        }
        if e.enhancements.lacks_script(&e.shape(v)) {
            bail!("the VapourSynth script has not been tried with this video: play it with the script on, then export it");
        }
        let (hardware, software) = e.codec.encoders();
        plan.encoder = hardware
            .iter()
            .copied()
            .find(|n| e.hardware && encoder_works(n))
            .unwrap_or(software);
        log::info!("encoding {} with {}", e.codec.name(), plan.encoder);
        if e.enhancements.active() {
            if gpu_filters_work() {
                let f = TempFile::new("glsl");
                std::fs::write(&f.0, e.enhancements.export_shader(&e.own_shaders))?;
                plan.shader = Some(f);
            } else if e.enhancements.enabled
                && (e.enhancements.crt
                    || e.enhancements.lcd
                    || e.enhancements.vhs
                    || e.enhancements.own > 0)
            {
                plan.note = Some(
                    "The shaders were left out: they need FFmpeg with Vulkan, which isn't available here"
                        .to_string(),
                );
            }
        }
        Ok(plan)
    }

    pub(crate) fn arguments(&self, job: &Job, p: &Probe, dest: &Path) -> Result<Vec<String>> {
        let shader = self.shader.as_ref().map(|f| f.0.as_path());
        arguments(job, p, self.encoder, shader, dest)
    }
}

/// Playing and the interface come first: ffmpeg can take a moment longer.
pub(crate) fn step_back(c: &mut std::process::Command) {
    #[cfg(unix)]
    unsafe {
        use std::os::unix::process::CommandExt;
        c.pre_exec(|| {
            libc::setpriority(libc::PRIO_PROCESS, 0, 10);
            Ok(())
        });
    }
    #[cfg(not(unix))]
    let _ = c;
}

/// Does the job. The file only gets its name once it is whole. Returns a
/// note worth telling, if any.
pub fn run(
    job: &Job,
    cancel: &Cancel,
    mut progress: impl FnMut(Progress),
) -> Result<Option<String>> {
    let tools = tools::get();
    let motion = job.encode.as_ref().is_some_and(|e| {
        e.enhancements.enabled
            && e.enhancements.interpolation == Interpolation::Motion
            && e.caps.motion
    });
    let ffmpeg = tools
        .ffmpeg_motion
        .filter(|_| motion)
        .or(tools.ffmpeg)
        .context("ffmpeg was not found")?;
    let p = crate::probe::probe(&job.source)?;
    let plan = Plan::new(job, &p)?;
    // (With our number: another Viddy may be making a file of this name.)
    let part = job.output.with_file_name(format!(
        ".{}.{}.part",
        job.output
            .file_name()
            .context("the file needs a name")?
            .to_string_lossy(),
        std::process::id()
    ));
    let guard = TempFile(part.clone());
    let args = plan.arguments(job, &p, &part)?;
    let mut c = ffmpeg.command();
    c.args([
        "-hide_banner",
        "-v",
        "error",
        "-nostdin",
        "-y",
        "-progress",
        "pipe:1",
        "-nostats",
    ]);
    c.args(&args);
    log::debug!("ffmpeg {}", args.join(" "));
    step_back(&mut c);
    let speed = job.encode.as_ref().map_or(1.0, |e| e.speed);
    let total = job.range.map_or(p.duration, |(a, b)| b - a) / speed;
    let mut now = Progress {
        fraction: if total > 0.0 { 0.0 } else { -1.0 },
        ..Progress::default()
    };
    let start = std::time::Instant::now();
    let done = process::run(c, cancel, |l| {
        if let Some(us) = l
            .strip_prefix("out_time_us=")
            .and_then(|v| v.parse::<f64>().ok())
        {
            let t = us / 1e6;
            if total > 0.0 && t > 0.0 {
                now.fraction = (t / total).clamp(0.0, 1.0) as f32;
                let gone = start.elapsed().as_secs_f32();
                now.left = gone * (1.0 - now.fraction) / now.fraction.max(1e-4);
                now.speed = t as f32 / gone.max(0.01);
            }
            progress(now);
        }
    })?;
    if done.cancelled {
        bail!("cancelled");
    }
    anyhow::ensure!(done.ok, "{}", process::reason(&done.errors));
    std::fs::rename(&part, &job.output)?;
    drop(guard);
    Ok(plan.note)
}

/// A file of ours, gone when this is.
pub(crate) struct TempFile(PathBuf);

impl TempFile {
    fn new(ext: &str) -> TempFile {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        TempFile(
            crate::settings::cache_dir().join(format!("export-{}-{n}.{ext}", std::process::id())),
        )
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enhance::Interpolation;
    use crate::probe::Stream;

    fn film() -> Probe {
        let s = |index, kind: &str, codec: &str| Stream {
            index,
            kind: kind.into(),
            codec: codec.into(),
            width: 1920,
            height: 1080,
            fps: 24.0,
            sar: 1.0,
            ..Stream::default()
        };
        Probe {
            duration: 60.0,
            format: "matroska".into(),
            streams: vec![
                s(0, "video", "h264"),
                s(1, "audio", "ac3"),
                s(2, "subtitle", "subrip"),
                s(3, "subtitle", "hdmv_pgs_subtitle"),
            ],
            ..Probe::default()
        }
    }

    fn job(container: Container, encode: Option<Encode>) -> Job {
        Job {
            source: Source::file(Path::new("/v/a.mkv")),
            output: "/v/b.mp4".into(),
            container,
            encode,
            range: None,
        }
    }

    fn encode() -> Encode {
        Encode {
            codec: VideoCodec::H264,
            quality: 1,
            hardware: false,
            height: 0,
            interlaced: false,
            enhancements: Enhancements::default(),
            own_shaders: Vec::new(),
            speed: 1.0,
            pitch: 0,
            caps: Caps {
                filters: true,
                motion: true,
                rife: true,
                esrgan: true,
                esrgan_speed: [0; 2],
                compute: true,
                dolby_vision: true,
                vapoursynth: true,
            },
        }
    }

    fn line(j: &Job, enc: &str) -> String {
        arguments(j, &film(), enc, None, Path::new("/v/b.part"))
            .unwrap()
            .join(" ")
    }

    #[test]
    fn remux_copies_what_fits() {
        let l = line(&job(Container::Mp4, None), "");
        assert!(l.contains("-map 0:0 -c:v copy -map 0:a? -c:a copy"), "{l}");
        // Text subtitles come along, pictures can't.
        assert!(
            l.contains("-map 0:2 -c:s mov_text") && !l.contains("0:3"),
            "{l}"
        );
        let l = line(&job(Container::Mkv, None), "");
        assert!(l.contains("-map 0:3 -c:s copy -map 0:t?"), "{l}");
        assert_eq!(remux_problem(&film(), Container::Mp4), None);
        assert!(remux_problem(&film(), Container::Webm)
            .unwrap()
            .contains("H264"));
        assert!(remux_problem(&film(), Container::Mp3).is_some());
    }

    #[test]
    fn encodes_with_the_enhancements() {
        let mut e = encode();
        e.enhancements.noise = 40.0;
        e.enhancements.interpolation = Interpolation::Rife;
        e.enhancements.crop_top = 10.0;
        e.speed = 1.5;
        let l = line(&job(Container::Mp4, Some(e)), "libx264");
        assert!(
            l.contains("crop=1920:972:0:108,fps=48.000000,frei0r="),
            "{l}"
        );
        assert!(
            l.contains("noise=c0s=") && l.contains("setpts=PTS/1.5000"),
            "{l}"
        );
        assert!(
            l.contains("rubberband=tempo=1.5000:pitch=1.00000") && !l.contains("-c:s"),
            "{l}"
        );
    }

    #[test]
    fn sizes() {
        let mut e = encode();
        let v = film().streams[0].shape();
        assert_eq!(output_size(&e, &v, 1.0), (1920, 1080));
        e.height = 2160;
        assert_eq!(output_size(&e, &v, 1.0), (3840, 2160));
        e.enhancements.crop_left = 25.0;
        assert_eq!(output_size(&e, &v, 1.0), (2880, 2160));
    }

    #[test]
    fn names() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(
            free_name(t.path(), "a/b?", "mp4"),
            t.path().join("a_b_.mp4")
        );
        std::fs::write(t.path().join("x.mp4"), "").unwrap();
        assert_eq!(free_name(t.path(), "x", "mp4"), t.path().join("x (2).mp4"));
    }
}
