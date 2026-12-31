//! Real-ESRGAN in a playing video and in FFmpeg. Skipped where it or a GPU
//! for it is missing, unless VIDDY_NEEDS_ALL is set.

use std::time::{Duration, Instant};
use viddy_core::enhance::{Enhancements, Upscaler, VideoShape};
use viddy_core::export::Source;
use viddy_player::{Event, Options, Player};

#[test]
fn draws_a_larger_picture() {
    let _ = env_logger::try_init();
    viddy_player::prepare();
    let must = std::env::var_os("VIDDY_NEEDS_ALL").is_some();
    let (caps, gpu) = viddy_player::find_caps();
    if !caps.esrgan {
        assert!(!must, "Real-ESRGAN does not work here");
        return eprintln!("skipped: no Real-ESRGAN");
    }
    eprintln!("Real-ESRGAN on {gpu:?}");
    let ffmpeg = viddy_core::tools::get().ffmpeg.expect("ffmpeg");
    let shape = VideoShape {
        width: 48,
        height: 32,
        fps: 5.0,
    };
    // One picture through it, and one with its pixels only repeated.
    let picture = |filters: &str| {
        let out = ffmpeg
            .command()
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=48x32:r=5"])
            .args(["-frames:v", "1", "-vf", filters])
            .args(["-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{filters}");
        assert_eq!(out.stdout.len(), 96 * 64 * 3, "{filters}");
        out.stdout
    };
    let plain = picture("format=rgba,scale=96:64:flags=neighbor");
    let mut drawn = Vec::new();
    for upscaler in [Upscaler::EsrganFilm, Upscaler::EsrganDrawn] {
        let e = Enhancements {
            upscaler,
            ..Default::default()
        };
        let filters = e.export_filters(&shape, (96, 64), caps, None, false);
        let filters: Vec<_> = filters
            .into_iter()
            .filter(|f| !f.starts_with("format=yuv"))
            .collect();
        let p = picture(&filters.join(","));
        let off: u64 = p
            .iter()
            .zip(&plain)
            .map(|(a, b)| a.abs_diff(*b) as u64)
            .sum();
        let off = off as f64 / p.len() as f64;
        // Another picture than the plain one, but of the same thing.
        assert!((0.5..40.0).contains(&off), "{upscaler:?}: {off}");
        drawn.push(p);
    }
    assert_ne!(drawn[0], drawn[1], "both networks draw the same");

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("clip.mkv");
    let made = ffmpeg
        .command()
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .args(["testsrc2=s=48x32:r=5:d=20", "-c:v", "ffv1"])
        .arg(&file)
        .status()
        .unwrap();
    assert!(made.success());
    let mut p = Player::new(Options {
        wake: Box::new(|| {}),
        mpv: vec![("vo".into(), "null".into()), ("ao".into(), "null".into())],
        caps,
        shader_dir: dir.path().join("shaders"),
        hardware_decoding: false,
    })
    .unwrap();
    p.set_enhancements(&Enhancements {
        upscaler: Upscaler::EsrganDrawn,
        ..Default::default()
    });
    p.open(&Source::file(&file), "", 0.0, false);
    let start = Instant::now();
    while p.state().position < 0.5 {
        for e in p.poll() {
            assert!(!matches!(e, Event::Trouble(_)), "{e:?}");
        }
        p.go_on();
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "does not play: {:?}",
            p.state()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
