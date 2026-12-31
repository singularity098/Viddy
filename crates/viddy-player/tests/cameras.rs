//! The files of 360° cameras open as what they are, and HDR says that it is.
//! Skipped where there is no libmpv or ffmpeg.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use viddy_core::enhance::Caps;
use viddy_core::view::Projection;
use viddy_player::session::Session;

/// `videos` of a size, one after the other in one file, and a sound.
fn make(f: PathBuf, size: &str, videos: usize, sound: bool, more: &str) -> Option<PathBuf> {
    let mut c = viddy_core::tools::get().ffmpeg?.command();
    c.args(["-v", "error"]);
    for _ in 0..videos {
        c.args(["-f", "lavfi", "-i"]);
        c.arg(format!("testsrc2=s={size}:r=25:d=2"));
    }
    if sound {
        c.args(["-f", "lavfi", "-i", "sine=d=2"]);
    }
    for i in 0..videos + sound as usize {
        c.args(["-map", &i.to_string()]);
    }
    c.args("-c:v libx264 -preset ultrafast -c:a aac".split(' '));
    c.args(more.split_whitespace()).args(["-f", "mp4"]).arg(&f);
    c.status().ok()?.success().then_some(f)
}

fn until(s: &mut Session, what: &str, mut done: impl FnMut(&Session) -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        s.poll();
        if done(s) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("never: {what}; {:?} {:?}", s.info(), s.player.state());
}

fn seen(s: &Session) -> Option<(Projection, u32, u32)> {
    let (t, v) = (s.view().three_d, s.player.state().shape);
    t.on.then_some((t.projection, v.width, v.height))
}

#[test]
fn opens_as_what_it_is() {
    let _ = env_logger::try_init();
    viddy_player::prepare();
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("VIDDY_HOME", dir.path().join("home"));
    let null = [("vo", "null"), ("ao", "null")].map(|(k, v)| (k.to_string(), v.to_string()));
    let mut s = match Session::new(Arc::new(|| {}), null.to_vec(), Caps::default()) {
        Ok(s) => s,
        Err(e) => return eprintln!("skipped: {e:#}"),
    };
    if !s.player.can_view() {
        return eprintln!("skipped: this mpv is too old for the 3D view");
    }
    let at = |n: &str| dir.path().join(n);
    let Some(max) = make(at("GS01.360"), "512x168", 2, true, "") else {
        return eprintln!("skipped: no ffmpeg");
    };
    let open = |s: &mut Session, f: &Path| s.open_path(f).unwrap();

    // A GoPro Max: both of its videos as one.
    open(&mut s, &max);
    let joined = Some((Projection::GoProMax, 512, 336));
    until(&mut s, "both halves", |s| seen(s) == joined);
    s.player.seek(1.0);
    let asked = Instant::now();
    until(&mut s, "plays on", |s| {
        asked.elapsed() > Duration::from_millis(300) && s.player.state().position > 1.2
    });
    // It goes round, too.
    s.player.set_ab(Some(0.4), Some(0.8));
    let (mut last, mut back) = (0.0, 0);
    until(&mut s, "around again", |s| {
        let at = s.player.state().position;
        back += (at < last - 0.2) as u32;
        last = at;
        back > 1
    });
    assert_eq!(seen(&s), joined);
    // Turned off, it stays off.
    s.set_3d(false);
    for _ in 0..20 {
        s.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(seen(&s), None);
    assert_eq!(s.three_d().projection, Projection::GoProMax);
    let c = s.export_choices();
    assert!(s.export_problem(&c).unwrap().contains("two halves"));

    // The next one is another matter.
    let plain = make(at("a.mp4"), "320x240", 1, true, "").unwrap();
    open(&mut s, &plain);
    until(&mut s, "a usual one", |s| {
        let shape = &s.player.state().shape;
        shape.width == 320 && shape.fps > 0.0
    });
    assert_eq!(seen(&s), None);
    assert!(
        s.info().starts_with("320×240 · 25 fps · H.264"),
        "{}",
        s.info()
    );

    // An Insta360 with both lenses in one file, and in one video.
    let x4 = make(at("VID_1_2_00_001.insv"), "320x320", 2, true, "").unwrap();
    open(&mut s, &x4);
    let joined = Some((Projection::TwoFisheyes, 640, 320));
    until(&mut s, "both lenses", |s| seen(s) == joined);
    let old = make(at("VID_old.insv"), "640x320", 1, true, "").unwrap();
    open(&mut s, &old);
    until(&mut s, "both in one", |s| seen(s) == joined);
    assert!(s.view().lenses.only.is_none());

    // And in two files, whichever is opened: the sound is in one of them.
    let one = make(at("VID_1_2_00_002.insv"), "320x320", 1, true, "").unwrap();
    let two = make(at("VID_1_2_10_002.insv"), "320x320", 1, false, "").unwrap();
    for f in [&one, &two] {
        open(&mut s, f);
        until(&mut s, "both files", |s| {
            seen(s) == joined && s.player.state().of("audio").any(|t| t.selected)
        });
        assert!(s.view().lenses.only.is_none());
    }
    // They count as one of the folder.
    open(&mut s, &one);
    s.step_file(1).unwrap();
    assert_eq!(s.file(), Some(old.as_path()));
    // Alone, half of the world.
    std::fs::remove_file(&two).unwrap();
    open(&mut s, &one);
    until(&mut s, "one lens", |s| {
        seen(s) == Some((Projection::TwoFisheyes, 320, 320))
    });
    assert_eq!(s.view().lenses.only, Some(0));

    for (name, how, says) in [
        ("pq.mp4", "smpte2084", "320×240 · 25 fps · HDR10 · H.264"),
        (
            "hlg.mp4",
            "arib-std-b67",
            "320×240 · 25 fps · HDR (HLG) · H.264",
        ),
    ] {
        let more = format!("-x264-params transfer={how}:colorprim=bt2020:colormatrix=bt2020nc");
        let f = make(at(name), "320x240", 1, false, &more).unwrap();
        open(&mut s, &f);
        until(&mut s, says, |s| s.info().starts_with(says));
    }
}
