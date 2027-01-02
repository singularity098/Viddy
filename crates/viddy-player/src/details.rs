//! All there is to tell of the video that plays, for the information shown
//! over it: the file, its video and sound, how it is played, and what Viddy
//! makes of it.

use crate::session::{fps_label, Session};
use viddy_core::enhance::{Deinterlace, Interpolation};
use viddy_core::{lang, time};

/// What belongs together, under a title.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub title: &'static str,
    /// Names and values.
    pub rows: Vec<(&'static str, String)>,
}

/// What of it changes all the time.
const ASKED: &[&str] = &[
    "file-size",
    "video-bitrate",
    "audio-bitrate",
    "video-params/pixelformat",
    "video-params/hw-pixelformat",
    "video-params/colormatrix",
    "video-params/primaries",
    "video-params/max-luma",
    "frame-drop-count",
    "decoder-frame-drop-count",
    "display-fps",
    "demuxer-via-network",
    "demuxer-cache-duration",
    "cache-speed",
    "audio-params/hr-channels",
    "audio-params/samplerate",
    "audio-codec",
    "current-ao",
];

impl Session {
    /// Has the player tell `details` anew: a moment later, after a `wake`.
    pub fn refresh_details(&self) {
        if self.player.state().open {
            self.player.ask(ASKED);
        }
    }

    pub fn details(&self) -> Vec<Section> {
        let s = self.player.state();
        if !s.open {
            return Vec::new();
        }
        let mut out = vec![("File", self.file_rows())];
        if s.has_video() && s.shape.height > 0 {
            out.push(("Video", self.video_rows()));
            out.push(("Playback", self.playback_rows()));
            out.push(("Enhancements", self.enhancement_rows()));
        }
        out.push(("Sound and subtitles", self.sound_rows()));
        out.into_iter()
            .map(|(title, mut rows)| {
                rows.retain(|r| !r.1.is_empty());
                Section { title, rows }
            })
            .filter(|s| !s.rows.is_empty())
            .collect()
    }

    fn told(&self, name: &str) -> Option<f64> {
        self.player.told(name).parse().ok()
    }

    fn file_rows(&self) -> Vec<(&'static str, String)> {
        let s = self.player.state();
        let size = self.told("file-size").filter(|b| *b > 0.0);
        let name = self.file().and_then(|p| p.file_name());
        let ext = self.file().and_then(|p| p.extension());
        let ext = ext.unwrap_or_default().to_string_lossy().to_lowercase();
        vec![
            (
                "Name",
                name.map_or_else(|| self.title(), |n| n.to_string_lossy().into_owned()),
            ),
            ("Container", container(self.player.format(), &ext)),
            ("Size", size.map_or(String::new(), |b| time::size(b as u64))),
            (
                "Length",
                if s.duration > 0.0 {
                    time::clock(s.duration)
                } else {
                    String::new()
                },
            ),
            (
                "Bitrate",
                size.filter(|_| s.duration > 0.0)
                    .map_or(String::new(), |b| bitrate(b * 8.0 / s.duration)),
            ),
            (
                "Chapter",
                s.chapter().map_or(String::new(), |i| self.chapter_label(i)),
            ),
        ]
    }

    fn video_rows(&self) -> Vec<(&'static str, String)> {
        let s = self.player.state();
        let profile = s.video().map_or("", |t| &t.profile);
        let format = ["video-params/hw-pixelformat", "video-params/pixelformat"]
            .map(|n| self.player.told(n))
            .into_iter()
            .find(|f| !f.is_empty())
            .map(pixel_format);
        let (sampling, bits) = format.unwrap_or_default();
        let mut colours: Vec<String> = Vec::new();
        for n in ["video-params/primaries", "video-params/colormatrix"] {
            let c = colour(self.player.told(n));
            if !c.is_empty() && !colours.contains(&c) {
                colours.push(c);
            }
        }
        colours.push(sampling);
        if s.full_range {
            colours.push("full range".into());
        }
        colours.retain(|c| !c.is_empty());
        let bright = self.told("video-params/max-luma").filter(|l| *l > 203.0);
        vec![
            ("Codec", join(&[&s.video_codec, profile], " ")),
            (
                "Resolution",
                format!("{}×{}", s.shape.width, s.shape.height),
            ),
            ("Aspect ratio", aspect_label(self.player.shown_aspect())),
            (
                "Frame rate",
                if s.shape.fps > 0.0 {
                    format!("{} fps", fps_label(s.shape.fps))
                } else {
                    String::new()
                },
            ),
            (
                "Scan",
                if s.shape.interlaced {
                    "Interlaced"
                } else {
                    "Progressive"
                }
                .into(),
            ),
            (
                "Bit depth",
                bits.map_or(String::new(), |b| format!("{b}-bit")),
            ),
            ("Colour", colours.join(" · ")),
            (
                "HDR",
                match (self.hdr(), bright) {
                    (Some(h), Some(l)) => format!("{h}, up to {l:.0} nits"),
                    (Some(h), None) => h,
                    _ => "No".into(),
                },
            ),
            (
                "Bitrate",
                self.told("video-bitrate").map_or(String::new(), bitrate),
            ),
        ]
    }

    fn playback_rows(&self) -> Vec<(&'static str, String)> {
        let s = self.player.state();
        let decoding = match s.hwdec.as_str() {
            "" | "no" => "Software, on the CPU".into(),
            h => {
                let name = h.trim_end_matches("-copy");
                let name = match name {
                    "mediacodec" => "MediaCodec".into(),
                    n => n.to_uppercase(),
                };
                format!("Hardware, {name}")
            }
        };
        let count = |n: &str| self.told(n).unwrap_or(0.0) as u64;
        let (late, skipped) = (count("frame-drop-count"), count("decoder-frame-drop-count"));
        let dropped = match late + skipped {
            0 => "None".into(),
            n if skipped > 0 => format!("{n} ({skipped} while decoding)"),
            n => n.to_string(),
        };
        let mut shown = String::new();
        if s.shown_fps > 0.0 {
            shown = format!("{:.1} fps", s.shown_fps);
            if let Some(hz) = self.told("display-fps").filter(|h| *h > 0.0) {
                shown += &format!(" on a {hz:.0} Hz screen");
            }
        }
        let mut buffer = String::new();
        if let Some(t) = self.told("demuxer-cache-duration") {
            buffer = format!("{t:.0} s ahead");
            let speed = self.told("cache-speed").unwrap_or(0.0);
            if self.player.told("demuxer-via-network") == "yes" {
                buffer += &format!(", {}/s from the network", time::size(speed as u64));
            }
        }
        let v = self.view();
        let mut view = Vec::new();
        if v.three_d.on {
            view.push("3D".to_string());
        }
        if v.changed() {
            view.push(format!("zoom {}", v.label()));
        }
        if v.fill > 0.0 && !v.inside() {
            view.push(format!("fills {:.0} % of the bars", v.fill * 100.0));
        }
        let speed = self.speed();
        vec![
            ("Decoding", decoding),
            ("Shown", shown),
            ("Dropped frames", dropped),
            ("Buffer", buffer),
            (
                "Speed",
                if speed == 1.0 {
                    String::new()
                } else {
                    viddy_core::settings::speed_label(speed)
                },
            ),
            ("View", view.join(" · ")),
        ]
    }

    fn enhancement_rows(&self) -> Vec<(&'static str, String)> {
        let s = self.player.state();
        let e = &self.settings.enhancements;
        let (upscaling, motion) = self.works();
        let shape = self.shape();
        let off = |chosen: bool| {
            match (chosen, e.enabled) {
                (false, _) => "Off",
                (true, false) => "Switched off",
                (true, true) => "Not with this video",
            }
            .to_string()
        };
        let deinterlacing = if self.deinterlacing() {
            format!(
                "{}: {} → {} fps, on the CPU",
                e.deinterlace.label(),
                fps_label(s.shape.fps),
                fps_label(e.deinterlaced(&s.shape).fps)
            )
        } else {
            match e.deinterlace {
                Deinterlace::Auto if !s.shape.interlaced => "Auto: not needed".into(),
                Deinterlace::Off => "Off".into(),
                _ => "Can't run here".into(),
            }
        };
        let script = if e.runs_script(&e.deinterlaced(&s.shape)) {
            format!(
                "{}×{}, {} fps",
                shape.width,
                shape.height,
                fps_label(shape.fps)
            )
        } else {
            off(e.script)
        };
        let u = e.upscaler;
        let upscaling = match upscaling {
            None => off(u.on()),
            Some(on) => {
                let to = e.redrawn(&shape, self.caps());
                let to = to.map_or(String::new(), |(w, h)| format!(" to {w}×{h}"));
                format!("{}{to}, on the {on}", u.label())
            }
        };
        let i = e.interpolation;
        let motion = match motion {
            None => off(i != Interpolation::Off),
            Some(on) => format!(
                "{} {} → {} fps, on the {on}",
                i.short(),
                fps_label(shape.fps),
                fps_label(shape.fps * e.factor as f64)
            ),
        };
        let effects = e.effects();
        vec![
            ("Deinterlacing", deinterlacing),
            ("VapourSynth", script),
            ("Upscaling", upscaling),
            ("Motion", motion),
            (
                "Effects",
                if effects.is_empty() || !e.enabled {
                    off(!effects.is_empty())
                } else {
                    effects.join(" · ")
                },
            ),
        ]
    }

    fn sound_rows(&self) -> Vec<(&'static str, String)> {
        let s = self.player.state();
        let mut out = Vec::new();
        match s.of("audio").find(|t| t.selected) {
            None => out.push(("Sound", "None".into())),
            Some(t) => {
                out.push((
                    "Codec",
                    join(&[&s.audio_codec.to_uppercase(), &t.profile], " "),
                ));
                out.push((
                    "Channels",
                    channels(self.player.told("audio-params/hr-channels")),
                ));
                out.push((
                    "Sample rate",
                    self.told("audio-params/samplerate")
                        .map_or(String::new(), |r| format!("{} kHz", r / 1000.0)),
                ));
                out.push((
                    "Bitrate",
                    self.told("audio-bitrate").map_or(String::new(), bitrate),
                ));
                out.push(("Track", join(&[&language(&t.lang), &t.title], " · ")));
            }
        }
        out.push((
            "Subtitles",
            match s.of("sub").find(|t| t.selected) {
                None => "Off".into(),
                Some(t) => {
                    let what = join(
                        &[&language(&t.lang), &t.title, &subtitle_codec(&t.codec)],
                        " · ",
                    );
                    if self.subtitles_hidden() {
                        format!("{what} (hidden)")
                    } else {
                        what
                    }
                }
            },
        ));
        out
    }
}

fn join(parts: &[&str], with: &str) -> String {
    let parts: Vec<&str> = parts.iter().copied().filter(|p| !p.is_empty()).collect();
    parts.join(with)
}

fn language(tag: &str) -> String {
    let known = lang::LANGUAGES.iter().find(|l| lang::is(l.0, tag));
    known.map_or(tag.into(), |l| l.2.into())
}

fn subtitle_codec(codec: &str) -> String {
    match codec {
        "subrip" => "SRT".into(),
        "hdmv_pgs_subtitle" => "PGS".into(),
        "dvd_subtitle" => "VobSub".into(),
        c => c.to_uppercase(),
    }
}

fn bitrate(bits: f64) -> String {
    match bits {
        b if b <= 0.0 => String::new(),
        b if b < 1e6 => format!("{:.0} kbit/s", b / 1e3),
        b => format!("{:.1} Mbit/s", b / 1e6),
    }
}

/// FFmpeg's name of a container, which may stand for several.
fn container(format: &str, ext: &str) -> String {
    match format.split(',').next().unwrap_or("") {
        "matroska" | "mkv" if ext == "webm" => "WebM".into(),
        "matroska" | "mkv" => "Matroska".into(),
        "mov" if ["mov", "m4v", "m4a", "3gp"].contains(&ext) => ext.to_uppercase(),
        "mov" => "MP4".into(),
        "mpegts" => "MPEG transport stream".into(),
        "mpeg" => "MPEG program stream".into(),
        "hls" => "HLS stream".into(),
        "dash" => "DASH stream".into(),
        f => f.to_uppercase(),
    }
}

/// "yuv420p10le": 4:2:0, and 10 bits.
fn pixel_format(f: &str) -> (String, Option<u32>) {
    let sampling = ["420", "422", "444", "440", "411", "410"]
        .iter()
        .find(|s| f.contains(*s))
        .copied()
        .or(match f {
            "nv12" | "nv21" | "p010" | "p012" | "p016" | "p010le" => Some("420"),
            _ => None,
        });
    let bits = if f.starts_with("p01") {
        // (Cut short, as a broken file may have it, there is none.)
        f.get(2..4).and_then(|b| b.parse().ok())
    } else if let Some((_, rest)) = sampling.and_then(|s| f.split_once(s)) {
        let n: String = rest
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(char::is_ascii_digit)
            .collect();
        Some(n.parse().unwrap_or(8))
    } else if f.starts_with("nv") {
        Some(8)
    } else {
        None
    };
    let sampling = match sampling {
        Some(s) => {
            let s: Vec<String> = s.chars().map(String::from).collect();
            format!("YUV {}", s.join(":"))
        }
        None if f.contains("rgb") || f.contains("bgr") || f.starts_with("gbr") => "RGB".into(),
        None => String::new(),
    };
    (sampling, bits)
}

/// "bt.2020-ncl": BT.2020.
fn colour(name: &str) -> String {
    match name {
        "" | "auto" => String::new(),
        "display-p3" | "dci-p3" => "P3".into(),
        n if n.starts_with("bt.2020") => "BT.2020".into(),
        n if n.starts_with("bt.601") => "BT.601".into(),
        n => n.to_uppercase(),
    }
}

fn channels(layout: &str) -> String {
    match layout {
        "mono" => "Mono".into(),
        "stereo" => "Stereo".into(),
        l => l.into(),
    }
}

fn aspect_label(a: f64) -> String {
    if a <= 0.0 {
        return String::new();
    }
    let usual = [
        (16.0, 9.0),
        (4.0, 3.0),
        (9.0, 16.0),
        (3.0, 4.0),
        (3.0, 2.0),
        (16.0, 10.0),
        (1.0, 1.0),
        (5.0, 4.0),
        (32.0, 9.0),
    ];
    let near = usual.iter().find(|(w, h)| (a / (w / h) - 1.0).abs() < 0.01);
    near.map_or_else(|| format!("{a:.2}:1"), |(w, h)| format!("{w}:{h}"))
}

/// The words made of what mpv tells, for the fuzz targets.
#[cfg(fuzzing)]
pub(crate) fn fuzz(a: &str, b: &str, n: f64) {
    let _ = (pixel_format(a), colour(a), channels(a), language(a));
    let _ = (subtitle_codec(a), container(a, b), join(&[a, b], " "));
    let _ = (bitrate(n), aspect_label(n));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_formats_say() {
        for (f, sampling, bits) in [
            ("yuv420p", "YUV 4:2:0", Some(8)),
            ("yuv420p10", "YUV 4:2:0", Some(10)),
            ("yuv422p12le", "YUV 4:2:2", Some(12)),
            ("yuvj444p", "YUV 4:4:4", Some(8)),
            ("p010", "YUV 4:2:0", Some(10)),
            ("nv12", "YUV 4:2:0", Some(8)),
            ("gbrp", "RGB", None),
            ("vaapi", "", None),
            ("p01", "", None),
            ("p01é", "", None),
        ] {
            assert_eq!(pixel_format(f), (sampling.into(), bits), "{f}");
        }
        assert_eq!(aspect_label(1.778), "16:9");
        assert_eq!(aspect_label(2.39), "2.39:1");
        assert_eq!(container("mkv", "mkv"), "Matroska");
        assert_eq!(container("mov,mp4,m4a", "mov"), "MOV");
        assert_eq!(bitrate(5_230_000.0), "5.2 Mbit/s");
        assert_eq!(language("eng"), "English");
    }
}
