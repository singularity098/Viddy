//! What the fuzz targets call (`fuzz/`, built with `--cfg fuzzing`): one
//! function for each kind of thing read from a file, a program or a server.
//! Each takes any bytes at all; whatever they are, it must neither panic nor
//! take long.

use crate::enhance::{
    Aspect, Caps, Deinterlace, Enhancements, Interpolation, Upscaler, VideoShape,
};
use crate::export::{self, Container, Encode, Job, Source, VideoCodec};
use crate::{bars, browse, camera, disc, estimate, formats, lang, online, probe, process};
use crate::{settings, smb, sniff, subs, time, ttml, view};
use std::io::Cursor;
use std::path::Path;

/// Numbers and choices out of the bytes, zeros when they run out.
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn byte(&mut self) -> u8 {
        let Some((first, rest)) = self.0.split_first() else {
            return 0;
        };
        self.0 = rest;
        *first
    }
    fn number(&mut self) -> u32 {
        u32::from_le_bytes([(); 4].map(|_| self.byte()))
    }
    /// A size as a file might claim it: mostly small, sometimes anything.
    fn size(&mut self) -> u32 {
        match self.byte() % 4 {
            0 => self.byte() as u32,
            1 => self.number() % 16_384,
            _ => self.number(),
        }
    }
    fn rate(&mut self) -> f64 {
        match self.byte() % 3 {
            0 => [0.0, 1.0, 23.976, 25.0, 29.97, 50.0, 60.0, 125.0][self.byte() as usize % 8],
            1 => self.number() as f64 / 1000.0,
            _ => f64::from_bits((self.number() as u64) << 32 | self.number() as u64),
        }
    }
    /// A slider, anywhere from `least` to `most`, and mostly left alone.
    fn slider(&mut self, least: f32, most: f32) -> f32 {
        match self.byte() {
            b if b < 128 => 0.0,
            _ => least + (most - least) * self.byte() as f32 / 255.0,
        }
    }
    fn yes(&mut self) -> bool {
        self.byte() & 1 == 1
    }
    fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.byte() as usize % all.len()]
    }

    fn shape(&mut self) -> VideoShape {
        VideoShape {
            width: self.size(),
            height: self.size(),
            fps: self.rate(),
            interlaced: self.yes(),
        }
    }

    fn caps(&mut self) -> Caps {
        Caps {
            filters: self.yes(),
            motion: self.yes(),
            rife: self.yes(),
            esrgan: self.yes(),
            esrgan_speed: [self.number(), self.number()],
            compute: self.yes(),
            dolby_vision: self.yes(),
        }
    }

    /// Any of them, as the sliders and buttons can set them.
    fn enhancements(&mut self) -> Enhancements {
        let mut e = Enhancements {
            enabled: self.yes(),
            deinterlace: self.of(&Deinterlace::ALL),
            upscaler: self.of(&Upscaler::ALL),
            interpolation: self.of(&Interpolation::ALL),
            aspect: self.of(&Aspect::ALL),
            rotate: self.of(&[0, 90, 180, 270]),
            factor: self.of(&[2, 3, 4]),
            upscale_height: self.of(&crate::enhance::UPSCALE_HEIGHTS),
            interpolation_height: self.of(&crate::enhance::INTERPOLATION_HEIGHTS),
            flip_h: self.yes(),
            flip_v: self.yes(),
            rife_full: self.yes(),
            ivtc: self.yes(),
            hdr: self.yes(),
            turned: self.of(&[0, 90, 180, 270]),
            ..Enhancements::default()
        };
        e.noise = self.slider(0.0, 100.0);
        e.sharpen = self.slider(0.0, 100.0);
        e.deband = self.slider(0.0, 100.0);
        e.denoise = self.slider(0.0, 100.0);
        e.deblock = self.slider(0.0, 100.0);
        e.stabilize = self.slider(0.0, 100.0);
        e.warmth = self.slider(-100.0, 100.0);
        e.vibrance = self.slider(-100.0, 100.0);
        e.hiss = self.slider(0.0, 100.0);
        e.night = self.slider(0.0, 100.0);
        e.dialogue = self.slider(0.0, 100.0);
        e.brightness = self.slider(-100.0, 100.0);
        e.gamma = self.slider(-100.0, 100.0);
        e.crop_left = self.slider(0.0, 45.0);
        e.crop_right = self.slider(0.0, 45.0);
        e.crop_top = self.slider(0.0, 45.0);
        e.crop_bottom = self.slider(0.0, 45.0);
        e
    }
}

fn text(data: &[u8]) -> std::borrow::Cow<'_, str> {
    String::from_utf8_lossy(data)
}

/// TTML subtitles.
pub fn subtitles(data: &[u8]) {
    let _ = ttml::to_srt(&ttml::decode(data));
}

/// What ffprobe says of a file, and what an export makes of that.
pub fn probe(data: &[u8]) {
    // The first bytes choose the export; the rest is ffprobe's JSON.
    let (choices, json) = data.split_at(data.len().min(64));
    let Ok(json) = serde_json::from_slice(json) else {
        return;
    };
    let Ok(p) = probe::parse(&json) else {
        return;
    };
    assert!(
        p.duration.is_finite() && p.duration >= 0.0,
        "{}",
        p.duration
    );
    let mut b = Bytes(choices);
    let e = Encode {
        codec: b.of(&VideoCodec::ALL),
        quality: b.byte() as usize % 5,
        hardware: false,
        height: b.of(&export::HEIGHTS),
        interlaced: b.yes(),
        speed: b.of(&[0.25, 1.0, 1.5, 4.0]),
        pitch: b.byte() as i32 % 13,
        caps: b.caps(),
        enhancements: b.enhancements(),
    };
    let container = b.of(&Container::ALL);
    if let Some(v) = p.video() {
        let shape = e.shape(v);
        let size = export::output_size(&e, &shape, v.sar);
        assert!(size.0 >= 2 && size.1 >= 2, "{size:?}");
        let fps = export::output_fps(&e, &shape);
        export::quality_arguments(&e, "h264_mediacodec", size, fps);
    }
    let _ = export::remux_problem(&p, container);
    for encode in [None, Some(e)] {
        let job = Job {
            source: Source::file(Path::new("in.mkv")),
            output: "out".into(),
            container,
            encode,
            range: b.yes().then_some((1.0, 2.0)),
        };
        let _ = export::arguments(&job, &p, "libx264", None, Path::new("out"));
    }
}

/// The enhancements on a video of any size and rate.
pub fn enhancements(data: &[u8]) {
    let mut b = Bytes(data);
    let shape = b.shape();
    let caps = b.caps();
    let e = b.enhancements();
    let _ = e.playback(&shape, caps);
    let size = (b.size().max(2), b.size().max(2));
    let _ = e.export_filters(&shape, size, caps, None, b.yes());
    let _ = e.export_filters(&shape, size, caps, Some(Path::new("s.glsl")), b.yes());
    let _ = e.upscale_keeps_up(&shape, caps);
    let _ = e.sound_filters(b.size());
}

/// A web page, or a playlist of a stream.
pub fn page(data: &[u8]) {
    let all = text(data);
    let (base, page) = all
        .split_once('\n')
        .unwrap_or(("https://a.example/b", &all));
    sniff::media_links(base, page);
    for link in sniff::attributes(page, "iframe", "src") {
        sniff::join(base, &link);
    }
    sniff::title(page);
    sniff::variants(base, page, base);
    sniff::join(base, page);
    let _ = (
        sniff::url_ext(page),
        sniff::host(page),
        sniff::is_direct(page),
    );
}

/// What yt-dlp (or a resolver of the user's) prints.
pub fn ytdlp(data: &[u8]) {
    online::cookies(&text(data));
    let Ok(json) = serde_json::from_slice(data) else {
        return;
    };
    let m = online::parse(&json, "https://a.example", "yt-dlp");
    for v in [None, Some(0)] {
        for a in [None, Some(0)] {
            let _ = m.source(v, a);
        }
    }
    let _ = (m.first_sound("en"), crate::time::clock(m.duration));
}

/// The end of an Insta360's file.
pub fn camera(data: &[u8]) {
    camera::calibration(data);
    camera::fields(data);
    camera::lenses(&text(data), Some((3840.0, 3840.0)));
    let file = std::env::temp_dir().join(format!("viddy-fuzz-{}.insv", std::process::id()));
    if std::fs::write(&file, data).is_ok() {
        if let Some(source) = camera::Source::open(&file.to_string_lossy()) {
            source.lenses();
        }
    }
    // What it makes of the videos in it.
    let mut b = Bytes(data);
    let videos = [(b.size(), b.size()), (b.size(), b.size())];
    let name = ["a.360", "VID_1_00_2.insv", "a.lrv"][b.byte() as usize % 3];
    if let Some(c) = camera::look("http://a.example/x", name) {
        let _ = (c.sphere(&videos), c.sphere(&videos[..1]), c.sphere(&[]));
    }
}

/// The start of a disc's image.
pub fn disc(data: &[u8]) {
    let _ = disc::kind_of(&mut Cursor::new(data));
    // And with the bytes where a disc has what is read of it.
    let mut image = vec![0; 300 * 2048];
    let mut b = data;
    for (sector, at, len) in [
        (16, 0, 2048),
        (20, 0, 2048),
        (17, 0, 64),
        (256, 0, 64),
        (32, 0, 512),
    ] {
        let n = len.min(b.len());
        image[sector * 2048 + at..][..n].copy_from_slice(&b[..n]);
        b = &b[n..];
    }
    let _ = disc::kind_of(&mut Cursor::new(image));
}

/// Names of files and addresses, however odd.
pub fn names(data: &[u8]) {
    let all = text(data);
    let (a, b) = all.split_once('\n').unwrap_or((&all, ""));
    let path = Path::new(a);
    let _ = browse::natural(a, b);
    let _ = browse::percent_decode(a);
    let _ = browse::typed_path(a, Some(Path::new(b)));
    let _ = browse::crumbs(path, Some(Path::new(b)));
    let _ = view::guess(a, data.len() as f64 / 7.0, b);
    let _ = (formats::kind(path), formats::is_url(a));
    let _ = (lang::file_is(b, path, Path::new(b)), lang::codes(a));
    let _ = (
        lang::is(a, b),
        subs::find(Path::new("/nowhere").join(a).as_path()),
    );
    let _ = (smb::url_of(path), smb::place(path), smb::is_remote(path));
    if let Some(u) = smb::Url::parse(a) {
        let _ = (u.host(), u.share_url(), u.shown_share(), u.to_string());
    }
    // (Those a camera's file is known by; no file there is looked at.)
    let _ = camera::look("http://a.example/x", a);
}

/// What FFmpeg prints: its list of packets, the bars it sees, its complaints.
pub fn ffmpeg_says(data: &[u8]) {
    let all = text(data);
    let mut packets = estimate::Packets::default();
    for l in all.lines() {
        packets.line(l);
    }
    let found = [packets.streams];
    for video in [false, true] {
        let _ = estimate::reckon(&found, video, 100.0) as u64;
    }
    if let Some(found) = bars::picture(&all) {
        let sides = bars::sides(found, (1920, 1080));
        assert!(sides.iter().all(|s| (0.0..=45.0).contains(s)), "{sides:?}");
    }
    let _ = process::reason(&all);
}

/// Settings and places kept from before, cut short or changed by hand.
pub fn settings(data: &[u8]) {
    if let Ok(mut r) = serde_json::from_slice::<settings::Resume>(data) {
        r.note("x", 30.0, 300.0);
        let _ = r.at("x");
    }
    let mut s = settings::Settings::read(&text(data));
    let _ = (s.home_dir(), s.local_dir(), s.save_dir(&s.download_dir));
    s.remember_url("x");
    let shape = VideoShape {
        width: 1920,
        height: 1080,
        fps: 25.0,
        interlaced: true,
    };
    let caps = Caps {
        filters: true,
        motion: true,
        rife: true,
        esrgan: true,
        esrgan_speed: [1, 1],
        compute: true,
        dolby_vision: true,
    };
    let e = s.enhancements;
    let _ = e.playback(&shape, caps);
    let _ = e.export_filters(&shape, (640, 360), caps, None, false);
    let _ = (e.sound_filters(6), e.summary(), e.crop_summary());
    let _ = time::size(u64::MAX);
}
