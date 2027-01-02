//! The sound and the subtitles in the language one wants, and the view.
//! Skipped where there is no libmpv or ffmpeg.

use std::path::Path;
use std::time::{Duration, Instant};
use viddy_core::enhance::Caps;
use viddy_core::export::Source;
use viddy_core::settings::ReplayGain;
use viddy_player::{Options, Player};

/// English and Japanese sound, English and German subtitles; the first of
/// each is the one marked as usual.
fn make(dir: &Path) -> Option<std::path::PathBuf> {
    let f = dir.join("clip.mkv");
    let srt = dir.join("a.srt");
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nHello\n").ok()?;
    let ok = viddy_core::tools::get()
        .ffmpeg?
        .command()
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .args(["testsrc2=s=320x240:r=25:d=1", "-f", "lavfi", "-i"])
        .args(["sine=d=1", "-i"])
        .arg(&srt)
        .args("-map 0 -map 1 -map 1 -map 2 -map 2 -c:v libx264 -c:a aac -c:s srt".split(' '))
        .args("-metadata:s:a:0 language=eng -metadata:s:a:1 language=jpn".split(' '))
        .args("-metadata:s:s:0 language=eng -metadata:s:s:1 language=ger".split(' '))
        .args("-disposition:a:0 default -disposition:s:0 default".split(' '))
        .arg(&f)
        .status()
        .ok()?
        .success();
    ok.then_some(f)
}

/// The languages of the sound and the subtitles that play.
fn chosen(p: &mut Player, file: &Path) -> (String, String) {
    p.open(&Source::file(file), "", 0.0, true);
    let start = Instant::now();
    let mut settled = None;
    while start.elapsed() < Duration::from_secs(8) {
        p.poll();
        p.go_on();
        if p.state().loaded && p.state().of("sub").count() == 2 {
            // (The tracks are chosen a moment after they are known.)
            let at = *settled.get_or_insert_with(Instant::now);
            if at.elapsed() > Duration::from_millis(300) {
                let of = |kind| {
                    let mut on = p.state().of(kind).filter(|t| t.selected);
                    on.next().map_or(String::new(), |t| t.lang.clone())
                };
                return (of("audio"), of("sub"));
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("never loaded; {:?}", p.state());
}

#[test]
fn speaks_the_language_wanted() {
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
            vapoursynth: false,
        },
        shader_dir: dir.path().join("shaders"),
        hardware_decoding: false,
    };
    let mut p = match Player::new(o) {
        Ok(p) => p,
        Err(e) => return eprintln!("skipped: {e:#}"),
    };
    let Some(file) = make(dir.path()) else {
        return eprintln!("skipped: no ffmpeg");
    };
    let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(chosen(&mut p, &file).0, "eng");
    p.set_languages("ja", "de");
    assert_eq!(chosen(&mut p, &file), pair("jpn", "ger"));
    p.set_languages("en", viddy_core::lang::NONE);
    assert_eq!(chosen(&mut p, &file), pair("eng", ""));
    // One the video doesn't have: its own first.
    p.set_languages("fr", "");
    assert_eq!(chosen(&mut p, &file).0, "eng");

    for r in ReplayGain::ALL {
        p.set_replaygain(r);
    }
}
