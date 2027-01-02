//! The motion filter (MVTools) in a playing video and in an export, with
//! whichever FFmpeg there is. Skipped where the filter is missing, unless
//! VIDDY_NEEDS_ALL is set.

use std::time::{Duration, Instant};
use viddy_core::enhance::{Enhancements, Interpolation, VideoShape};
use viddy_core::export::Source;
use viddy_player::{Options, Player};

#[test]
fn follows_what_moves() {
    let _ = env_logger::try_init();
    viddy_player::prepare();
    let must = std::env::var_os("VIDDY_NEEDS_ALL").is_some();
    let (caps, _) = viddy_player::find_caps();
    if !caps.motion {
        assert!(!must, "the motion filter does not work here");
        return eprintln!("skipped: no motion filter");
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("clip.mkv");
    let ffmpeg = viddy_core::tools::get().ffmpeg.expect("ffmpeg");
    // A textured square, 8 pixels further to the right in each picture.
    let made = ffmpeg
        .command()
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .args(["color=0x404040:s=320x192:r=10:d=3", "-f", "lavfi", "-i"])
        .args(["testsrc2=s=64x64:r=10:d=0.1,loop=-1:1"])
        .args([
            "-filter_complex",
            "[0][1]overlay=x=n*8:y=64:shortest=1,format=yuv444p",
        ])
        .args(["-c:v", "ffv1"])
        .arg(&file)
        .status()
        .unwrap();
    assert!(made.success());

    let e = Enhancements {
        interpolation: Interpolation::Motion,
        ..Default::default()
    };
    let shape = VideoShape {
        width: 320,
        height: 192,
        fps: 10.0,
        interlaced: false,
    };
    let filters = e.export_filters(&shape, (320, 192), caps, None, false);
    let grey = |filters: &str| {
        let out = ffmpeg
            .command()
            .args(["-v", "error", "-i"])
            .arg(&file)
            .args(["-vf", &format!("{filters},format=gray")])
            .args(["-fps_mode", "passthrough", "-f", "rawvideo", "-"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{:?}", out);
        out.stdout
            .chunks(320 * 192)
            .map(<[u8]>::to_vec)
            .collect::<Vec<_>>()
    };
    let (own, all) = (grey("null"), grey(&filters.join(",")));
    // Twice as many, the first of them before the video begins.
    assert_eq!(all.len(), own.len() * 2);
    let apart = |a: &[u8], b: &[u8]| {
        a.iter()
            .zip(b)
            .map(|(a, b)| a.abs_diff(*b) as f64)
            .sum::<f64>()
            / a.len() as f64
    };
    // The video's own pictures are among them as they were.
    let i = 10;
    assert!(apart(&all[i * 2 + 1], &own[i]) < 2.0);
    // The one between two has the square halfway: 4 pixels further.
    let halfway: Vec<u8> = own[i]
        .chunks(320)
        .flat_map(|line| (0..320).map(|x: usize| line[x.saturating_sub(4)]))
        .collect();
    let between = &all[i * 2 + 2];
    assert!(
        apart(between, &halfway) < 2.0,
        "{}",
        apart(between, &halfway)
    );
    let blended: Vec<u8> = own[i]
        .iter()
        .zip(&own[i + 1])
        .map(|(a, b)| ((*a as u16 + *b as u16) / 2) as u8)
        .collect();
    assert!(apart(between, &halfway) * 2.0 < apart(&blended, &halfway));

    // A graphics chip draws the very same as the processor. (Any will do here,
    // also one that is software; where there is none, nothing says it draws.)
    let drawn = |chip: &str| {
        let out = ffmpeg
            .command()
            .env("VIDDY_MOTION_GPU", chip)
            // (Long enough for the chip to start meanwhile.)
            .args(["-v", "error", "-stream_loop", "15", "-i"])
            .arg(&file)
            .args(["-vf", &filters.join(","), "-f", "rawvideo", "-"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{:?}", out.status);
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        (out.stdout, said)
    };
    let ((cpu, quiet), (gpu, said)) = (drawn("off"), drawn("any"));
    assert!(!quiet.contains("viddy_motion"), "{quiet}");
    assert!(said.contains("draws\n") || !must, "no chip: {said}");
    assert!(!said.contains("the processor draws"), "{said}");
    assert!(cpu == gpu, "the chip draws something else");

    let mut p = Player::new(Options {
        wake: Box::new(|| {}),
        mpv: vec![("vo".into(), "null".into()), ("ao".into(), "null".into())],
        caps,
        shader_dir: dir.path().join("shaders"),
        hardware_decoding: false,
    })
    .unwrap();
    p.open(&Source::file(&file), "", 0.0, false);
    p.set_repeat(true);
    let start = Instant::now();
    let mut set = false;
    let mut sought = false;
    while !sought || p.state().shown_fps < 18.0 {
        p.poll();
        p.go_on();
        if !set && p.state().loaded && p.state().shape.fps > 0.0 {
            set = true;
            p.set_enhancements(&e);
        }
        if !sought && p.state().shown_fps > 18.0 {
            sought = true;
            p.seek(1.0);
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "never twice the frames: {:?}",
            p.state()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A title that stands still on a moving picture stays as it is, and where
/// another scene begins the picture changes at once.
#[test]
fn leaves_titles_and_cuts() {
    let _ = env_logger::try_init();
    viddy_player::prepare();
    let (caps, _) = viddy_player::find_caps();
    if !caps.motion {
        let must = std::env::var_os("VIDDY_NEEDS_ALL").is_some();
        assert!(!must, "the motion filter does not work here");
        return eprintln!("skipped: no motion filter");
    }
    const W: usize = 320;
    const H: usize = 192;
    const CUT: usize = 10;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("clip.mkv");
    let ffmpeg = viddy_core::tools::get().ffmpeg.expect("ffmpeg");
    // Patches that go 20 pixels to the left in each picture, a title on them;
    // then something else.
    let made = ffmpeg
        .command()
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .args(["nullsrc=s=40x24:r=10:d=0.1,geq=lum='random(1)*160':cb=128:cr=128"])
        .args(["-f", "lavfi", "-i", "testsrc2=s=128x32:r=10:d=0.1"])
        .args(["-f", "lavfi", "-i", "smptebars=s=320x192:r=10:d=1"])
        .args([
            "-filter_complex",
            "[0]scale=640:384:flags=bicubic,loop=9:1,setpts=N/10/TB,fps=10,\
             crop=320:192:n*20:90[moving];[1]loop=9:1,setpts=N/10/TB,fps=10[title];\
             [moving][title]overlay=96:128,format=yuv444p,setsar=1[a];\
             [2]format=yuv444p,setsar=1[b];[a][b]concat",
        ])
        .args(["-c:v", "ffv1"])
        .arg(&file)
        .status()
        .unwrap();
    assert!(made.success());
    let e = Enhancements {
        interpolation: Interpolation::Motion,
        ..Default::default()
    };
    let shape = VideoShape {
        width: W as u32,
        height: H as u32,
        fps: 10.0,
        interlaced: false,
    };
    let filters = e.export_filters(&shape, (W as u32, H as u32), caps, None, false);
    let grey = |filters: &str| {
        let out = ffmpeg
            .command()
            .args(["-v", "error", "-i"])
            .arg(&file)
            .args(["-vf", &format!("{filters},format=gray")])
            .args(["-fps_mode", "passthrough", "-f", "rawvideo", "-"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{:?}", out);
        out.stdout
            .chunks(W * H)
            .map(<[u8]>::to_vec)
            .collect::<Vec<_>>()
    };
    let (own, all) = (grey("null"), grey(&filters.join(",")));
    assert_eq!(own.len(), 2 * CUT);
    let apart = |a: &[u8], b: &[u8], x: std::ops::Range<usize>, y: std::ops::Range<usize>| {
        let size = (x.len() * y.len()) as f64;
        y.flat_map(|y| x.clone().map(move |x| y * W + x))
            .map(|i| a[i].abs_diff(b[i]) as f64)
            .sum::<f64>()
            / size
    };
    // (The picture after the video's own one `i`.)
    let after = |i: usize| &all[i * 2 + 2];
    let mut title = 0.0;
    for (i, own) in own.iter().enumerate().take(CUT - 2).skip(2) {
        title += apart(after(i), own, 96..224, 128..160) / (CUT - 4) as f64;
        // (Around it, things do move.)
        let moved = apart(after(i), own, 0..W, 0..96);
        assert!(moved > 4.0, "{moved}");
    }
    assert!(title < 4.0, "the title is {title} off");
    let (left, right) = (&own[CUT - 1], &own[CUT]);
    assert!(apart(left, right, 0..W, 0..H) > 20.0);
    let off = apart(after(CUT - 1), left, 0..W, 0..H);
    assert!(off < 2.0, "morphs across a cut: {off}");
}
