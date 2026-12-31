//! A video on a network share, from signing in to playing it, against a real
//! server: Samba's. Skipped where there is none, or no libmpv or ffmpeg.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use viddy_android::*;

#[path = "../../smb-shares/tests/samba/mod.rs"]
mod samba;
use samba::{Samba, PASSWORD};

#[derive(Default)]
struct Seen {
    now: Option<NowState>,
    settings: Option<SettingsState>,
    toasts: Vec<String>,
}

struct Collect(Arc<Mutex<Seen>>);

impl Listener for Collect {
    fn now(&self, s: NowState) {
        self.0.lock().unwrap().now = Some(s);
    }
    fn enhance(&self, _: EnhanceState) {}
    fn look(&self, _: LookState) {}
    fn jobs(&self, _: Vec<JobRow>) {}
    fn address(&self, _: AddressState) {}
    fn settings(&self, s: SettingsState) {
        self.0.lock().unwrap().settings = Some(s);
    }
    fn estimate(&self, _: String) {}
    fn toast(&self, t: String, _: bool) {
        self.0.lock().unwrap().toasts.push(t);
    }
    fn close(&self) {}
}

/// Turns every bit over: enough to see that it was asked.
struct Flip;
impl Vault for Flip {
    fn seal(&self, open: Vec<u8>) -> Option<Vec<u8>> {
        Some(open.iter().map(|b| !b).collect())
    }
    fn open(&self, sealed: Vec<u8>) -> Option<Vec<u8>> {
        self.seal(sealed)
    }
}

#[test]
fn signs_in_browses_and_plays() {
    let Some(samba) = Samba::start() else {
        return;
    };
    let films = samba.dir.path().join("films");
    let first = films.join("Film #1 (100%).mkv");
    let made = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=320x240:r=25:d=20")
        .args(["-c:v", "mpeg4", "-g", "10"])
        .arg(&first)
        .status();
    if !made.is_ok_and(|s| s.success()) {
        return eprintln!("skipped: no ffmpeg");
    }
    std::fs::copy(&first, films.join("Film 2.mkv")).unwrap();
    std::fs::copy(&first, films.join("New/Größe #1/Deep.mkv")).unwrap();
    let srt = "1\n00:00:01,000 --> 00:00:09,000\nHello\n";
    std::fs::write(films.join("Film #1 (100%).en.srt"), srt).unwrap();

    let data = tempfile::tempdir().unwrap();
    let storage = tempfile::tempdir().unwrap();
    std::fs::create_dir(storage.path().join("Movies")).unwrap();
    let seen = Arc::new(Mutex::new(Seen::default()));
    let engine = Engine::new(
        data.path().to_string_lossy().into(),
        storage.path().to_string_lossy().into(),
        Box::new(Flip),
        Box::new(Collect(seen.clone())),
    );
    let engine = match engine {
        Ok(e) => e,
        Err(e) => return eprintln!("skipped: {e}"),
    };
    let wait = |what: &str, ok: &dyn Fn(&NowState) -> bool| {
        let start = Instant::now();
        while !seen.lock().unwrap().now.as_ref().is_some_and(ok) {
            let s = seen.lock().unwrap();
            assert!(
                start.elapsed() < Duration::from_secs(15),
                "never: {what}; {:?} {:?}",
                s.now,
                s.toasts
            );
            drop(s);
            std::thread::sleep(Duration::from_millis(20));
        }
    };

    // Without a login, with a wrong one, and with the right one.
    let share = samba.path("/films").to_string_lossy().into_owned();
    let f = engine.list(share.clone(), false);
    assert!(f.sign_in && f.remote && f.files.is_empty(), "{f:?}");
    let user = samba.user.clone();
    let open = |pw: &str| engine.open_share(share.clone(), user.clone(), pw.into(), true);
    assert!(open("nope").error.contains("does not accept"));
    let opened = open(PASSWORD);
    assert_eq!((opened.path, opened.error), (share.clone(), String::new()));
    {
        let s = seen.lock().unwrap();
        let s = s.settings.as_ref().unwrap();
        let d = s.video_dirs.last().unwrap();
        assert!(d.remote && d.path == share && d.label == "films", "{d:?}");
        assert_eq!(s.servers[0].user, user);
    }
    let f = engine.list(share.clone(), false);
    let names: Vec<&str> = f.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["New", "Film #1 (100%).mkv", "Film 2.mkv"]);
    assert_eq!((f.error.as_str(), &f.user), ("", &user));
    let top = engine.list(f.parent.unwrap(), false);
    assert_eq!(top.parent, None);
    assert!(top.files.iter().any(|f| f.name == "open"), "{top:?}");

    // The password is in no file to be read.
    engine.save();
    let mut sealed = false;
    for f in std::fs::read_dir(data.path().join("config"))
        .unwrap()
        .flatten()
    {
        if let Ok(d) = std::fs::read(f.path()) {
            let p = PASSWORD.as_bytes();
            assert!(!d.windows(p.len()).any(|w| w == p), "{:?}", f.path());
            sealed |= f.file_name() == "shares.sealed";
        }
    }
    assert!(sealed);

    // Plays, seeks, and shows the subtitles beside it.
    engine.open(f.files[1].path.clone());
    wait("playing", &|n| {
        n.has_video && n.seekable && n.position > 0.2 && n.subtitle == 0
    });
    assert_eq!(engine.subtitles().len(), 1, "{:?}", engine.subtitles());
    engine.seek(15.0);
    wait("the place", &|n| n.position >= 14.9);
    // Exports go to the phone.
    let folder = engine.export_options().pick.folder;
    assert!(folder.ends_with("/Movies"), "{folder}");

    // The next one, and there is none after it.
    engine.next();
    wait("the next", &|n| n.title == "Film 2" && n.position > 0.1);
    engine.next();
    assert!(seen
        .lock()
        .unwrap()
        .toasts
        .iter()
        .any(|t| t.contains("last one")));

    let hits = engine.search(share.clone(), "deep".into());
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].detail, "New/Größe #1");

    // Signed out, nothing can be read.
    engine.stop();
    engine.sign_out(samba.server());
    assert!(!data.path().join("config/shares.sealed").exists());
    assert!(engine.list(share, true).sign_in);
    engine.shutdown();
}
