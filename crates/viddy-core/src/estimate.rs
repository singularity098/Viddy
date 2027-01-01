//! How large an export will be. What a quality comes to depends on the
//! picture, so a few seconds of the video are encoded just as the export
//! would, and only counted. Until that is done there is a rough guess.

use crate::export::{self, Encode, Job, Plan, VideoCodec};
use crate::probe::{self, Probe};
use crate::process::{self, Cancel};
use crate::tools;
use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// Where the pieces encoded are, along the video, and how long each is.
const PIECES: [f64; 3] = [0.15, 0.5, 0.85];
const PIECE: f64 = 2.0;
/// No further piece is begun after this, and one under way is broken off
/// after twice as long.
const PATIENCE: Duration = Duration::from_secs(20);
/// Encoders put in a whole picture about this often, in seconds.
const WHOLE_EVERY: f64 = 7.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub bytes: u64,
    /// Else a rough guess, with a better one on its way.
    pub sure: bool,
    /// Of the video as it is, 0 when not known.
    pub original: u64,
}

/// Tells the size a job will come out at: at once if it can, then as measured.
pub fn estimate(job: &Job, cancel: &Cancel, mut tell: impl FnMut(Size)) -> Result<()> {
    let p = probe::probe(&job.source)?;
    let whole = p.duration;
    let (from, to) = job.range.unwrap_or((0.0, whole));
    let taken = to.min(if whole > 0.0 { whole } else { to }) - from;
    anyhow::ensure!(taken > 0.0, "its length is not known");
    let plan = Plan::new(job, &p)?;
    let original = if job.source.audio.is_some() {
        0
    } else {
        p.size
    };
    let mut say = |bytes: f64, sure| {
        tell(Size {
            bytes: bytes as u64,
            sure,
            original,
        })
    };
    let Some(e) = &job.encode else {
        if let Some(b) = copied(job, &p, taken) {
            say(b, true);
            return Ok(());
        }
        say(measure(job, &p, &plan, (from, taken), 1.0, cancel)?, true);
        return Ok(());
    };
    let shown = taken / e.speed;
    let (guess, sure) = guess(job, &p, &plan, e);
    say(guess * shown / 8.0, sure);
    if !sure {
        say(
            measure(job, &p, &plan, (from, taken), e.speed, cancel)?,
            true,
        );
    }
    Ok(())
}

/// What is only put into another container stays as large as it is.
fn copied(job: &Job, p: &Probe, taken: f64) -> Option<f64> {
    let rate = if job.container.audio_only() {
        p.of("audio").next()?.bit_rate
    } else if job.source.audio.is_some() {
        return None;
    } else if p.size > 0 && p.duration > 0.0 {
        return Some(p.size as f64 * taken / p.duration);
    } else {
        p.bit_rate
    };
    (rate > 0.0).then_some(rate * taken / 8.0)
}

/// Bits a second, and whether the encoder will keep to it.
fn guess(job: &Job, p: &Probe, plan: &Plan, e: &Encode) -> (f64, bool) {
    // (What `export::arguments` asks for; sound kept as it is is about that.)
    let sound = match job.container {
        export::Container::Mp3 => 256e3,
        export::Container::Opus | export::Container::Webm => 160e3,
        export::Container::Flac => 900e3,
        export::Container::Wav => 1536e3,
        _ => 224e3,
    };
    let sound = if p.of("audio").next().is_some() || job.source.audio.is_some() {
        sound
    } else {
        0.0
    };
    let Some(v) = p.video().filter(|_| !job.container.audio_only()) else {
        return (sound, false);
    };
    let size = export::output_size(e, &e.shape(v), v.sar);
    let fps = export::output_fps(e, &e.shape(v));
    let asked = export::quality_arguments(e, plan.encoder, size, fps);
    let rate = asked
        .iter()
        .position(|a| a == "-b:v")
        .and_then(|i| asked[i + 1].strip_suffix('k')?.parse::<f64>().ok());
    if let Some(k) = rate {
        return (k * 1000.0 + sound, true);
    }
    let codec = match e.codec {
        VideoCodec::H264 => 1.0,
        VideoCodec::Hevc | VideoCodec::Vp9 => 0.65,
        VideoCodec::Av1 => 0.5,
    };
    let bits = [0.04, 0.08, 0.14, 0.28][e.quality.min(3)] * codec;
    (size.0 as f64 * size.1 as f64 * fps * bits + sound, false)
}

/// What came out of a piece, for one stream.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Counted {
    first: f64,
    rest: f64,
    packets: u32,
    /// From when to when, in seconds.
    span: Option<(f64, f64)>,
}

impl Counted {
    fn add(&mut self, at: f64, long: f64, bytes: f64) {
        if self.packets == 0 {
            self.first = bytes;
        } else {
            self.rest += bytes;
        }
        self.packets += 1;
        let (a, b) = self.span.unwrap_or((at, at));
        self.span = Some((a.min(at), b.max(at + long)));
    }
    fn long(&self) -> f64 {
        self.span.map_or(0.0, |(a, b)| b - a)
    }
}

/// Reads FFmpeg's list of packets ("framecrc").
#[derive(Default)]
pub(crate) struct Packets {
    base: HashMap<u32, f64>,
    pub(crate) streams: HashMap<u32, Counted>,
}

impl Packets {
    pub(crate) fn line(&mut self, l: &str) {
        if let Some(rest) = l.strip_prefix("#tb ") {
            // "#tb 0: 1/12800"
            let tb = rest.split_once(':').and_then(|(i, t)| {
                let (a, b) = t.trim().split_once('/')?;
                let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
                Some((i.trim().parse().ok()?, a / b))
            });
            self.base.extend(tb);
            return;
        }
        // "0, dts, pts, duration, size, 0x…"
        let mut n = l.split(',').map(|v| v.trim().parse::<f64>().ok());
        if let (Some(Some(i)), _, Some(Some(pts)), Some(Some(long)), Some(Some(bytes))) =
            (n.next(), n.next(), n.next(), n.next(), n.next())
        {
            let tb = self.base.get(&(i as u32)).copied().unwrap_or(0.0);
            let s = self.streams.entry(i as u32).or_default();
            s.add(pts * tb, long * tb, bytes);
        }
    }
}

/// Encodes a few pieces, and reckons with them.
fn measure(
    job: &Job,
    p: &Probe,
    plan: &Plan,
    (from, taken): (f64, f64),
    speed: f64,
    cancel: &Cancel,
) -> Result<f64> {
    let ffmpeg = tools::get().ffmpeg.context("ffmpeg was not found")?;
    let start = Instant::now();
    // A short one as a whole.
    let pieces: Vec<(f64, f64)> = if taken <= PIECE * PIECES.len() as f64 {
        vec![(from, from + taken)]
    } else {
        PIECES
            .iter()
            .map(|at| from + at * (taken - PIECE))
            .map(|a| (a, a + PIECE))
            .collect()
    };
    let mut found: Vec<HashMap<u32, Counted>> = Vec::new();
    for piece in pieces {
        if !found.is_empty() && start.elapsed() > PATIENCE {
            break;
        }
        let part = Job {
            range: Some(piece),
            ..job.clone()
        };
        let mut c = ffmpeg.command();
        c.args(["-hide_banner", "-v", "error", "-nostdin", "-nostats"]);
        c.args(counting(plan.arguments(&part, p, Path::new("-"))?));
        export::step_back(&mut c);
        let mut packets = Packets::default();
        let own = Cancel::default();
        let done = process::run(c, &own, |l| {
            packets.line(l);
            if cancel.is_cancelled() || start.elapsed() > PATIENCE * 2 {
                own.cancel();
            }
        })?;
        if cancel.is_cancelled() {
            bail!("cancelled");
        }
        // (Broken off, there is still what came until then.)
        anyhow::ensure!(
            done.ok || done.cancelled,
            "{}",
            process::reason(&done.errors)
        );
        found.push(packets.streams);
    }
    let video = p.video().is_some() && !job.container.audio_only();
    let bytes = reckon(&found, video, taken / speed);
    anyhow::ensure!(bytes > 0.0, "nothing came out");
    Ok(bytes)
}

/// The same arguments, but the packets are listed, not written to a file.
fn counting(mut a: Vec<String>) -> Vec<String> {
    a.pop();
    if let Some(i) = a.iter().rposition(|x| x == "-f") {
        a.truncate(i);
    }
    if let Some(i) = a.iter().position(|x| x == "-movflags") {
        a.drain(i..i + 2);
    }
    a.extend(["-flush_packets", "1", "-f", "framecrc", "-"].map(String::from));
    a
}

/// From the pieces to all of it. The first stream is the video, if there is
/// one: each piece of it starts with a whole picture, which is far larger
/// than the others, and there are fewer of those in the whole.
pub(crate) fn reckon(found: &[HashMap<u32, Counted>], video: bool, shown: f64) -> f64 {
    let mut out = 0.0;
    let mut ids: Vec<u32> = found.iter().flat_map(|f| f.keys().copied()).collect();
    ids.sort_unstable();
    ids.dedup();
    for i in ids {
        let of: Vec<&Counted> = found.iter().filter_map(|f| f.get(&i)).collect();
        let long: f64 = of.iter().map(|c| c.long()).sum();
        if long <= 0.0 {
            continue;
        }
        let first: f64 = of.iter().map(|c| c.first).sum();
        let rest: f64 = of.iter().map(|c| c.rest).sum();
        if i == 0 && video {
            let wholes = (shown / WHOLE_EVERY).max(1.0);
            out += first / of.len() as f64 * wholes + rest / long * shown;
        } else {
            out += (first + rest) / long * shown;
        }
        // The container's own.
        let packets: u32 = of.iter().map(|c| c.packets).sum();
        out += packets as f64 / long * shown * 8.0;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enhance::{Caps, Enhancements};
    use crate::export::{Container, Source};

    #[test]
    fn counts_packets() {
        let mut p = Packets::default();
        for l in [
            "#software: Lavf",
            "#tb 0: 1/25",
            "#tb 1: 1/1000",
            "0,          0,          0,        1,    50000, 0x12",
            "1,          0,          0,      500,      800, 0x12",
            "0,         -1,          1,        1,     1000, 0x12, F=0x0",
        ] {
            p.line(l);
        }
        let v = &p.streams[&0];
        assert_eq!((v.first, v.rest, v.packets), (50000.0, 1000.0, 2));
        assert!((v.long() - 0.08).abs() < 1e-9);
        assert_eq!(p.streams[&1].long(), 0.5);
    }

    #[test]
    fn reckons_with_few_whole_pictures() {
        let piece = |first, rest, long| {
            HashMap::from([(
                0,
                Counted {
                    first,
                    rest,
                    packets: 0,
                    span: Some((0.0, long)),
                },
            )])
        };
        let found = [piece(10_000.0, 4000.0, 2.0), piece(20_000.0, 8000.0, 2.0)];
        // Ten whole pictures of 15 000, and 3000 a second.
        assert_eq!(reckon(&found, true, 70.0), 150_000.0 + 210_000.0);
        // Sound has none.
        assert_eq!(reckon(&found, false, 4.0), 42_000.0);
    }

    /// Against the real thing, where there is an ffmpeg.
    #[test]
    fn comes_close() {
        let dir = tempfile::tempdir().unwrap();
        let clip = dir.path().join("clip.mkv");
        let Some(ff) = tools::get().ffmpeg else {
            return eprintln!("skipped: no ffmpeg");
        };
        let ok = ff
            .command()
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .args(["testsrc2=s=480x270:r=25:d=20,noise=alls=12:allf=t"])
            .args(["-f", "lavfi", "-i", "anoisesrc=d=20:a=0.2"])
            .args(["-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"])
            .arg(&clip)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return eprintln!("skipped: no libx264");
        }
        let mut job = Job {
            source: Source::file(&clip),
            output: dir.path().join("out.mp4"),
            container: Container::Mp4,
            encode: Some(Encode {
                codec: VideoCodec::H264,
                quality: 1,
                hardware: false,
                height: 0,
                interlaced: false,
                enhancements: Enhancements::default(),
                own_shaders: Vec::new(),
                speed: 1.0,
                pitch: 0,
                caps: Caps::default(),
            }),
            range: None,
        };
        for (speed, encode) in [(1.0, true), (2.0, true), (1.0, false)] {
            match &mut job.encode {
                Some(e) if encode => e.speed = speed,
                e => *e = None,
            }
            let mut told = Vec::new();
            estimate(&job, &Cancel::default(), |s| told.push(s)).unwrap();
            assert_eq!(told.len(), if encode { 2 } else { 1 }, "{told:?}");
            let last = told.last().unwrap();
            assert!(last.sure && last.original > 0);
            export::run(&job, &Cancel::default(), |_| {}).unwrap();
            let real = std::fs::metadata(&job.output).unwrap().len();
            let off = last.bytes as f64 / real as f64;
            eprintln!("{told:?}: {real}, {off:.2}");
            assert!((0.8..1.25).contains(&off), "{told:?}: {real}");
        }
    }
}
