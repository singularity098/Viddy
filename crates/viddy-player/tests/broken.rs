//! Broken files into the whole player, as a person would open them: good ones
//! made with ffmpeg are damaged at random, then opened, looked into, moved
//! about in, enhanced and exported. Viddy may say that it can't play one; it
//! may not crash, hang, freeze or show nonsense.
//!
//! Not part of `cargo test`: run it with `fuzz/run.sh media`, which sets
//! - `VIDDY_FUZZ_SECONDS`: how long to go on (60);
//! - `VIDDY_FUZZ_SEED`: to get the same files again (from the clock);
//! - `VIDDY_FUZZ_FILE`: only try this one file;
//! - `VIDDY_FUZZ_OUT`: where the files that failed are kept.
//!
//! Each file is tried in a process of its own, so that a crash in mpv or
//! FFmpeg is caught as well, and the next file tried after it.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use viddy_core::enhance::{Caps, Deinterlace, Interpolation, Upscaler};
use viddy_player::session::{JobState, Notice, Session};

/// A file has to be opened, or given up on, within this long.
const OPENING: Duration = Duration::from_secs(20);
/// Nothing the interface calls may hold it up this long.
const FROZEN: Duration = Duration::from_secs(5);
/// All that is done with one file.
const ONE_FILE: Duration = Duration::from_secs(120);

// ------------------------------------------------------------------ chance

/// xorshift: the same files again from the same seed.
struct Chance(u64);

impl Chance {
    fn new(seed: u64) -> Chance {
        Chance(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

// ------------------------------------------------------------------- seeds

/// A good file to damage.
struct Seed {
    name: &'static str,
    bytes: Vec<u8>,
    /// Subtitles, which go beside this video.
    beside: Option<&'static str>,
}

fn ffmpeg(args: &[&str], out: &Path) -> bool {
    let Some(tool) = viddy_core::tools::get().ffmpeg else {
        return false;
    };
    let ok = tool
        .command()
        .args(["-v", "error", "-nostdin", "-y"])
        .args(args)
        .arg(out)
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        eprintln!("(this ffmpeg can't make {})", out.display());
    }
    ok
}

const SRT: &str = "1\n00:00:00,000 --> 00:00:01,000\n<i>One</i> & two\n\n\
                   2\n00:00:01,000 --> 00:00:02,000\nThree\n";
const ASS: &str = "[Script Info]\nScriptType: v4.00+\nPlayResX: 320\nPlayResY: 240\n\n\
    [V4+ Styles]\nFormat: Name, Fontname, Fontsize\nStyle: Default,Sans,20\n\n\
    [Events]\nFormat: Layer, Start, End, Style, Text\n\
    Dialogue: 0,0:00:00.00,0:00:02.00,Default,{\\pos(10,10)\\t(\\fs40)}One\\Ntwo\n";
const TTML: &str = r#"<?xml version="1.0"?>
<tt xmlns="http://www.w3.org/ns/ttml" xmlns:tts="http://www.w3.org/ns/ttml#styling">
<head><styling><style xml:id="i" tts:fontStyle="italic"/></styling></head>
<body><div><p begin="0s" end="1s">One<br/><span style="i">two</span></p>
<p begin="00:00:01.000" dur="1s">Three &amp; four</p></div></body></tt>"#;
const VTT: &str = "WEBVTT\n\n00:00.000 --> 00:01.000\n<v A>One</v>\n";
const META: &str = ";FFMETADATA1\ntitle=A film\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=1000\n\
                    title=Start\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=1000\nEND=2000\ntitle=End\n";

/// What an Insta360 writes after the video about its lenses.
fn insta360_end() -> Vec<u8> {
    let numbers = "2_2.31_7087_7090_3837_3854_-0.1_-0.07_90.5_0_0_0_0.1_0.2_-0.3_0.0001_0.0002\
        _15360_7680_131_2.31_7080_7081_11550_3870_0.04_-0.19_89_0_0_0_0.1_0.2_-0.3_0.0001\
        _0.0002_15360_7680_131_199680";
    // (A protocol buffer: field 54, with what has a length.)
    let mut meta = vec![0xb2, 0x03];
    let n = numbers.len();
    meta.extend([(n & 127) as u8 | 128, (n >> 7) as u8]);
    meta.extend(numbers.as_bytes());
    let mut end = meta.clone();
    end.extend([1, 1]);
    end.extend((meta.len() as u32).to_le_bytes());
    end.extend([0; 32]);
    end.extend((end.len() as u32 + 40).to_le_bytes());
    end.extend(3u32.to_le_bytes());
    end.extend(b"8db42d694ccc418790edff439fe026bf");
    end
}

fn seeds(dir: &Path) -> Vec<Seed> {
    let text = |name: &str, what: &str| {
        let p = dir.join(name);
        std::fs::write(&p, what).unwrap();
        p.to_string_lossy().into_owned()
    };
    let srt = text("in.srt", SRT);
    let ass = text("in.ass", ASS);
    let meta = text("in.meta", META);
    let cover = dir.join("cover.png");
    ffmpeg(
        &["-f", "lavfi", "-i", "color=red:s=64x64", "-frames:v", "1"],
        &cover,
    );
    let cover = cover.to_string_lossy().into_owned();
    const V: &str = "testsrc2=s=320x240:r=25:d=2";
    const A: &str = "sine=d=2";
    let av = ["-f", "lavfi", "-i", V, "-f", "lavfi", "-i", A];
    let with = |more: &[&'static str]| -> Vec<&str> { [&av[..], more].concat() };
    let video = |size: &'static str| vec!["-f", "lavfi", "-i", size];
    let mut made: Vec<(&'static str, Vec<&str>)> = vec![
        (
            "h264.mp4",
            with(&["-c:v", "libx264", "-g", "10", "-c:a", "aac"]),
        ),
        ("vp9.webm", with(&["-c:v", "libvpx-vp9", "-c:a", "libopus"])),
        ("mpeg4.avi", with(&["-c:v", "mpeg4", "-c:a", "libmp3lame"])),
        (
            "interlaced.ts",
            with(&["-c:v", "mpeg2video", "-flags", "+ilme+ildct", "-c:a", "mp2"]),
        ),
        ("film.mpg", with(&["-target", "ntsc-dvd"])),
        ("flash.flv", with(&["-c:v", "flv1", "-ar", "44100"])),
        ("windows.wmv", with(&["-c:v", "wmv2", "-c:a", "wmav2"])),
        (
            "theora.ogg",
            with(&["-c:v", "libtheora", "-c:a", "libvorbis"]),
        ),
        (
            "broadcast.mxf",
            with(&["-c:v", "mpeg2video", "-c:a", "pcm_s16le", "-ar", "48000"]),
        ),
        (
            "surround.mov",
            with(&["-c:v", "libx264", "-c:a", "ac3", "-ac", "6"]),
        ),
        ("anim.gif", video("testsrc2=s=160x120:r=10:d=2")),
        (
            "raw.y4m",
            [
                &video("testsrc2=s=64x48:r=10:d=1")[..],
                &["-pix_fmt", "yuv420p"],
            ]
            .concat(),
        ),
        (
            "raw.h264",
            [&video(V)[..], &["-c:v", "libx264", "-f", "h264"]].concat(),
        ),
        (
            "av1.mkv",
            [
                &video("testsrc2=s=128x96:r=10:d=1")[..],
                &["-c:v", "libsvtav1"],
            ]
            .concat(),
        ),
        (
            "odd.mkv",
            [&video("testsrc2=s=17x9:r=25:d=2")[..], &["-c:v", "ffv1"]].concat(),
        ),
        (
            "hdr.mkv",
            [
                &video(V)[..],
                &[
                    "-pix_fmt",
                    "yuv420p10le",
                    "-c:v",
                    "libx265",
                    "-color_primaries",
                    "bt2020",
                    "-color_trc",
                    "smpte2084",
                    "-colorspace",
                    "bt2020nc",
                ],
            ]
            .concat(),
        ),
        ("song.flac", vec!["-f", "lavfi", "-i", A]),
        ("song.wav", vec!["-f", "lavfi", "-i", A]),
    ];
    made.push((
        "song.mp3",
        vec![
            "-f",
            "lavfi",
            "-i",
            A,
            "-i",
            &cover,
            "-map",
            "0",
            "-map",
            "1",
            "-c:v",
            "copy",
            "-disposition:v",
            "attached_pic",
        ],
    ));
    // All at once: two sounds, two kinds of subtitles, chapters, a cover.
    made.push((
        "full.mkv",
        vec![
            "-f",
            "lavfi",
            "-i",
            V,
            "-f",
            "lavfi",
            "-i",
            A,
            "-i",
            &srt,
            "-i",
            &ass,
            "-i",
            &meta,
            "-map",
            "0",
            "-map",
            "1",
            "-map",
            "1",
            "-map",
            "2",
            "-map",
            "3",
            "-map_metadata",
            "4",
            "-c:v",
            "libx264",
            "-g",
            "10",
            "-c:a",
            "aac",
            "-c:s",
            "copy",
            "-attach",
            &cover,
            "-metadata:s:t",
            "mimetype=image/png",
            "-metadata:s:a:0",
            "language=eng",
        ],
    ));
    made.push((
        "VID_20250101_120000_00_001.insv",
        vec![
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=192x192:r=10:d=1",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=192x192:r=10:d=1",
            "-map",
            "0",
            "-map",
            "1",
            "-c:v",
            "libx264",
            "-f",
            "mp4",
        ],
    ));
    made.push((
        "GS010001.360",
        vec![
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=408x136:r=10:d=1",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=408x136:r=10:d=1",
            "-map",
            "0",
            "-map",
            "1",
            "-c:v",
            "libx264",
            "-f",
            "mp4",
        ],
    ));

    let mut out = Vec::new();
    for (name, args) in made {
        let path = dir.join(name);
        if !ffmpeg(&args, &path) {
            continue;
        }
        let mut bytes = std::fs::read(&path).unwrap();
        if name.ends_with(".insv") {
            bytes.extend(insta360_end());
        }
        out.push(Seed {
            name,
            bytes,
            beside: None,
        });
    }
    for (name, what) in [
        ("film.srt", SRT),
        ("film.ass", ASS),
        ("film.ttml", TTML),
        ("film.vtt", VTT),
    ] {
        out.push(Seed {
            name,
            bytes: what.into(),
            beside: Some("film.mkv"),
        });
    }
    // A DVD's image, as far as Viddy reads it itself.
    let mut iso = vec![0; 24 * 2048];
    iso[16 * 2048..][..6].copy_from_slice(b"\x01CD001");
    iso[16 * 2048 + 40..][..8].copy_from_slice(b"THE_FILM");
    iso[16 * 2048 + 158] = 20;
    iso[16 * 2048 + 167] = 8;
    iso[20 * 2048 + 100..][..8].copy_from_slice(b"VIDEO_TS");
    out.push(Seed {
        name: "disc.iso",
        bytes: iso,
        beside: None,
    });
    out
}

// ------------------------------------------------------------------ damage

/// Damages a copy of `good` in one to four ways.
fn damage(good: &[u8], other: &[u8], c: &mut Chance) -> Vec<u8> {
    let mut b = good.to_vec();
    for _ in 0..1 + c.below(4) {
        if b.is_empty() {
            break;
        }
        let len = b.len();
        // (Headers, which say how to read the rest, are at the start, and
        // some at the end.)
        let place = |c: &mut Chance| match c.below(4) {
            0 => c.below(len.min(256)),
            1 => c.below(len.min(4096)),
            2 => len - 1 - c.below(len.min(4096)),
            _ => c.below(len),
        };
        match c.below(10) {
            0 => b.truncate(place(c)),
            1 => {
                for _ in 0..1 + c.below(64) {
                    let i = place(c);
                    b[i] ^= 1 << c.below(8);
                }
            }
            2 => {
                let (at, n) = (place(c), 1 + c.below(2048));
                let fill = c.below(3);
                for x in b.iter_mut().skip(at).take(n) {
                    *x = match fill {
                        0 => 0,
                        1 => 0xff,
                        _ => c.next() as u8,
                    };
                }
            }
            3 => {
                // Sizes and counts that can't be right.
                for _ in 0..1 + c.below(8) {
                    let n: u32 =
                        [0, 1, 0x7f, 0xff, 0x7fff, 0xffff, 0x7fff_ffff, 0xffff_ffff][c.below(8)];
                    let bytes = if c.below(2) == 0 {
                        n.to_be_bytes()
                    } else {
                        n.to_le_bytes()
                    };
                    let i = place(c);
                    for (x, v) in b.iter_mut().skip(i).zip(bytes) {
                        *x = v;
                    }
                }
            }
            4 => {
                let at = place(c);
                let end = (at + 1 + c.below(8192)).min(len);
                b.drain(at..end);
            }
            5 => {
                let at = place(c);
                let piece = b[at..(at + 1 + c.below(8192)).min(len)].to_vec();
                let to = c.below(b.len());
                for _ in 0..1 + c.below(8) {
                    b.splice(to..to, piece.iter().copied());
                }
            }
            6 => {
                // The start of this one, the end of another.
                b.truncate(place(c));
                if !other.is_empty() {
                    b.extend(&other[c.below(other.len())..]);
                }
            }
            7 => {
                // Only the start is left of it; the rest is noise.
                let keep = c.below(len.min(1024));
                for x in b.iter_mut().skip(keep) {
                    *x = c.next() as u8;
                }
            }
            8 => {
                // One byte of the headers, any value.
                let i = c.below(len.min(4096));
                b[i] = c.next() as u8;
            }
            _ => {
                let at = place(c);
                b.splice(at..at, (0..1 + c.below(512)).map(|_| c.next() as u8));
            }
        }
        b.truncate(8 << 20);
    }
    b
}

// ------------------------------------------------------------------ worker

struct Worker {
    s: Session,
    out: PathBuf,
}

impl Worker {
    fn new(home: &Path) -> Option<Worker> {
        let mpv = vec![("vo".into(), "null".into()), ("ao".into(), "null".into())];
        let caps = Caps {
            filters: true,
            compute: true,
            ..Caps::default()
        };
        let mut s = match Session::new(Arc::new(|| {}), mpv, caps) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("no player: {e:#}");
                return None;
            }
        };
        // The package's filters, if it is there (VIDDY_BUNDLE): what there is
        // to enhance with is looked for, and waited for.
        s.find_caps();
        let started = Instant::now();
        while s.gpu().is_none() && started.elapsed() < Duration::from_secs(45) {
            s.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        s.settings.resume = false;
        s.settings.export_dir = Some(home.join("exports"));
        std::fs::create_dir_all(home.join("exports")).unwrap();
        Some(Worker {
            s,
            out: home.join("exports"),
        })
    }

    /// One call of the interface's: it may not freeze it.
    fn call<T>(&mut self, what: &str, f: impl FnOnce(&mut Session) -> T) -> T {
        println!("at {what}");
        let started = Instant::now();
        let t = f(&mut self.s);
        let took = started.elapsed();
        assert!(took < FROZEN, "FROZEN: {what} took {took:?}");
        t
    }

    /// Lets the player go on for a while, or until `done`.
    fn pump(&mut self, how_long: Duration, done: impl Fn(&Session) -> bool) -> (bool, Vec<Notice>) {
        let started = Instant::now();
        let mut notices = Vec::new();
        loop {
            let before = Instant::now();
            notices.extend(self.s.poll());
            let took = before.elapsed();
            assert!(took < FROZEN, "FROZEN: poll took {took:?}");
            self.sane();
            if done(&self.s) {
                return (true, notices);
            }
            if started.elapsed() > how_long {
                return (false, notices);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn settle(&mut self) {
        self.pump(Duration::from_millis(60), |_| false);
    }

    fn sane(&self) {
        let p = &self.s.player;
        let s = p.state();
        for (what, v) in [
            ("position", s.position),
            ("duration", s.duration),
            ("aspect", p.shown_aspect()),
            ("frame rate", s.shape.fps),
        ] {
            assert!(v.is_finite(), "NONSENSE: {what} is {v}");
        }
        assert!(s.duration >= 0.0, "NONSENSE: length {}", s.duration);
    }

    fn try_file(&mut self, file: &Path, c: &mut Chance) {
        // (A subtitle is opened with its video.)
        let video = file.with_file_name("film.mkv");
        let is_sub = viddy_core::formats::kind(file) == viddy_core::formats::Kind::Subtitle;
        let open = if is_sub { &video } else { file };
        let refused = self.call("open", |s| s.open_path(open).is_err());
        if refused {
            return self.direct(file);
        }
        let (over, _) = self.pump(OPENING, |s| {
            let p = s.player.state();
            p.loaded || !p.open
        });
        assert!(
            over,
            "STUCK: neither opened nor given up after {OPENING:?}: {:?}",
            self.s.player.state()
        );
        if self.s.player.state().loaded {
            self.use_it(c);
            if is_sub {
                self.call("add subtitles", |s| s.add_subtitle_file(file));
                self.settle();
                self.look(c);
            }
        }
        self.call("stop", |s| s.stop());
        self.settle();
        self.direct(file);
    }

    /// What is read of a file without the player.
    fn direct(&mut self, file: &Path) {
        println!("at direct");
        let source = viddy_core::export::Source::file(file);
        if let Ok(p) = viddy_core::probe::probe(&source) {
            if let Some(v) = p.video() {
                viddy_core::bars::find(&source, p.duration, (v.width, v.height));
            }
        }
        if viddy_core::ttml::is_ttml(file) {
            let _ = viddy_core::ttml::convert_file(file);
        }
    }

    /// Everything the interface shows of what is open.
    fn look(&mut self, c: &mut Chance) {
        self.call("look", |s| {
            let _ = (s.details(), s.info(), s.worked_out(), s.place(), s.title());
            let _ = (s.picture_size(), s.picture_name(), s.hdr_note());
            let _ = (s.motion_status(), s.upscale_status(), s.bars_note());
            let _ = (s.sounds(), s.subtitles().len(), s.export_summary(true));
            let chapters = s.player.state().chapters.len();
            for i in 0..chapters.min(50) {
                s.chapter_label(i);
            }
            s.refresh_details();
        });
        let (n, by) = (c.below(8), c.below(3) as i32 - 1);
        self.call("choose", |s| {
            s.step_sound();
            s.step_subtitle(by);
            s.pick_subtitle(Some(n));
            s.go_to_chapter(n);
            s.step_chapter(by);
        });
    }

    fn use_it(&mut self, c: &mut Chance) {
        self.settle();
        self.look(c);
        for _ in 0..4 {
            let to = c.below(1200) as f32 / 1000.0;
            let dragging = c.below(2) == 0;
            self.call("seek", |s| s.seek_fraction(to, dragging));
            self.settle();
        }
        self.call("step on", |s| s.player.step(false));
        self.settle();
        self.call("step on", |s| s.player.step(false));
        self.call("step back", |s| s.player.step(true));
        self.settle();
        self.call("play", |s| {
            s.set_speed(2.0);
            s.player.pause(false);
        });

        // A part over and over.
        let d = self.s.player.state().duration;
        self.call("repeat a part", |s| {
            s.player.set_ab(Some(d * 0.2), Some(d * 0.2 + 0.3));
        });
        self.pump(Duration::from_millis(600), |_| false);
        self.call("no more", |s| s.player.clear_ab());

        let (motion, upscaler) = (c.below(2), c.below(4));
        self.call("enhance", |s| {
            s.enhance(|e| {
                e.auto_crop = true;
                e.interpolation = [Interpolation::Motion, Interpolation::Off][motion];
                e.upscaler = [
                    Upscaler::Fsr1,
                    Upscaler::ArtCnn,
                    Upscaler::Nnedi3,
                    Upscaler::Off,
                ][upscaler];
                e.deinterlace = Deinterlace::On;
                e.denoise = 40.0;
                e.deblock = 40.0;
                e.sharpen = 30.0;
                e.night = 50.0;
                e.dialogue = 50.0;
                e.rotate = 90;
            });
        });
        self.pump(Duration::from_millis(700), |_| false);
        self.call("seek", |s| s.seek_fraction(0.3, false));
        self.pump(Duration::from_millis(300), |_| false);
        self.look(c);

        // An export, now and then of all of it. (Without frames in between:
        // FFmpeg's own filter for them, used without the package, takes a
        // minute for a few seconds of video.)
        self.call("no motion", |s| {
            s.enhance(|e| e.interpolation = Interpolation::Off);
        });
        let choices = self.call("export choices", |s| {
            let mut e = s.export_choices();
            e.hardware = false;
            e.range = false;
            e.name = "out".into();
            e.encode = c.below(3) > 0;
            e.container = c.below(3);
            let _ = (s.export_problem(&e), s.estimate(&e).len());
            e
        });
        self.pump(Duration::from_millis(500), |s| !s.estimating());
        if c.below(4) == 0 {
            self.call("export", |s| {
                let _ = s.start_export(&choices);
            });
            let (over, _) = self.pump(Duration::from_secs(45), |s| {
                s.jobs().iter().all(|j| j.state != JobState::Running)
            });
            assert!(over, "STUCK: the export does not end");
        }
        self.call("close the jobs", |s| s.stop_jobs());
        let out = self.out.clone();
        for f in std::fs::read_dir(out).into_iter().flatten().flatten() {
            let _ = std::fs::remove_file(f.path());
        }
        self.call("enhance off", |s| s.forget_enhancements());
        self.settle();
    }
}

/// Not a test: the process that tries the files it is told, one by one.
#[test]
#[ignore = "part of `broken_files`"]
fn worker() {
    let Some(home) = std::env::var_os("VIDDY_HOME") else {
        return;
    };
    viddy_player::prepare();
    let Some(mut w) = Worker::new(Path::new(&home)) else {
        println!("no player");
        return;
    };
    println!("ready");
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let (seed, file) = line.split_once(' ').unwrap();
        w.try_file(Path::new(file), &mut Chance::new(seed.parse().unwrap()));
        println!("done");
        std::io::stdout().flush().unwrap();
    }
}

// ------------------------------------------------------------------ parent

struct Running {
    child: Child,
    to: ChildStdin,
    from: Receiver<String>,
}

impl Running {
    fn start(home: &Path) -> Running {
        let log = std::fs::File::create(home.join("worker.log")).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["worker", "--exact", "--ignored", "--nocapture"])
            .args(["--test-threads", "1"])
            .env("VIDDY_HOME", home)
            .env("RUST_BACKTRACE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log)
            .spawn()
            .unwrap();
        let (tx, from) = channel();
        let out = BufReader::new(child.stdout.take().unwrap());
        std::thread::spawn(move || {
            for line in out.split(b'\n').map_while(Result::ok) {
                if tx
                    .send(String::from_utf8_lossy(&line).into_owned())
                    .is_err()
                {
                    break;
                }
            }
        });
        let to = child.stdin.take().unwrap();
        Running { child, to, from }
    }

    /// Waits for a line ending so; else what went wrong, and where.
    fn wait(&mut self, end: &str, how_long: Duration) -> Result<(), (String, String)> {
        let until = Instant::now() + how_long;
        let mut at = String::new();
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.from.recv_timeout(left) {
                Ok(l) if l.ends_with(end) => return Ok(()),
                Ok(l) => {
                    // (The test harness may print before it on the same line.)
                    if let Some(i) = l.find("at ") {
                        at = l[i + 3..].to_string();
                    }
                }
                Err(RecvTimeoutError::Timeout) => return Err(("hung".into(), at)),
                Err(RecvTimeoutError::Disconnected) => {
                    let how = self.child.wait().map(|s| s.to_string()).unwrap_or_default();
                    return Err((how, at));
                }
            }
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The line of the log that says what happened, for telling failures apart.
fn why(log: &str) -> String {
    let lines: Vec<&str> = log.lines().collect();
    let i = lines.iter().position(|l| l.contains("panicked at"));
    match i {
        Some(i) => lines[i..]
            .iter()
            .take(2)
            .copied()
            .collect::<Vec<_>>()
            .join(" "),
        None => String::new(),
    }
}

#[test]
#[ignore = "fuzzing runs only when asked for: fuzz/run.sh media"]
fn broken_files() {
    let var = |n: &str| std::env::var(n).ok().filter(|v| !v.is_empty());
    let seconds: u64 = var("VIDDY_FUZZ_SECONDS").map_or(60, |v| v.parse().unwrap());
    let seed: u64 = var("VIDDY_FUZZ_SEED").map_or_else(
        || {
            let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
            since.unwrap().as_secs()
        },
        |v| v.parse().unwrap(),
    );
    let kept = var("VIDDY_FUZZ_OUT")
        .map_or_else(|| std::env::temp_dir().join("viddy-broken"), PathBuf::from);
    let tmp = tempfile::tempdir().unwrap();
    let dir = |n: &str| {
        let d = tmp.path().join(n);
        std::fs::create_dir_all(&d).unwrap();
        d
    };
    let (home, made, case) = (dir("home"), dir("seeds"), dir("case"));

    let all = seeds(&made);
    assert!(all.len() > 10, "ffmpeg made too few files to damage");
    let good_video = &all.iter().find(|s| s.name == "full.mkv").unwrap().bytes;
    let start_worker = || {
        let mut w = Running::start(&home);
        w.wait("ready", Duration::from_secs(60))
            .unwrap_or_else(|e| panic!("no player to test: {e:?}; install libmpv"));
        w
    };
    let mut worker = start_worker();

    let only = var("VIDDY_FUZZ_FILE").map(PathBuf::from);
    println!("seed {seed}, {} kinds of file", all.len());
    let until = Instant::now() + Duration::from_secs(seconds);
    let mut failures = BTreeSet::new();
    let (mut tried, mut failed) = (0u64, 0u64);
    loop {
        // First each file as it is, which has to pass; then damaged ones.
        let n = tried as usize;
        let mut c = Chance::new(seed.wrapping_add(tried));
        let (name, bytes, beside) = match &only {
            Some(f) => {
                let name = f.file_name().unwrap().to_string_lossy().into_owned();
                let sub = viddy_core::formats::kind(f) == viddy_core::formats::Kind::Subtitle;
                (name, std::fs::read(f).unwrap(), sub.then_some("film.mkv"))
            }
            None if n < all.len() => {
                let s = &all[n];
                (s.name.to_string(), s.bytes.clone(), s.beside)
            }
            None => {
                let s = &all[c.below(all.len())];
                let other = &all[c.below(all.len())].bytes;
                let mut name = s.name.to_string();
                // (Now and then under another kind's name.)
                if s.beside.is_none() && c.below(12) == 0 {
                    let other = all[c.below(all.len())].name;
                    if !other.starts_with("film.") {
                        name = other.to_string();
                    }
                }
                (name, damage(&s.bytes, other, &mut c), s.beside)
            }
        };
        for f in std::fs::read_dir(&case).unwrap().flatten() {
            std::fs::remove_file(f.path()).unwrap();
        }
        let file = case.join(&name);
        std::fs::write(&file, &bytes).unwrap();
        if let Some(b) = beside {
            std::fs::write(case.join(b), good_video).unwrap();
        }
        writeln!(worker.to, "{} {}", seed.wrapping_add(tried), file.display()).unwrap();
        if let Err((how, at)) = worker.wait("done", ONE_FILE) {
            let log = std::fs::read_to_string(home.join("worker.log")).unwrap_or_default();
            let what = why(&log);
            failed += 1;
            // Of each kind of failure, one file is kept.
            let kind = name.rsplit('.').next().unwrap_or("").to_string();
            if failures.insert((kind, at.clone(), what.clone())) {
                std::fs::create_dir_all(&kept).unwrap();
                let to = kept.join(format!("{}-{name}", seed.wrapping_add(tried)));
                std::fs::write(&to, &bytes).unwrap();
                std::fs::write(to.with_extension("log"), &log).unwrap();
                println!("FAILED ({how}) at {at}: {what}\n  kept: {}", to.display());
            }
            worker = start_worker();
        }
        tried += 1;
        if only.is_some() || (Instant::now() > until && tried as usize >= all.len()) {
            break;
        }
    }
    println!("{tried} files tried, {failed} failed (seed {seed})");
    assert!(failed == 0, "{failed} files failed: see {}", kept.display());
}
