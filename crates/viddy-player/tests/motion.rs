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
            .args(["-v", "error", "-i"])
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
