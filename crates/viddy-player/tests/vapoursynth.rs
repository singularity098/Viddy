//! VapourSynth scripts in FFmpeg and in a playing video, and that they are shut
//! in. Skipped where the filter or VapourSynth is missing, unless VIDDY_NEEDS_ALL
//! is set. (VIDDY_SCRIPTS: a folder with a `.venv` that has VapourSynth in it,
//! where the system does not.)
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use viddy_core::enhance::{Enhancements, VideoShape};
use viddy_core::vapoursynth::{self, Scripted};
use viddy_player::session::{Notice, Session};

const W: u32 = 64;
const H: u32 = 48;
const SHAPE: VideoShape = VideoShape {
    width: W,
    height: H,
    fps: 10.0,
    interlaced: false,
};

/// Each picture of one grey, 5 brighter than the last.
const RAMP: &str = "color=black:s=64x48:r=10:d=4,format=gray,geq=lum='16+5*N',format=rgba";

/// What a script may not do: it says which of it could be done.
const SPY: &str = r#"
import ctypes, os, socket, subprocess, vapoursynth as vs
done = []
def attempt(name, f):
    try:
        f()
        done.append(name)
    except Exception:
        pass
libc = ctypes.CDLL(None, use_errno=True)
def call(*a):
    if libc.syscall(*a) < 0:
        raise OSError(ctypes.get_errno())
me = __file__
attempt("home", lambda: os.listdir(os.path.expanduser("~")))
attempt("passwd", lambda: open("/etc/passwd").read())
attempt("secret", lambda: open(SECRET).read())
attempt("environment", lambda: open("/proc/%d/environ" % os.getppid()).read())
attempt("programs", lambda: os.listdir("/proc"))
attempt("write", lambda: open(me + ".new", "w"))
attempt("write tmp", lambda: open("/tmp/viddy-spy", "w"))
attempt("write shm", lambda: open("/dev/shm/viddy-spy", "w"))
attempt("truncate", lambda: os.truncate(me, 0))
attempt("open to truncate", lambda: os.close(os.open(me, os.O_RDONLY | os.O_TRUNC)))
attempt("chmod", lambda: os.chmod(me, 0o777))
attempt("utime", lambda: os.utime(me))
attempt("rename", lambda: os.rename(me, me + ".old"))
attempt("remove", lambda: os.unlink(me))
attempt("internet", lambda: socket.socket())
attempt("unix socket", lambda: socket.socket(socket.AF_UNIX))
attempt("run", lambda: subprocess.run(["/usr/bin/true"], check=True))
attempt("signal", lambda: os.kill(os.getppid(), 0))
attempt("io_uring", lambda: call(425, 4, ctypes.create_string_buffer(200)))
if "VIDDY_SPY_KEY" in os.environ:
    done.append("our environment")
raise vs.Error("could: [%s]" % ", ".join(done))
"#;

fn script(folder: &Path, name: &str, code: &str) -> PathBuf {
    let path = folder.join(name);
    std::fs::write(&path, code).unwrap();
    path
}

#[test]
fn runs_scripts_shut_in() {
    let _ = env_logger::try_init();
    let home = tempfile::tempdir().unwrap();
    std::env::set_var("VIDDY_HOME", home.path());
    std::env::set_var("VIDDY_SPY_KEY", "1");
    viddy_player::prepare();
    let must = std::env::var_os("VIDDY_NEEDS_ALL").is_some();
    let (caps, _) = viddy_player::find_caps();
    if !caps.vapoursynth {
        assert!(!must, "the filter for VapourSynth does not work here");
        return eprintln!("skipped: no filter for VapourSynth");
    }
    let made = tempfile::tempdir().unwrap();
    let folder =
        std::env::var_os("VIDDY_SCRIPTS").map_or_else(|| made.path().to_path_buf(), PathBuf::from);
    let folder = folder.as_path();
    let try_it = |path: &Path| {
        let what = vapoursynth::what(folder, path, SHAPE.fps)?;
        let said = viddy_player::try_script(what, (W, H))?;
        Scripted::new(what, (W, H), SHAPE.fps, &said)
    };

    let same = script(folder, "same.vpy", "video_in.set_output()\n");
    let same = match try_it(&same) {
        Err(why) if why.contains("isn't installed") || why.contains("no Python") => {
            assert!(!must, "{why}");
            return eprintln!("skipped: {why}");
        }
        r => r.unwrap(),
    };
    assert_eq!((same.output, same.factor), ((W, H), 1));

    // ------------------------------------------------ the pictures, and when
    let ffmpeg = viddy_core::tools::get().ffmpeg.expect("ffmpeg");
    let run = |filters: &str| {
        ffmpeg
            .command()
            .args(["-v", "error", "-f", "lavfi", "-i", RAMP])
            .args(["-vf", &format!("{filters},format=gray")])
            .args(["-fps_mode", "passthrough", "-f", "rawvideo", "-"])
            .output()
            .unwrap()
    };
    // The brightness of each picture's middle, and that all have that size.
    let greys = |s: Scripted| -> Vec<i32> {
        let e = Enhancements {
            script: true,
            scripted: Some(s),
            ..Default::default()
        };
        let filters = e.export_filters(&SHAPE, s.output, caps, None, false);
        let out = run(&filters.join(","));
        assert!(out.status.success(), "{out:?}");
        let (w, h) = (s.output.0 as usize, s.output.1 as usize);
        assert_eq!(out.stdout.len() % (w * h), 0);
        let pictures = out.stdout.chunks(w * h);
        pictures.map(|p| p[w * h / 2 + w / 2] as i32).collect()
    };
    let near = |a: &[i32], b: &[i32]| {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 2)
    };
    let own: Vec<i32> = run("null").stdout[..]
        .chunks((W * H) as usize)
        .map(|p| p[0] as i32)
        .collect();
    assert_eq!(own.len(), 40);
    let got = greys(same);
    assert!(near(&got, &own), "{got:?}\n{own:?}");

    // It can look ahead.
    let ahead = script(folder, "ahead.vpy", "video_in[3:].set_output()\n");
    let got = greys(try_it(&ahead).unwrap());
    let later: Vec<i32> = (0..40).map(|i| own[(i + 3).min(39)]).collect();
    assert!(near(&got, &later), "{got:?}\n{later:?}");

    // Twice as large, and twice as many: each and its negative.
    let twice = "from vapoursynth import core, RGB24\n\
         c = core.resize.Bicubic(video_in, video_in.width * 2, video_in.height * 2, format=RGB24)\n\
         core.std.Interleave([c, c.std.Invert()]).set_output()\n";
    let twice = try_it(&script(folder, "twice.vpy", twice)).unwrap();
    assert_eq!((twice.output, twice.factor), ((W * 2, H * 2), 2));
    let got = greys(twice);
    assert_eq!(got.len(), 80);
    // (Before the first is nothing: each is where its time says.)
    for (i, v) in own.iter().enumerate() {
        assert!((got[2 * i] - v).abs() <= 2, "{i}: {got:?}");
        assert!((got[2 * i + 1] - (255 - v)).abs() <= 2, "{i}: {got:?}");
    }

    // ------------------------------------------------------------- shut in
    let secret = tempfile::tempdir().unwrap();
    let secret = script(secret.path(), "key", "secret");
    let code = format!("SECRET = {:?}\n{SPY}", secret.to_str().unwrap());
    let spy = script(folder, "spy.vpy", &code);
    let said = try_it(&spy).unwrap_err();
    assert!(said.ends_with("could: []"), "{said}");
    assert_eq!(std::fs::read_to_string(&spy).unwrap(), code);

    // ------------------------------------------------------- what is wrong
    let wrong = script(folder, "wrong.vpy", "\nvideo_in.nope.Filter()\n");
    let said = try_it(&wrong).unwrap_err();
    assert!(said.starts_with("line 2: "), "{said}");
    let none = script(folder, "none.vpy", "pass\n");
    assert!(try_it(&none).unwrap_err().contains("no output"));
    // One that fails later ends an export, with the reason.
    let late = "def f(n, f):\n    if n > 110: raise ValueError('too late')\n    return f\n\
         video_in.std.ModifyFrame(video_in, f).set_output()\n";
    let late = script(folder, "late.vpy", late);
    let e = Enhancements {
        script: true,
        scripted: Some(try_it(&late).unwrap()),
        ..Default::default()
    };
    let out = run(&e
        .export_filters(&SHAPE, (W, H), caps, None, false)
        .join(","));
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && said.contains("too late"), "{said}");

    // --------------------------------------------------------- as it plays
    let clip = made.path().join("clip.mkv");
    let made = ffmpeg.command();
    let mut made = made;
    made.args(["-v", "error", "-f", "lavfi", "-i"]);
    made.args(["testsrc2=s=64x48:r=10:d=60", "-c:v", "ffv1"]);
    assert!(made.arg(&clip).status().unwrap().success());
    let quiet = [("vo", "null"), ("ao", "null")];
    let quiet = quiet.map(|(k, v)| (k.to_string(), v.to_string()));
    let mut s = Session::new(Arc::new(|| {}), quiet.to_vec(), caps).unwrap();
    s.set_script_folder(Some(folder.into()));
    let pick = |s: &mut Session, name: &str| {
        let at = s.script_rows().iter().position(|r| r.0 == name).unwrap();
        s.pick_script(at);
    };
    let mut said = Vec::new();
    let mut until = |s: &mut Session, what: &str, f: &dyn Fn(&Session, &[Notice]) -> bool| {
        let start = Instant::now();
        loop {
            said.extend(s.poll());
            if f(s, &said) {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{what}: {said:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    // (Turned on before anything is open.)
    pick(&mut s, "twice");
    s.open_path(&clip).unwrap();
    until(&mut s, "it runs", &|s, _| s.info().contains("VapourSynth"));
    assert_eq!(s.shader_groups()[4].detail, "twice");
    until(&mut s, "twice as many", &|s, _| {
        s.player.state().position > 1.0 && (s.player.state().shown_fps - 20.0).abs() < 1.0
    });
    // Seeks go on with the script that is loaded.
    for at in [0.5f32, 0.2, 0.7] {
        s.seek_fraction(at, false);
        let at = at as f64 * 60.0;
        until(&mut s, "a seek", &|s, _| {
            (at + 0.5..at + 4.0).contains(&s.player.state().position)
        });
    }
    // One that fails turns itself off, and the video plays on.
    pick(&mut s, "late");
    until(&mut s, "it fails", &|_, said| {
        said.iter()
            .any(|n| matches!(n, Notice::Toast(t, true) if t.contains("too late")))
    });
    assert!(!s.settings.enhancements.script);
    let at = s.player.state().position;
    until(&mut s, "it plays on", &|s, _| {
        s.player.state().position > at + 0.5
    });
}
