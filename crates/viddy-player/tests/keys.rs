//! What the keys do: deinterlacing, chapters, subtitles, and all there is to
//! tell of a video. Skipped where there is no libmpv or ffmpeg.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use viddy_core::enhance::{Caps, Deinterlace};
use viddy_core::export::Source;
use viddy_player::session::{JobState, Repeat, Session};

/// 25 pictures a second of two moments each, three chapters, and subtitles.
/// `told`: the file says that it is interlaced.
fn make(dir: &Path, told: bool) -> Option<PathBuf> {
    let (srt, meta) = (dir.join("a.srt"), dir.join("chapters"));
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:06,000\nHello\n").ok()?;
    let mut chapters = ";FFMETADATA1\n".to_string();
    for (from, name) in [(0, "The Start"), (2, "The Middle"), (4, "Chapter 3")] {
        chapters += &format!(
            "[CHAPTER]\nTIMEBASE=1/1\nSTART={from}\nEND={}\ntitle={name}\n",
            from + 2
        );
    }
    std::fs::write(&meta, chapters).ok()?;
    let f = dir.join(if told { "tv.mkv" } else { "silent.mkv" });
    let fields = if told { "" } else { ",setfield=prog" };
    let codec = if told {
        "-c:v mpeg2video -flags +ilme+ildct -b:v 4M"
    } else {
        "-c:v libx264 -preset ultrafast"
    };
    let ok = viddy_core::tools::get()
        .ffmpeg?
        .command()
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .args(["testsrc2=s=720x576:r=50:d=6", "-f", "lavfi", "-i"])
        .args(["sine=d=6", "-i"])
        .arg(&srt)
        .arg("-i")
        .arg(&meta)
        .args("-map 0 -map 1 -map 2 -map 2 -map_chapters 3".split(' '))
        .arg("-vf")
        .arg(format!("interlace=scan=tff{fields}"))
        .args(codec.split(' '))
        .args("-c:a aac -c:s srt -metadata:s:a:0 language=eng".split(' '))
        .args("-metadata:s:s:0 language=eng -metadata:s:s:1 language=ger".split(' '))
        .args("-disposition:s:0 default".split(' '))
        .arg(&f)
        .status()
        .ok()?
        .success();
    ok.then_some(f)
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

fn row(s: &Session, section: &str, name: &str) -> String {
    let all = s.details();
    let rows = all.iter().find(|x| x.title == section).map(|x| &x.rows);
    let row = rows.and_then(|r| r.iter().find(|r| r.0 == name));
    row.map(|r| r.1.clone()).unwrap_or_default()
}

#[test]
fn what_the_keys_do() {
    let _ = env_logger::try_init();
    viddy_player::prepare();
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("VIDDY_HOME", dir.path().join("home"));
    let null = [("vo", "null"), ("ao", "null")].map(|(k, v)| (k.to_string(), v.to_string()));
    let caps = Caps {
        filters: true,
        ..Caps::default()
    };
    let mut s = match Session::new(Arc::new(|| {}), null.to_vec(), caps) {
        Ok(s) => s,
        Err(e) => return eprintln!("skipped: {e:#}"),
    };
    let (Some(tv), Some(silent)) = (make(dir.path(), true), make(dir.path(), false)) else {
        return eprintln!("skipped: no ffmpeg");
    };
    assert_eq!(s.cycle_ab(), "Open a video first");
    assert_eq!(s.toggle_repeat(), "Repeat: the whole video");

    // It says that it is interlaced, and is deinterlaced: 50 pictures.
    s.open_path(&tv).unwrap();
    until(&mut s, "deinterlaced", |s| {
        s.deinterlacing() && s.player.state().shown_fps > 45.0
    });
    assert!(s.info().contains("50 fps · deinterlaced"), "{}", s.info());
    s.set_deinterlace(Deinterlace::Off);
    until(&mut s, "as it is", |s| {
        !s.deinterlacing() && s.player.state().shown_fps < 30.0
    });
    let said = s.cycle_deinterlace();
    assert_eq!(said, "Deinterlacing: Auto (this video is interlaced)");
    until(&mut s, "deinterlaced again", |s| {
        s.player.state().shown_fps > 45.0
    });

    // All there is to tell of it.
    s.refresh_details();
    until(&mut s, "details", |s| {
        s.refresh_details();
        !row(s, "Video", "Bit depth").is_empty()
            && !row(s, "Video", "Bitrate").is_empty()
            && !row(s, "Sound and subtitles", "Channels").is_empty()
    });
    for x in s.details() {
        println!("{}", x.title);
        for (n, v) in x.rows {
            println!("    {n}: {v}");
        }
    }
    assert_eq!(row(&s, "File", "Container"), "Matroska");
    assert_eq!(row(&s, "Video", "Scan"), "Interlaced");
    assert_eq!(row(&s, "Video", "Bit depth"), "8-bit");
    assert_eq!(
        row(&s, "Enhancements", "Deinterlacing"),
        "Auto: 25 → 50 fps, on the CPU"
    );
    assert!(row(&s, "Sound and subtitles", "Track").starts_with("English"));

    // An export is of whole pictures too.
    let mut c = s.export_choices();
    (c.name, c.dir, c.hardware) = ("out".into(), dir.path().into(), false);
    s.start_export(&c).unwrap();
    until(&mut s, "exported", |s| {
        s.jobs()[0].state != JobState::Running
    });
    let job = s.jobs()[0].clone();
    assert_eq!(job.state, JobState::Done, "{}", job.text);
    let target = Source {
        url: s.job_file(job.id).unwrap().to_string_lossy().into_owned(),
        ..Source::default()
    };
    let made = viddy_core::probe::probe(&target).unwrap();
    let video = made.video().unwrap();
    assert!((video.fps - 50.0).abs() < 0.1 && !video.interlaced);

    // Chapters. (Paused: where it is stays.)
    s.player.pause(true);
    s.player.seek(0.5);
    assert_eq!(s.step_chapter(1), "Chapter 2: The Middle");
    assert_eq!(s.player.state().position, 2.0);
    assert_eq!(s.step_chapter(1), "Chapter 3 of 3");
    assert_eq!(s.step_chapter(1), "This is the last chapter");
    assert_eq!(s.step_chapter(-1), "Chapter 2: The Middle");
    assert_eq!(s.place(), "0:02 of 0:06 (33 %) · Chapter 2: The Middle");

    // One button for both repeats, one of them at a time.
    assert_eq!(s.press_repeat(), "Repeat: off");
    s.pick_repeat(Repeat::Video);
    assert!(s.pick_repeat(Repeat::Part).contains("sets A"));
    assert!(!s.settings.repeat && s.settings.repeat_part);
    assert!(s.press_repeat().starts_with("A is at 0:02"));
    s.player.seek(4.0);
    assert_eq!(s.press_repeat(), "Repeating 0:02 to 0:04");
    assert_eq!(s.ab_range(), Some((2.0, 4.0)));
    s.pick_repeat(Repeat::Video);
    assert!(s.settings.repeat && s.ab_range().is_none());
    s.pick_repeat(Repeat::Part);
    s.press_repeat();
    s.pick_repeat(Repeat::Off);
    assert!(!s.settings.repeat_part && s.player.state().ab == (None, None));
    s.player.seek(2.0);

    // Subtitles: around, with none among them.
    s.pick_subtitle(None);
    until(&mut s, "no subtitles", |s| s.subtitle().is_none());
    assert_eq!(s.toggle_subtitles(), "No subtitles are chosen");
    assert!(s.step_subtitle(1).starts_with("Subtitles: eng"));
    until(&mut s, "the first", |s| s.subtitle() == Some(0));
    assert_eq!(s.toggle_subtitles(), "Subtitles hidden");
    assert!(s.step_subtitle(1).ends_with("(2 of 2)") && !s.subtitles_hidden());
    until(&mut s, "the second", |s| s.subtitle() == Some(1));
    assert_eq!(s.step_subtitle(1), "Subtitles: off");
    assert!(s.step_sound().ends_with("(the only one)"));

    assert_eq!(s.step_speed(1), "Speed 1.1×");
    s.set_speed(1.0);
    assert_eq!(s.step_fill(-1), "The whole picture");

    // One that does not say it is left alone, until it is asked for.
    s.player.pause(false);
    s.open_path(&silent).unwrap();
    until(&mut s, "the other", |s| {
        s.player.state().loaded && s.player.state().shown_fps > 20.0
    });
    assert!(!s.deinterlacing());
    assert_eq!(s.cycle_deinterlace(), "Deinterlacing: On");
    until(&mut s, "deinterlaced by hand", |s| {
        s.player.state().shown_fps > 45.0
    });
}
