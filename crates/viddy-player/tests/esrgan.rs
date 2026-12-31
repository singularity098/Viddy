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
        interlaced: false,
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

    // The filter works on several at once: still each one comes out, in its
    // place and at its time. (A bar moves, stands still, and jumps.)
    let several = |filters: &str| {
        let out = ffmpeg
            .command()
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .arg("color=gray:s=96x64:r=5:d=1.4,format=rgba,drawbox=c=white:t=fill:w=16:enable='lt(n,2)',drawbox=c=white:t=fill:x=64:w=16:enable='gte(n,4)'")
            .args(["-vf", filters, "-pix_fmt", "gray", "-f", "framecrc", "-c:v"])
            .args(["rawvideo", "-"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{filters}");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let rows = text.lines().filter(|l| !l.starts_with('#'));
        rows.map(|l| {
            let mut f = l.split(',').map(|x| x.trim().to_string());
            (f.nth(2).unwrap(), f.nth(2).unwrap())
        })
        .collect::<Vec<_>>()
    };
    let shape = VideoShape {
        width: 96,
        height: 64,
        fps: 5.0,
        interlaced: false,
    };
    let filters = Enhancements {
        upscaler: Upscaler::EsrganDrawn,
        ..Default::default()
    }
    .export_filters(&shape, (192, 128), caps, None, false);
    let (plain, drawn) = (several("null"), several(&filters.join(",")));
    let times = |v: &[(String, String)]| v.iter().map(|x| x.0.clone()).collect::<Vec<_>>();
    assert_eq!(times(&plain), times(&drawn));
    for i in 1..plain.len() {
        let same = |v: &[(String, String)]| v[i].1 == v[i - 1].1;
        assert_eq!(same(&plain), same(&drawn), "picture {i}");
    }

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("clip.mkv");
    let made = ffmpeg
        .command()
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .args(["testsrc2=s=48x32:r=5:d=20", "-c:v", "mpeg4", "-g", "600"])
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
    // A seek goes through everything since the last whole picture (here, all of
    // it): far more than can be drawn in this time without a GPU.
    // Also when it comes right after another, as on a click in the timeline.
    for (to, after) in [(18.0, None), (17.0, Some(0)), (18.0, Some(150))] {
        p.pause(true);
        let start = Instant::now();
        if let Some(ms) = after {
            p.seek_roughly(to);
            std::thread::sleep(Duration::from_millis(ms));
        }
        p.seek(to);
        std::thread::sleep(Duration::from_millis(50));
        p.poll();
        p.pause(false);
        while !(to + 0.5..to + 1.9).contains(&p.state().position) {
            p.poll();
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "does not seek to {to} ({after:?}): {:?}",
                p.state()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        eprintln!("the seek to {to} ({after:?}) took {:?}", start.elapsed());
    }
    // So does turning it on, and opening a file part of the way in.
    let on = Enhancements {
        upscaler: Upscaler::EsrganDrawn,
        ..Default::default()
    };
    for reopen in [false, true] {
        p.set_enhancements(&Enhancements::default());
        p.pause(true);
        p.seek(17.0);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(500) {
            p.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        let start = Instant::now();
        p.set_enhancements(&on);
        if reopen {
            p.open(&Source::file(&file), "", 17.0, false);
        }
        p.pause(false);
        while !(17.6..19.0).contains(&p.state().position) {
            p.poll();
            p.go_on();
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "does not go on (reopened: {reopen}): {:?}",
                p.state()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        eprintln!("going on (reopened: {reopen}) took {:?}", start.elapsed());
    }
}
