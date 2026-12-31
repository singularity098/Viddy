//! RIFE in a playing video, with whichever FFmpeg the player uses. Skipped
//! where RIFE or a GPU for it is missing, unless VIDDY_NEEDS_ALL is set.

use std::time::{Duration, Instant};
use viddy_core::enhance::{Enhancements, Interpolation};
use viddy_core::export::Source;
use viddy_player::{Options, Player};

#[test]
fn doubles_the_frames() {
    let _ = env_logger::try_init();
    viddy_player::prepare();
    let must = std::env::var_os("VIDDY_NEEDS_ALL").is_some();
    let (caps, gpu) = viddy_player::find_caps();
    if !caps.rife {
        assert!(!must, "RIFE does not work here");
        return eprintln!("skipped: no RIFE");
    }
    eprintln!("RIFE on {gpu:?}");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("clip.mkv");
    let made = viddy_core::tools::get()
        .ffmpeg
        .expect("ffmpeg")
        .command()
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .args(["testsrc2=s=64x64:r=10:d=3", "-c:v", "ffv1"])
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
    p.open(&Source::file(&file), "", 0.0, false);
    p.set_repeat(true);
    let start = Instant::now();
    let mut set = false;
    while p.state().shown_fps < 18.0 {
        p.poll();
        p.go_on();
        if !set && p.state().loaded && p.state().shape.fps > 0.0 {
            set = true;
            p.set_enhancements(&Enhancements {
                interpolation: Interpolation::Rife,
                ..Default::default()
            });
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "never twice the frames: {:?}",
            p.state()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
