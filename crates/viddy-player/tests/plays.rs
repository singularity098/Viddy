//! Plays small files made with ffmpeg, without a window. Skipped where
//! there is no libmpv or ffmpeg.

use std::path::Path;
use std::time::{Duration, Instant};
use viddy_core::enhance::{Caps, Enhancements, Interpolation, Upscaler};
use viddy_core::export::Source;
use viddy_player::{Event, Options, Player};

fn make(dir: &Path) -> Option<std::path::PathBuf> {
    let f = dir.join("clip.mkv");
    let ok = viddy_core::tools::get()
        .ffmpeg?
        .command()
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=320x240:r=25:d=2",
        ])
        .args([
            "-f", "lavfi", "-i", "sine=d=2", "-c:v", "libx264", "-g", "10",
        ])
        .args(["-c:a", "aac"])
        .arg(&f)
        .status()
        .ok()?
        .success();
    ok.then_some(f)
}

fn until(p: &mut Player, what: &str, mut done: impl FnMut(&Player, &[Event]) -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(8) {
        let e = p.poll();
        p.go_on();
        if done(p, &e) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("never: {what}; {:?}", p.state());
}

#[test]
fn plays_seeks_steps_and_repeats() {
    let _ = env_logger::try_init();
    viddy_player::prepare();
    let dir = tempfile::tempdir().unwrap();
    let o = Options {
        wake: Box::new(|| {}),
        mpv: vec![("vo".into(), "null".into()), ("ao".into(), "null".into())],
        caps: Caps {
            filters: true,
            motion: false,
            rife: false,
            esrgan: false,
            esrgan_speed: [0; 2],
            compute: true,
            dolby_vision: false,
        },
        shader_dir: dir.path().join("shaders"),
        hardware_decoding: true,
    };
    let mut p = match Player::new(o) {
        Ok(p) => p,
        Err(e) => return eprintln!("skipped: {e:#}"),
    };
    let Some(file) = make(dir.path()) else {
        return eprintln!("skipped: no ffmpeg");
    };
    p.open(&Source::file(&file), "", 0.0, true);
    until(&mut p, "loaded", |p, _| {
        p.state().loaded && p.state().shape.fps > 0.0 && p.state().has_video()
    });
    assert_eq!(p.state().shape.width, 320);
    assert_eq!(p.state().of("audio").count(), 1);

    p.seek(1.0);
    // (The position is the one asked for at once: give it time to be so.)
    let asked = Instant::now();
    until(&mut p, "sought", |p, _| {
        asked.elapsed() > Duration::from_millis(400) && (p.state().position - 1.0).abs() < 0.03
    });
    p.step(false);
    until(&mut p, "one frame on", |p, _| {
        (p.state().position - 1.04).abs() < 0.005
    });
    assert!(p.state().paused);

    // A and B, then playing never leaves them.
    p.set_ab(Some(0.4), Some(0.8));
    p.seek(0.4);
    p.pause(false);
    let mut back = false;
    let mut last = 0.0;
    until(&mut p, "around again", |p, _| {
        let at = p.state().position;
        back |= at < last - 0.2;
        last = at;
        assert!(at < 1.2 && !p.state().ended, "{at}");
        back
    });
    p.clear_ab();

    let mut e = Enhancements {
        interpolation: Interpolation::Motion,
        upscaler: Upscaler::Fsr1,
        crop_top: 10.0,
        ..Default::default()
    };
    p.set_repeat(true);
    p.set_enhancements(&e);
    until(&mut p, "twice the frames", |p, _| {
        p.state().shown_fps > 45.0
    });
    p.set_repeat(false);
    e.interpolation = Interpolation::Off;
    p.set_enhancements(&e);
    p.set_speed(2.0);
    p.set_pitch(3);
    until(&mut p, "the end", |_, e| e.contains(&Event::Ended));

    p.open(&Source::file(Path::new("/nowhere.mkv")), "", 0.0, false);
    until(&mut p, "failed", |_, e| {
        e.iter().any(|e| matches!(e, Event::Failed(_)))
    });
}

/// Filmed with a phone held upright: stored lying, with a word on turning it.
#[test]
fn knows_which_way_up() {
    viddy_player::prepare();
    let dir = tempfile::tempdir().unwrap();
    let o = Options {
        wake: Box::new(|| {}),
        mpv: vec![("vo".into(), "null".into()), ("ao".into(), "null".into())],
        caps: Caps::default(),
        shader_dir: dir.path().join("shaders"),
        hardware_decoding: false,
    };
    let mut p = match Player::new(o) {
        Ok(p) => p,
        Err(e) => return eprintln!("skipped: {e:#}"),
    };
    let Some(lying) = make(dir.path()) else {
        return eprintln!("skipped: no ffmpeg");
    };
    let upright = dir.path().join("upright.mp4");
    let made = viddy_core::tools::get().ffmpeg.is_some_and(|f| {
        f.command()
            .args(["-v", "error", "-display_rotation", "90", "-i"])
            .arg(&lying)
            .args(["-c", "copy"])
            .arg(&upright)
            .status()
            .is_ok_and(|s| s.success())
    });
    if !made {
        return eprintln!("skipped: this ffmpeg can't say how a video is turned");
    }
    for (file, aspect) in [(&lying, 4.0 / 3.0), (&upright, 0.75)] {
        p.open(&Source::file(file), "", 0.0, true);
        until(&mut p, "its shape", |p, _| p.state().aspect > 0.0);
        // Right from the first.
        assert!((p.state().shown_aspect() - aspect).abs() < 0.01);
    }
}
