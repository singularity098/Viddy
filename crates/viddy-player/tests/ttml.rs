//! TTML subtitles beside a video are converted and shown. Skipped where there
//! is no libmpv or ffmpeg.

use std::sync::Arc;
use std::time::{Duration, Instant};
use viddy_core::enhance::Caps;
use viddy_player::session::{Notice, Session};

#[test]
fn shows_ttml_beside_the_video() {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("VIDDY_HOME", dir.path().join("home"));
    let null = ["vo", "ao"].map(|o| (o.to_string(), "null".to_string()));
    let mut s = match Session::new(Arc::new(|| {}), null.to_vec(), Caps::default()) {
        Ok(s) => s,
        Err(e) => return eprintln!("skipped: {e:#}"),
    };
    let film = dir.path().join("film.mkv");
    let made = viddy_core::tools::get().ffmpeg.is_some_and(|f| {
        let mut c = f.command();
        c.args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=64x64:d=2"]);
        c.arg(&film).status().is_ok_and(|s| s.success())
    });
    if !made {
        return eprintln!("skipped: no ffmpeg");
    }
    let beside = dir.path().join("film.en.ttml");
    let text = r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div>
        <p begin="0s" end="1s">Hello</p></div></body></tt>"#;
    std::fs::write(&beside, text).unwrap();

    s.open_path(&film).unwrap();
    let start = Instant::now();
    while s.subtitle().is_none() {
        assert!(start.elapsed() < Duration::from_secs(8), "never shown");
        assert_eq!(s.poll(), []);
        std::thread::sleep(Duration::from_millis(5));
    }
    // Once: as the track, no longer as the file to choose.
    let labels: Vec<String> = s.subtitles().into_iter().map(|s| s.0).collect();
    assert_eq!(labels, ["film.en.ttml · SUBRIP"]);

    // One that is broken is said to be.
    std::fs::write(&beside, "nothing").unwrap();
    s.add_subtitle_file(&beside);
    let said = s.poll();
    assert!(
        matches!(&said[..], [Notice::Toast(t, true)] if t.starts_with("film.en.ttml can't")),
        "{said:?}"
    );
}
