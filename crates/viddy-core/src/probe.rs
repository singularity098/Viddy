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
    /// A cover picture, not a video.
    pub cover: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Probe {
    pub duration: f64,
    pub format: String,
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

fn parse(v: &Value) -> Result<Probe> {
    let ratio = |v: &Value, sep: char| -> f64 {
        v.as_str()
            .and_then(|s| s.split_once(sep))
            .and_then(|(a, b)| Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?))
            .filter(|r| r.is_finite() && *r > 0.0)
            .unwrap_or(0.0)
    };
    let streams = v["streams"]
        .as_array()
        .context("ffprobe found nothing in it")?
        .iter()
        .map(|s| Stream {
            index: s["index"].as_u64().unwrap_or(0) as u32,
            kind: s["codec_type"].as_str().unwrap_or("").into(),
            codec: s["codec_name"].as_str().unwrap_or("").into(),
            width: s["width"].as_u64().unwrap_or(0) as u32,
            height: s["height"].as_u64().unwrap_or(0) as u32,
            fps: Some(ratio(&s["avg_frame_rate"], '/'))
                .filter(|f| *f > 0.0)
                .unwrap_or_else(|| ratio(&s["r_frame_rate"], '/')),
            sar: Some(ratio(&s["sample_aspect_ratio"], ':'))
                .filter(|r| *r > 0.0)
                .unwrap_or(1.0),
            ten_bit: s["pix_fmt"]
                .as_str()
                .is_some_and(|p| p.contains("10") || p.contains("12")),
            cover: s["disposition"]["attached_pic"].as_i64() == Some(1),
        })
        .collect();
    Ok(Probe {
        duration: v["format"]["duration"]
            .as_str()
            .and_then(|d| d.parse().ok())
            .unwrap_or(0.0),
        format: v["format"]["format_name"].as_str().unwrap_or("").into(),
        streams,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_ffprobe() {
        let p = super::parse(&serde_json::json!({
            "format": {"duration": "12.5", "format_name": "matroska,webm"},
            "streams": [
                {"index": 0, "codec_type": "video", "codec_name": "hevc", "width": 720, "height": 576,
                 "avg_frame_rate": "24000/1001", "sample_aspect_ratio": "16:15", "pix_fmt": "yuv420p10le"},
                {"index": 1, "codec_type": "video", "codec_name": "mjpeg", "avg_frame_rate": "0/0",
                 "disposition": {"attached_pic": 1}},
                {"index": 2, "codec_type": "audio", "codec_name": "aac"}
            ]
        }))
        .unwrap();
        let v = p.video().unwrap();
        assert!((v.fps - 23.976).abs() < 0.001 && v.ten_bit && v.sar > 1.06);
        assert_eq!(p.of("audio").count(), 1);
        assert_eq!(p.duration, 12.5);
    }
}
