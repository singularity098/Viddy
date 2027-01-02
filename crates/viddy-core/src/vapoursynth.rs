//! VapourSynth scripts of your own, from a folder you choose. They are Python
//! programs: Viddy only ever reads their names, and the filter that runs them
//! (`native/vapoursynth`) shuts each in, in a program of its own.

use crate::enhance::VideoShape;
use std::collections::HashSet;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// One found in the folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Script {
    pub path: PathBuf,
    /// Its place in the folder, without the ending: "Denoise/Strong".
    pub name: String,
}

const DEPTH: u32 = 3;
const MOST: usize = 300;

/// Those in the folder (`.vpy`), by name. None of them is opened for it.
pub fn find(dir: &Path) -> Vec<Script> {
    let mut out = Vec::new();
    look(dir, dir, DEPTH, &mut 0, &mut out);
    out.sort_by_key(|s| s.name.to_lowercase());
    out
}

fn look(root: &Path, dir: &Path, depth: u32, seen: &mut usize, out: &mut Vec<Script>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        *seen += 1;
        // (A folder chosen by mistake may hold no end of files.)
        if *seen > 20 * MOST || out.len() >= MOST {
            return;
        }
        // (Python's own folder, `.venv`, among them.)
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            if depth > 0 {
                look(root, &path, depth - 1, seen, out);
            }
            continue;
        }
        let ending = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !ending.eq_ignore_ascii_case("vpy") || !path.is_file() {
            continue;
        }
        let within = path.strip_prefix(root).unwrap_or(&path);
        out.push(Script {
            name: within.with_extension("").to_string_lossy().into_owned(),
            path,
        });
    }
}

/// Why scripts are not run from this folder: they can read all that is in it,
/// so it may not hold everything you have.
pub fn folder_problem(dir: &Path) -> Option<String> {
    let home = directories::UserDirs::new().map(|u| u.home_dir().to_path_buf());
    too_much(dir, home.as_deref()).then(|| {
        "Choose a folder just for scripts: they can read all that is in it, and your home folder is in this one.".into()
    })
}

fn too_much(dir: &Path, home: Option<&Path>) -> bool {
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.into());
    let dir = real(dir);
    dir.parent().is_none() || home.is_some_and(|h| real(h).starts_with(&dir))
}

/// A script that is on, as it was found to work for a video of one size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scripted {
    /// Which, and with what, as the filter reads it (`what`).
    pub what: &'static str,
    /// The size it gets and the one it makes.
    pub input: (u32, u32),
    pub output: (u32, u32),
    /// Pictures for each one of the video.
    pub factor: u32,
}

/// How many of the video's pictures its filter is behind: what a script can look
/// ahead, and those drawn at the same time. (Twice what `setpts` counts below.)
const DELAY: u32 = 12;
/// No side of what it makes is longer (as in the filter).
const LARGEST: u32 = 16384;
const MOST_FACTOR: u32 = 4;

/// The size scripts get a video in: most of their filters want it even.
pub fn input_size(v: &VideoShape) -> Option<(u32, u32)> {
    let (w, h) = (v.width & !1, v.height & !1);
    (w >= 16 && h >= 16 && w.max(h) <= LARGEST).then_some((w, h))
}

impl Scripted {
    /// From what the filter said when it tried the script: "width height rate
    /// rate"; or why it can't be used.
    pub fn new(
        what: &'static str,
        input: (u32, u32),
        fps: f64,
        said: &str,
    ) -> Result<Scripted, String> {
        let n: Vec<i64> = said.split(' ').filter_map(|n| n.parse().ok()).collect();
        let &[w, h, num, den] = n.as_slice() else {
            return Err("it does not say what it makes".into());
        };
        let side = |n: i64| u32::try_from(n).ok().filter(|n| (1..=LARGEST).contains(n));
        let output = side(w).zip(side(h)).ok_or("its pictures are too large")?;
        let (from, to) = rate(fps);
        let times = num as f64 * to as f64 / (den.max(1) as f64 * from as f64);
        let factor = times.round();
        if (times - factor).abs() > 0.001 || !(1.0..=MOST_FACTOR as f64).contains(&factor) {
            return Err(format!(
                "it makes {times:.2} pictures of each one, and that has to be 1, 2, 3 or 4"
            ));
        }
        Ok(Scripted {
            what,
            input,
            output,
            factor: factor as u32,
        })
    }

    /// The filters that run it. As with Real-ESRGAN, the picture goes in and comes
    /// out in a corner of one that is large enough; as with the motion filter, the
    /// last is repeated until all are out, and the first, which are nothing yet,
    /// are left out.
    pub(crate) fn filters(&self, v: &VideoShape, strict: bool) -> Vec<String> {
        if input_size(v) != Some(self.input) {
            // (Not tried with this one yet.)
            return Vec::new();
        }
        let ((w, h), (ow, oh), n) = (self.input, self.output, self.factor);
        let d = DELAY * n;
        let fps = v.fps * n as f64;
        let mut out = Vec::new();
        if (w, h) != (v.width, v.height) {
            out.push(format!("crop={w}:{h}:0:0"));
        }
        if n > 1 {
            out.push(format!("fps={fps:.6}"));
        }
        out.push("format=rgba".into());
        out.push(format!("tpad=stop={d}:stop_mode=clone"));
        let (pw, ph) = (w.max(ow), h.max(oh));
        if (pw, ph) != (w, h) {
            out.push(format!("pad={pw}:{ph}:0:0"));
        }
        out.push(format!(
            "frei0r=filter_name=viddy_vapoursynth:filter_params={}|{w}|{h}|{ow}|{oh}|{n}|{DELAY}|{}",
            self.what, strict as u8
        ));
        if (pw, ph) != (ow, oh) {
            out.push(format!("crop={ow}:{oh}:0:0"));
        }
        if n > 1 {
            out.push(format!("setpts=PTS-{d}/({fps:.6}*TB)"));
        } else {
            // Each gets the time of the one it was made from. (There are ten
            // registers: so in two steps.)
            const HALF: u32 = DELAY / 2;
            let times: String = (1..=HALF)
                .rev()
                .map(|i| format!("st({},ld({i}));", i + 1))
                .collect();
            for _ in 0..2 {
                out.push(format!("setpts='{times}st(1,PTS);ld({})'", HALF + 1));
            }
        }
        out.push(format!("select='gte(n,{d})'"));
        out
    }

    /// The video as what follows gets it.
    pub(crate) fn shape(&self, v: &VideoShape) -> VideoShape {
        if input_size(v) != Some(self.input) {
            return *v;
        }
        VideoShape {
            width: self.output.0,
            height: self.output.1,
            fps: v.fps * self.factor as f64,
            ..*v
        }
    }
}

/// A frame rate as a fraction: the usual ones exactly.
fn rate(fps: f64) -> (i64, i64) {
    if !(0.1..=1000.0).contains(&fps) {
        return (25, 1);
    }
    // (As 24000/1001, which is told as 23.976.)
    for (num, den) in [
        (fps.round() as i64, 1),
        ((fps * 1.001).round() as i64 * 1000, 1001),
    ] {
        if (num as f64 / den as f64 - fps).abs() < 0.001 {
            return (num, den);
        }
    }
    ((fps * 1000.0).round() as i64, 1000)
}

/// Python, and another folder it has to read: the one in the scripts' folder
/// (`.venv`), else the system's, else the first in `PATH`.
#[cfg(unix)]
fn python(folder: &Path) -> Option<(PathBuf, PathBuf)> {
    let own = folder.join(".venv/bin/python");
    if own.is_file() {
        return Some((own, PathBuf::new()));
    }
    let system = Path::new("/usr/bin/python3");
    if system.is_file() {
        return Some((system.into(), PathBuf::new()));
    }
    let found = crate::tools::in_path("python3")?.canonicalize().ok()?;
    let home = found.parent()?.parent()?.to_path_buf();
    folder_problem(&home).is_none().then_some((found, home))
}

/// What the filter is told to run, for a video of this rate: see `What` in
/// `native/vapoursynth`. In hexadecimal, as a name may hold what means something
/// to FFmpeg.
#[cfg(unix)]
pub fn what(folder: &Path, script: &Path, fps: f64) -> Result<&'static str, String> {
    use std::os::unix::ffi::OsStrExt;
    if let Some(why) = folder_problem(folder) {
        return Err(why);
    }
    let real = |p: &Path| {
        p.canonicalize()
            .map_err(|e| format!("{} can't be read: {e}", p.display()))
    };
    let (folder, script) = (real(folder)?, real(script)?);
    if !script.starts_with(&folder) {
        return Err("it is a link to a file outside the folder".into());
    }
    let (python, home) = python(&folder).ok_or("there is no Python (python3)")?;
    let about = script.metadata().map_err(|e| e.to_string())?;
    // (So that a changed script is not taken for the one that runs.)
    let version = format!("{}-{:?}", about.len(), about.modified().ok());
    let (num, den) = rate(fps);
    let (num, den) = (num.to_string(), den.to_string());
    let fields: [&[u8]; 7] = [
        python.as_os_str().as_bytes(),
        home.as_os_str().as_bytes(),
        folder.as_os_str().as_bytes(),
        script.as_os_str().as_bytes(),
        num.as_bytes(),
        den.as_bytes(),
        version.as_bytes(),
    ];
    let mut hex = String::new();
    for b in fields.join(&0) {
        let _ = write!(hex, "{b:02x}");
    }
    Ok(kept(hex))
}

#[cfg(not(unix))]
pub fn what(_: &Path, _: &Path, _: f64) -> Result<&'static str, String> {
    Err("scripts can't be run here".into())
}

/// Kept for good, once each: so that `Enhancements` can be copied.
fn kept(s: String) -> &'static str {
    static ALL: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(HashSet::new);
    if let Some(s) = all.get(s.as_str()) {
        return s;
    }
    let s: &'static str = s.leak();
    all.insert(s);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_scripts_alone() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["b.vpy", "A/c.VPY", "helper.py", ".venv/d.vpy", "n.txt"] {
            let p = dir.path().join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        }
        let names: Vec<_> = find(dir.path()).into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["A/c", "b"]);
    }

    #[test]
    fn not_from_everything_you_have() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("me");
        std::fs::create_dir_all(home.join("scripts")).unwrap();
        assert!(too_much(Path::new("/"), None));
        assert!(too_much(dir.path(), Some(&home)));
        assert!(too_much(&home, Some(&home)));
        assert!(!too_much(&home.join("scripts"), Some(&home)));
    }

    #[cfg(unix)]
    #[test]
    fn names_are_hidden_from_ffmpeg() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("a|b:c',[x].vpy");
        std::fs::write(&script, "").unwrap();
        match what(dir.path(), &script, 24.0) {
            Ok(w) => assert!(w.chars().all(|c| c.is_ascii_hexdigit())),
            Err(e) => assert!(e.contains("no Python"), "{e}"),
        }
        // (A link out of the folder is not followed.)
        let inner = dir.path().join("in");
        std::fs::create_dir(&inner).unwrap();
        std::os::unix::fs::symlink(&script, inner.join("l.vpy")).unwrap();
        assert!(what(&inner, &inner.join("l.vpy"), 24.0).is_err());
    }

    #[test]
    fn rates() {
        assert_eq!(rate(24000.0 / 1001.0), (24000, 1001));
        assert_eq!(rate(23.976), (24000, 1001));
        assert_eq!(rate(59.94), (60000, 1001));
        assert_eq!(rate(25.0), (25, 1));
        assert_eq!(rate(12.5), (12500, 1000));
        assert_eq!(rate(0.0), (25, 1));
    }

    #[test]
    fn takes_what_can_be_played() {
        let tried = |said| Scripted::new("00", (640, 360), 23.976, said);
        let s = tried("1280 720 48000 1001").unwrap();
        assert_eq!((s.output, s.factor), ((1280, 720), 2));
        assert!(tried("1280 720 60 1").is_err());
        assert!(tried("99999 720 24000 1001").is_err());
        assert!(tried("nonsense").is_err());

        let v = VideoShape {
            width: 640,
            height: 360,
            fps: 23.976,
            interlaced: false,
        };
        let f = s.filters(&v, false).join(",");
        let runs = "pad=1280:720:0:0,frei0r=filter_name=viddy_vapoursynth:filter_params=00|640|360|1280|720|2|12|0,setpts";
        assert!(f.contains(runs), "{f}");
        let after = s.shape(&v);
        assert_eq!((after.width, after.height), (1280, 720));
        // For a video of another size it has to be tried first.
        let other = VideoShape { width: 720, ..v };
        assert!(s.filters(&other, false).is_empty());
        assert_eq!(s.shape(&other), other);
    }
}
