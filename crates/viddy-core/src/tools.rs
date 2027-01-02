//! Where the programs Viddy runs are: ffmpeg, ffprobe, yt-dlp and QuickJS.
//!
//! The full Linux package carries them in `bin/` beside the program (and
//! libraries in `lib/`); a build run from the source tree finds those of
//! `packaging/build-native.sh`; failing that, whatever `PATH` has. The light
//! package has only RIFE, Real-ESRGAN and the motion filter with it, and takes everything else from the system.
//! On Android the app says where they are (`set`), as they come from its APK.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{OnceLock, RwLock};

/// A program: what to run, what comes before its arguments, and the
/// environment it needs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tool {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

impl Tool {
    pub fn command(&self) -> Command {
        let mut c = Command::new(&self.program);
        c.args(&self.args);
        c.envs(self.env.iter().map(|(k, v)| (k, v)));
        c
    }
}

#[derive(Debug, Clone, Default)]
pub struct Tools {
    pub ffmpeg: Option<Tool>,
    /// The one for exports with the motion filter, where the other can't load
    /// it (Android).
    pub ffmpeg_motion: Option<Tool>,
    pub ffprobe: Option<Tool>,
    pub ytdlp: Option<Tool>,
    /// QuickJS, which yt-dlp solves YouTube's puzzles with.
    pub qjs: Option<PathBuf>,
}

static TOOLS: RwLock<Option<Tools>> = RwLock::new(None);

/// Says where the tools are, instead of looking for them.
pub fn set(tools: Tools) {
    *TOOLS.write().unwrap() = Some(tools);
}

/// Looks again (after yt-dlp has updated itself, say).
pub fn refresh() {
    *TOOLS.write().unwrap() = Some(find());
}

pub fn get() -> Tools {
    if let Some(t) = TOOLS.read().unwrap().as_ref() {
        return t.clone();
    }
    let t = find();
    *TOOLS.write().unwrap() = Some(t.clone());
    t
}

/// The folder with `bin/`, `lib/` and `models/` in it; the light package's
/// has no `bin/`, and only RIFE, Real-ESRGAN, the motion filter and VapourSynth's in `lib/`.
pub fn bundle_dir() -> Option<PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        if let Some(d) = std::env::var_os("VIDDY_BUNDLE") {
            return Some(PathBuf::from(d));
        }
        let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
        let here = exe.parent()?;
        // Beside the program; as installed (`viddy` in bin/, the rest in
        // lib/viddy); or in the source tree.
        let mut places = vec![here.to_path_buf(), here.join("../lib/viddy")];
        places.extend(here.ancestors().map(|a| a.join("build/native/linux")));
        places
            .into_iter()
            .find(|p| p.join("lib/libmpv.so.2").is_file() || p.join("lib/viddy_rife.so").is_file())
            .and_then(|p| p.canonicalize().ok())
    })
    .clone()
}

/// mpv, FFmpeg and yt-dlp are the system's, and kept up to date by it: this
/// is the light package, or a build without `packaging/build-native.sh`.
pub fn from_system() -> bool {
    !bundle_dir().is_some_and(|b| b.join("lib/libmpv.so.2").is_file())
}

/// yt-dlp keeps up with the sites by updating often. The one in the package
/// may not be writable, so newer ones go in the user's data folder.
pub fn updated_ytdlp() -> PathBuf {
    crate::settings::data_dir().join("bin/yt-dlp")
}

pub(crate) fn in_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(name))
        .find(|p| is_program(p))
}

fn is_program(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    p.is_file()
}

fn find() -> Tools {
    let bundle = bundle_dir();
    let bundled = |name: &str| {
        bundle
            .as_ref()
            .map(|b| b.join("bin").join(name))
            .filter(|p| is_program(p))
    };
    let mut env = Vec::new();
    if let Some(b) = &bundle {
        env.push(("FREI0R_PATH".into(), b.join("lib").display().to_string()));
        env.push((
            "LD_LIBRARY_PATH".into(),
            b.join("lib").display().to_string(),
        ));
    }
    let ff = |name: &str| match bundled(name) {
        Some(program) => Some(Tool {
            program,
            args: Vec::new(),
            env: env.clone(),
        }),
        None => in_path(name).map(|program| Tool {
            program,
            ..Tool::default()
        }),
    };
    Tools {
        ffmpeg: ff("ffmpeg"),
        ffmpeg_motion: None,
        ffprobe: ff("ffprobe"),
        // (One fetched by the full package would hide the system's, and grow old.)
        ytdlp: Some(updated_ytdlp())
            .filter(|p| !from_system() && is_program(p))
            .or_else(|| bundled("yt-dlp"))
            .or_else(|| in_path("yt-dlp"))
            .map(|program| Tool {
                program,
                ..Tool::default()
            }),
        qjs: bundled("qjs").or_else(|| in_path("qjs")),
    }
}

/// The version yt-dlp says it is.
pub fn ytdlp_version() -> Option<String> {
    let out = get().ytdlp?.command().arg("--version").output().ok()?;
    let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !v.is_empty()).then_some(v)
}

/// Fetches the newest yt-dlp into the user's data folder, checked against
/// the checksum published with it. (Android's comes through its own library.)
pub fn update_ytdlp() -> anyhow::Result<String> {
    use anyhow::Context;
    const BASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
    let name = match std::env::consts::ARCH {
        "aarch64" => "yt-dlp_linux_aarch64",
        _ => "yt-dlp_linux",
    };
    let sums = crate::sniff::get_text(&format!("{BASE}/SHA2-256SUMS"), &[], 1 << 20)?.1;
    let want = sums
        .lines()
        .find_map(|l| {
            l.split_once("  ")
                .filter(|(_, n)| *n == name)
                .map(|(s, _)| s)
        })
        .context("the release has no checksum for this system")?
        .to_string();
    let to = updated_ytdlp();
    std::fs::create_dir_all(to.parent().unwrap())?;
    let part = to.with_extension("part");
    let mut res = crate::sniff::agent()
        .get(format!("{BASE}/{name}"))
        .call()
        .context("could not download yt-dlp")?;
    let mut file = std::fs::File::create(&part)?;
    std::io::copy(&mut res.body_mut().as_reader(), &mut file)?;
    drop(file);
    let out = Command::new("sha256sum").arg(&part).output()?;
    let got = String::from_utf8_lossy(&out.stdout);
    anyhow::ensure!(
        got.split_whitespace().next() == Some(want.as_str()),
        "the download is damaged (its checksum differs)"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::rename(&part, &to)?;
    refresh();
    ytdlp_version().context("the new yt-dlp does not run")
}
