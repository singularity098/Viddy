//! What is in a file, as ffprobe tells it.

use crate::enhance::VideoShape;
use crate::export::Source;
use anyhow::{Context, Result};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stream {
    pub index: u32,
    /// "video", "audio", "subtitle"...
    pub kind: String,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    /// Width of a pixel over its height.
    pub sar: f64,
    pub ten_bit: bool,
    /// Each picture is two moments', on every other line.
    pub interlaced: bool,
    /// A cover picture, not a video.
    pub cover: bool,
    /// Bits a second, 0 when not told.
    pub bit_rate: f64,
    /// Dolby Vision without a usual picture in it, but in its own colours.
    pub own_colours: bool,
    /// The file has it turned by this many degrees, clockwise (`width` and
    /// `height` are as it is shown, as FFmpeg hands the frames on).
    pub turned: u32,
    /// Of a sound.
    pub channels: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Probe {
    pub duration: f64,
    pub format: String,
    /// Bytes, and bits a second: 0 when not told.
    pub size: u64,
    pub bit_rate: f64,
    pub streams: Vec<Stream>,
}

impl Probe {
    pub fn video(&self) -> Option<&Stream> {
        self.streams.iter().find(|s| s.kind == "video" && !s.cover)
    }
    pub fn of(&self, kind: &'static str) -> impl Iterator<Item = &Stream> {
        self.streams
            .iter()
            .filter(move |s| s.kind == kind && !s.cover)
    }
}

impl Stream {
    pub fn shape(&self) -> VideoShape {
        VideoShape {
            width: self.width,
            height: self.height,
            fps: self.fps,
            interlaced: self.interlaced,
        }
    }
}

pub fn probe(source: &Source) -> Result<Probe> {
    let tool = crate::tools::get()
        .ffprobe
        .context("ffprobe was not found")?;
    let mut c = tool.command();
    c.args([
        "-v",
        "error",
        "-show_format",
        "-show_streams",
        "-of",
        "json",
    ]);
    c.args(source.input_options());
    c.arg("-i").arg(&source.url);
    let out = c.output().context("ffprobe does not run")?;
    anyhow::ensure!(
        out.status.success(),
        "{}",
        crate::process::reason(&String::from_utf8_lossy(&out.stderr))
    );
    parse(&serde_json::from_slice(&out.stdout)?)
}

pub(crate) fn parse(v: &Value) -> Result<Probe> {
    let ratio = |v: &Value, sep: char| -> f64 {
        v.as_str()
            .and_then(|s| s.split_once(sep))
            .and_then(|(a, b)| Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?))
            .filter(|r| r.is_finite() && *r > 0.0)
            .unwrap_or(0.0)
    };
    // (A broken file can claim a length below nothing, or "nan".)
    let number = |v: &Value| -> f64 {
        v.as_str()
            .and_then(|t| t.parse().ok())
            .filter(|n: &f64| n.is_finite() && *n >= 0.0)
            .unwrap_or(0.0)
    };
    let streams = v["streams"]
        .as_array()
        .context("ffprobe found nothing in it")?
        .iter()
        .map(|s| stream(s, &ratio, &number))
        .collect();
    Ok(Probe {
        duration: number(&v["format"]["duration"]),
        size: number(&v["format"]["size"]) as u64,
        bit_rate: number(&v["format"]["bit_rate"]),
        format: v["format"]["format_name"].as_str().unwrap_or("").into(),
        streams,
    })
}

/// A number of things; 0 for one that can't be.
fn count(v: &Value) -> u32 {
    v.as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0)
}

fn stream(
    s: &Value,
    ratio: &dyn Fn(&Value, char) -> f64,
    number: &dyn Fn(&Value) -> f64,
) -> Stream {
    let mut out = Stream {
        index: count(&s["index"]),
        kind: s["codec_type"].as_str().unwrap_or("").into(),
        codec: s["codec_name"].as_str().unwrap_or("").into(),
        width: count(&s["width"]),
        height: count(&s["height"]),
        fps: Some(ratio(&s["avg_frame_rate"], '/'))
            .filter(|f| *f > 0.0)
            .unwrap_or_else(|| ratio(&s["r_frame_rate"], '/')),
        sar: Some(ratio(&s["sample_aspect_ratio"], ':'))
            .filter(|r| *r > 0.0)
            .unwrap_or(1.0),
        ten_bit: s["pix_fmt"]
            .as_str()
            .is_some_and(|p| p.contains("10") || p.contains("12")),
        interlaced: matches!(s["field_order"].as_str(), Some("tt" | "bb" | "tb" | "bt")),
        cover: s["disposition"]["attached_pic"].as_i64() == Some(1),
        bit_rate: number(&s["bit_rate"]),
        own_colours: s["side_data_list"].as_array().is_some_and(|l| {
            l.iter().any(|d| {
                d["dv_profile"].is_u64()
                        && d["dv_bl_signal_compatibility_id"].as_u64() == Some(0)
                        // (Of these every one has a usual picture, whatever it says.)
                        && !matches!(d["dv_profile"].as_u64(), Some(4 | 7))
            })
        }),
        channels: count(&s["channels"]),
        ..Stream::default()
    };
    // (FFmpeg tells it anticlockwise.)
    let turned = s["side_data_list"]
        .as_array()
        .and_then(|l| l.iter().find_map(|d| d["rotation"].as_f64()));
    out.turned = (-turned.unwrap_or(0.0)).round().rem_euclid(360.0) as u32;
    if out.turned % 180 == 90 {
        (out.width, out.height) = (out.height, out.width);
        out.sar = 1.0 / out.sar;
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_cannot_be_is_not_told() {
        for claim in ["-2.5", "nan", "inf", "-inf", "1e999", "N/A"] {
            let p = super::parse(&serde_json::json!({
                "format": {"duration": claim, "bit_rate": claim, "size": claim},
                "streams": []
            }))
            .unwrap();
            assert_eq!((p.duration, p.bit_rate, p.size), (0.0, 0.0, 0), "{claim}");
        }
    }

    #[test]
    fn a_size_too_large_is_not_another_one() {
        let p = super::parse(&serde_json::json!({
            "format": {},
            "streams": [{"codec_type": "video", "width": 4_294_967_301u64, "height": -1}]
        }))
        .unwrap();
        assert_eq!((p.streams[0].width, p.streams[0].height), (0, 0));
    }

    #[test]
    fn reads_ffprobe() {
        let p = super::parse(&serde_json::json!({
            "format": {"duration": "12.5", "size": "2000", "format_name": "matroska,webm"},
            "streams": [
                {"index": 0, "codec_type": "video", "codec_name": "hevc", "width": 720, "height": 576,
                 "avg_frame_rate": "24000/1001", "sample_aspect_ratio": "16:15", "pix_fmt": "yuv420p10le",
                 "field_order": "tt"},
                {"index": 1, "codec_type": "video", "codec_name": "mjpeg", "avg_frame_rate": "0/0",
                 "disposition": {"attached_pic": 1}},
                {"index": 2, "codec_type": "audio", "codec_name": "aac", "channels": 6},
                {"index": 3, "codec_type": "video", "codec_name": "h264", "width": 1920, "height": 1080,
                 "disposition": {"attached_pic": 1}, "side_data_list": [{"rotation": -90}]}
            ]
        }))
        .unwrap();
        let v = p.video().unwrap();
        assert!((v.fps - 23.976).abs() < 0.001 && v.ten_bit && v.interlaced && v.sar > 1.06);
        assert_eq!(p.of("audio").next().unwrap().channels, 6);
        let turned = &p.streams[3];
        assert_eq!(
            (turned.turned, turned.width, turned.height),
            (90, 1080, 1920)
        );
        assert_eq!((p.duration, p.size), (12.5, 2000));
    }
}
