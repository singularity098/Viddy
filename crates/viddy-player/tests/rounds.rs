//! Plays from A to B over and over and looks for pauses in between.

use std::path::Path;
use std::time::{Duration, Instant};
use viddy_core::enhance::Caps;
use viddy_core::export::Source;
use viddy_player::{Event, Options, Player};

/// Whole pictures `gop` apart: the further, the worse to go back into.
fn make(dir: &Path, name: &str, gop: &str) -> Option<std::path::PathBuf> {
    let f = dir.join(name);
    let ok = viddy_core::tools::get()
        .ffmpeg?
        .command()
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .args(["testsrc2=s=960x540:r=25:d=14", "-f", "lavfi", "-i"])
        .args(["sine=d=14", "-c:v", "libx264", "-preset", "veryfast"])
        .args(["-g", gop, "-keyint_min", gop, "-c:a", "aac"])
        .arg(&f)
        .status()
        .ok()?
        .success();
    ok.then_some(f)
}

struct Seen {
    rounds: u32,
    longest: Duration,
    events: Vec<Event>,
}

/// Watches for `secs`; the pauses between two places shown.
fn watch(p: &mut Player, secs: f64, (a, b): (f64, f64)) -> Seen {
    let start = Instant::now();
    let mut seen = Seen {
        rounds: 0,
        longest: Duration::ZERO,
        events: Vec::new(),
    };
    let (mut last, mut at) = (Instant::now(), p.state().position);
    while start.elapsed().as_secs_f64() < secs {
        seen.events.extend(p.poll());
        p.go_on();
        let now = p.state().position;
        if now != at {
            assert!(now > a && now < b + 0.1, "{now}");
            seen.rounds += u32::from(now < at - 0.5);
            seen.longest = seen.longest.max(last.elapsed());
            (last, at) = (Instant::now(), now);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    seen
}

fn until(p: &mut Player, what: &str, done: impl Fn(&Player) -> bool) {
    let start = Instant::now();
    while !done(p) {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "never: {what}; {:?}",
            p.state()
        );
        assert_eq!(p.poll().iter().find(|e| **e != Event::Loaded), None);
        p.go_on();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn goes_round_without_a_pause() {
    let _ = env_logger::try_init();
    let dir = tempfile::tempdir().unwrap();
    let mut p = match Player::new(Options {
        wake: Box::new(|| {}),
        mpv: vec![("vo".into(), "null".into()), ("ao".into(), "null".into())],
        caps: Caps::default(),
        shader_dir: dir.path().join("shaders"),
        hardware_decoding: false,
    }) {
        Ok(p) => p,
        Err(e) => return eprintln!("skipped: {e:#}"),
    };
    // (A .ts goes round as well, with pauses.)
    for (name, gop, pauses) in [("a, b;c%.mkv", "1000", false), ("d.ts", "50", true)] {
        let Some(file) = make(dir.path(), name, gop) else {
            return eprintln!("skipped: no ffmpeg");
        };
        let sub = dir.path().join("a.srt");
        std::fs::write(&sub, "1\n00:00:11,000 --> 00:00:11,500\nHello\n").unwrap();
        p.open(&Source::file(&file), "", 0.0, false);
        until(&mut p, "loaded", |p| {
            p.state().loaded && p.state().seekable && p.state().has_video()
        });
        p.add_subtitle(&sub.to_string_lossy(), "Mine", "en");
        until(&mut p, "subtitles", |p| p.state().of("sub").count() == 1);
        let tracks = p.state().tracks.clone();

        p.seek(12.0);
        p.set_ab(Some(10.5), Some(12.0));
        // The first time takes a moment, the rounds after it none.
        until(&mut p, "round", |p| p.state().position < 11.5);
        let limits = (if pauses { 9.5 } else { 10.45 }, 12.0);
        watch(&mut p, 1.0, limits);
        let s = watch(&mut p, 4.0, limits);
        eprintln!("{name}: {} rounds, longest {:?}", s.rounds, s.longest);
        assert!(s.rounds >= 2 && s.events.is_empty(), "{:?}", s.events);
        assert!(
            pauses || s.longest < Duration::from_millis(250),
            "{:?}",
            s.longest
        );
        assert!((p.state().duration - 14.0).abs() < 0.2);
        assert_eq!(p.state().tracks, tracks);

        // Within it, then out of it, then without it.
        p.seek(11.0);
        until(&mut p, "sought", |p| p.state().position > 11.05);
        p.seek(5.0);
        // (In a .ts, mpv may land on the picture after, 6.0.)
        until(&mut p, "outside", |p| {
            (5.2..7.0).contains(&p.state().position)
        });
        assert_eq!(p.state().of("sub").filter(|t| t.selected).count(), 1);
        p.seek(11.5);
        until(&mut p, "back in", |p| p.state().position < 11.4);
        until(&mut p, "on", |p| p.state().position > 11.0);
        p.clear_ab();
        until(&mut p, "past B", |p| p.state().position > 12.2);
        p.stop();
    }
}
