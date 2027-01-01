//! Videos behind an address: what is there and in which formats, then either
//! streaming one (nothing is written to disk) or saving it.
//!
//! An address goes to each [`Resolver`] in turn until one finds something:
//! programs the user put in the `resolvers` folder of the settings, yt-dlp
//! (which knows some thousand sites), then a look at the page itself. A site
//! none of them can do needs only another resolver.

use crate::export::Source;
use crate::process::{self, Cancel};
use crate::tools::{self, Tool};
use crate::{sniff, time};
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Format {
    pub id: String,
    pub label: String,
    pub ext: String,
    pub video: bool,
    pub audio: bool,
    pub height: u32,
    pub kbps: f64,
    /// Of its sound, where it is said.
    pub lang: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub cookies: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Subtitle {
    pub lang: String,
    pub label: String,
    /// Made by a machine.
    pub auto: bool,
    pub url: String,
    /// To be converted before the player can read it.
    pub ttml: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Media {
    pub title: String,
    pub author: String,
    pub duration: f64,
    pub live: bool,
    /// The address asked for.
    pub page: String,
    /// What found it ("yt-dlp", "the page itself").
    pub via: String,
    /// Best first.
    pub formats: Vec<Format>,
    pub subtitles: Vec<Subtitle>,
    /// A playlist: the titles and addresses in it (and no formats).
    pub entries: Vec<(String, String)>,
}

/// Where to take cookies from, for sites one has to be logged in to.
/// Nothing, unless the user asks for it for this address.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Cookies {
    #[default]
    None,
    Firefox,
    /// A cookies.txt.
    File(PathBuf),
}

impl Cookies {
    fn args(&self) -> Vec<String> {
        match self {
            Cookies::None => Vec::new(),
            Cookies::Firefox => vec!["--cookies-from-browser".into(), "firefox".into()],
            Cookies::File(p) => vec!["--cookies".into(), p.to_string_lossy().into_owned()],
        }
    }
}

/// Something that can tell what is behind an address.
pub trait Resolver {
    fn name(&self) -> String;
    fn resolve(&self, url: &str, cookies: &Cookies, cancel: &Cancel) -> Result<Media>;
}

pub struct YtDlp;

impl Resolver for YtDlp {
    fn name(&self) -> String {
        "yt-dlp".into()
    }
    fn resolve(&self, url: &str, cookies: &Cookies, cancel: &Cancel) -> Result<Media> {
        let mut c = ytdlp()?;
        c.args(["-J", "--flat-playlist", "--no-playlist", "--no-warnings"]);
        c.args(cookies.args());
        c.args(["--", url]);
        read_json(c, cancel, url, "yt-dlp")
    }
}

/// A program in the `resolvers` folder: run with the address, it prints what
/// it found as JSON of the shape `yt-dlp -J` prints, or fails.
pub struct Script(pub PathBuf);

impl Resolver for Script {
    fn name(&self) -> String {
        self.0
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
    fn resolve(&self, url: &str, _: &Cookies, cancel: &Cancel) -> Result<Media> {
        let mut c = Command::new(&self.0);
        c.arg(url);
        read_json(c, cancel, url, &self.name())
    }
}

pub struct Page;

impl Resolver for Page {
    fn name(&self) -> String {
        "the page itself".into()
    }
    fn resolve(&self, url: &str, _: &Cookies, _: &Cancel) -> Result<Media> {
        sniff::scan(url)
    }
}

pub fn scripts_dir() -> PathBuf {
    crate::settings::config_dir().join("resolvers")
}

fn resolvers() -> Vec<Box<dyn Resolver>> {
    let mut out: Vec<Box<dyn Resolver>> = Vec::new();
    // (Android runs no programs from the app's folders.)
    #[cfg(all(unix, not(target_os = "android")))]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut own: Vec<PathBuf> = std::fs::read_dir(scripts_dir())
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        own.retain(|p| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o100 != 0)
        });
        own.sort();
        out.extend(
            own.into_iter()
                .map(|p| Box::new(Script(p)) as Box<dyn Resolver>),
        );
    }
    out.push(Box::new(YtDlp));
    out.push(Box::new(Page));
    out
}

/// Finds out what is behind an address.
pub fn scan(url: &str, cookies: &Cookies, cancel: &Cancel) -> Result<Media> {
    let url = url.trim();
    let url = if url.contains("://") {
        url.to_string()
    } else {
        format!("https://{url}")
    };
    if crate::smb::is_url(url.as_ref()) {
        bail!("that is a network share: open it in the file browser");
    }
    if !crate::formats::is_url(&url) || url.contains(char::is_whitespace) {
        bail!("that is not an address");
    }
    if sniff::is_direct(&url) {
        return Ok(sniff::direct(&url));
    }
    let mut problem: Option<anyhow::Error> = None;
    for r in resolvers() {
        match r.resolve(&url, cookies, cancel) {
            Ok(m) if !m.formats.is_empty() || !m.entries.is_empty() => return Ok(m),
            Ok(_) => {}
            Err(e) => {
                log::info!("{}: {e:#}", r.name());
                // yt-dlp's reason says the most.
                if problem.is_none() || r.name() == "yt-dlp" {
                    problem = Some(e);
                }
            }
        }
        if cancel.is_cancelled() {
            bail!("cancelled");
        }
    }
    Err(problem.unwrap_or_else(|| anyhow::anyhow!("no video was found there")))
}

/// yt-dlp with what it needs from us: QuickJS and ffmpeg.
fn ytdlp() -> Result<Command> {
    let t = tools::get();
    let Tool { program, args, env } = t.ytdlp.context("yt-dlp was not found")?;
    let mut c = Command::new(program);
    c.args(args).envs(env);
    if let Some(q) = t.qjs {
        c.arg("--js-runtimes")
            .arg(format!("quickjs:{}", q.display()));
    }
    if let Some(f) = t.ffmpeg {
        c.arg("--ffmpeg-location").arg(&f.program);
    }
    Ok(c)
}

fn read_json(c: Command, cancel: &Cancel, url: &str, via: &str) -> Result<Media> {
    let mut text = String::new();
    let done = process::run(c, cancel, |l| {
        // (The JSON is one line; anything else printed is not it.)
        if l.starts_with('{') {
            text = l.to_string();
        }
    })
    .with_context(|| format!("{via} does not run"))?;
    if done.cancelled {
        bail!("cancelled");
    }
    if !done.ok || text.is_empty() {
        bail!(process::reason(&done.errors));
    }
    Ok(parse(&serde_json::from_str(&text)?, url, via))
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn codec_label(c: &str) -> &str {
    let c = c.split('.').next().unwrap_or(c);
    match c {
        "avc1" | "avc3" | "h264" => "H.264",
        "hev1" | "hvc1" | "h265" | "hevc" => "H.265",
        "av01" | "av1" => "AV1",
        "vp09" | "vp9" => "VP9",
        "vp08" | "vp8" => "VP8",
        "mp4a" | "aac" => "AAC",
        "opus" => "Opus",
        "mp3" => "MP3",
        "ec-3" => "E-AC-3",
        "ac-3" => "AC-3",
        c => c,
    }
}

/// Reads what `yt-dlp -J` prints.
pub(crate) fn parse(v: &Value, url: &str, via: &str) -> Media {
    let mut m = Media {
        title: text(&v["title"]),
        author: [&v["uploader"], &v["channel"], &v["creator"]]
            .into_iter()
            .map(text)
            .find(|s| !s.is_empty())
            .unwrap_or_default(),
        duration: v["duration"].as_f64().unwrap_or(0.0),
        live: v["is_live"].as_bool().unwrap_or(false),
        page: url.to_string(),
        via: via.to_string(),
        ..Media::default()
    };
    if let Some(entries) = v["entries"].as_array() {
        // A "playlist" of one is that video.
        if let [one] = entries.as_slice() {
            if one["formats"].is_array() {
                return parse(one, url, via);
            }
        }
        m.entries = entries
            .iter()
            .filter_map(|e| {
                let u = [&e["webpage_url"], &e["url"]]
                    .into_iter()
                    .map(text)
                    .find(|u| u.contains("://"))?;
                let t = text(&e["title"]);
                Some((if t.is_empty() { u.clone() } else { t }, u))
            })
            .collect();
        return m;
    }
    let single = [v.clone()];
    let list = v["formats"].as_array().map_or(&single[..], Vec::as_slice);
    for f in list {
        if let Some(f) = format(f, m.duration, m.live) {
            m.formats.push(f);
        }
    }
    // yt-dlp lists the worst first.
    m.formats.reverse();
    m.formats.sort_by_key(|f| std::cmp::Reverse(f.height));

    let mut subs = |v: &Value, auto: bool| {
        for (lang, list) in v.as_object().into_iter().flatten() {
            let Some(list) = list.as_array().filter(|_| lang != "live_chat") else {
                continue;
            };
            let best = ["vtt", "ass", "srt", "ttml", "dfxp"]
                .iter()
                .find_map(|e| list.iter().find(|s| s["ext"] == *e));
            let Some(s) = best.filter(|s| s["url"].is_string()) else {
                continue;
            };
            let name = text(&s["name"]);
            m.subtitles.push(Subtitle {
                lang: lang.clone(),
                label: if name.is_empty() { lang.clone() } else { name },
                auto,
                url: text(&s["url"]),
                ttml: matches!(s["ext"].as_str(), Some("ttml" | "dfxp")),
            });
        }
    };
    subs(&v["subtitles"], false);
    subs(&v["automatic_captions"], true);
    // Machine translations into every language there is: only those of the
    // language spoken, and English.
    let spoken = text(&v["language"]);
    let spoken = spoken.split('-').next().unwrap_or("").to_string();
    m.subtitles.retain(|s| {
        let l = s.lang.split('-').next().unwrap_or("");
        !s.auto || s.lang.ends_with("-orig") || l == "en" || (!spoken.is_empty() && l == spoken)
    });
    m
}

fn format(f: &Value, duration: f64, live: bool) -> Option<Format> {
    let codec = |k: &str| f[k].as_str().filter(|c| *c != "none").map(String::from);
    let (v, a) = (codec("vcodec"), codec("acodec"));
    let none = |k: &str| f[k].as_str() == Some("none");
    // Storyboards have neither; a format that says nothing has both.
    let video = v.is_some() || !none("vcodec");
    let audio = a.is_some() || !none("acodec");
    let protocol = text(&f["protocol"]);
    if (!video && !audio) || protocol == "mhtml" || f["has_drm"].as_bool() == Some(true) {
        return None;
    }
    let url = edl(f, live).unwrap_or_else(|| text(&f["url"]));
    if url.is_empty() {
        return None;
    }
    let height = f["height"].as_u64().unwrap_or(0) as u32;
    let kbps = ["tbr", "vbr", "abr"]
        .iter()
        .find_map(|k| f[*k].as_f64())
        .unwrap_or(0.0);
    let bytes = f["filesize"]
        .as_f64()
        .or(f["filesize_approx"].as_f64())
        .unwrap_or(kbps * 125.0 * duration);
    let mut parts = Vec::new();
    if video {
        let fps = f["fps"].as_f64().unwrap_or(0.0);
        let mut size = match height {
            0 => match text(&f["format_note"]) {
                n if n.is_empty() => text(&f["format_id"]),
                n => n,
            },
            h => format!("{h}p"),
        };
        if fps > 31.0 && height > 0 {
            size += &format!("{fps:.0}");
        }
        parts.push(size);
        match f["dynamic_range"].as_str() {
            Some(r) if r != "SDR" => parts.push(r.to_string()),
            _ => {}
        }
    } else {
        match (kbps, f["language"].as_str()) {
            (k, l) if k > 0.0 => {
                parts.push(format!("{k:.0} kbps"));
                parts.extend(l.map(String::from));
            }
            _ => parts.push(text(&f["format_id"])),
        }
    }
    for c in [&v, &a].into_iter().flatten() {
        parts.push(codec_label(c).to_string());
    }
    let ext = text(&f["ext"]);
    if !ext.is_empty() {
        parts.push(ext.clone());
    }
    if bytes > 0.0 {
        parts.push(format!("~{}", time::size(bytes as u64)));
    }
    if video && !audio {
        // (Its sound is chosen beside it.)
    } else if video {
        parts.push("with sound".into());
    }
    Some(Format {
        id: text(&f["format_id"]),
        label: parts.join(" · "),
        ext,
        video,
        audio,
        height,
        kbps,
        lang: text(&f["language"]),
        url,
        headers: f["http_headers"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
            .collect(),
        cookies: cookies(&text(&f["cookies"])),
    })
}

/// yt-dlp's cookies ("a=1; Domain=.x.com; Path=/; b=2; Domain=…") as the
/// Set-Cookie lines FFmpeg takes.
pub(crate) fn cookies(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in s.split("; ").map(str::trim).filter(|p| !p.is_empty()) {
        let name = part.split('=').next().unwrap_or("").to_lowercase();
        match out.last_mut() {
            Some(l)
                if matches!(
                    name.as_str(),
                    "domain"
                        | "path"
                        | "expires"
                        | "secure"
                        | "version"
                        | "max-age"
                        | "httponly"
                        | "samesite"
                ) =>
            {
                *l += &format!("; {part}");
            }
            _ => out.push(part.to_string()),
        }
    }
    out
}

/// A video given as pieces (DASH), joined into one mpv can seek in.
fn edl(f: &Value, live: bool) -> Option<String> {
    let pieces = f["fragments"].as_array()?;
    if live || text(&f["protocol"]) != "http_dash_segments" || pieces.len() < 2 {
        return None;
    }
    let base = text(&f["fragment_base_url"]);
    let address = |p: &Value| -> Option<String> {
        match p["url"].as_str() {
            Some(u) if u.contains("://") => Some(u.to_string()),
            Some(u) => sniff::join(&base, u),
            None => sniff::join(&base, p["path"].as_str()?),
        }
    };
    let quote = |u: String| format!("%{}%{u}", u.len());
    let mut out = String::from("edl://");
    let mut rest = pieces.as_slice();
    // The first, without a length, says how to read the others.
    if pieces[0]["duration"].is_null() {
        out += &format!("!mp4_dash,init={};", quote(address(&pieces[0])?));
        rest = &pieces[1..];
    }
    for p in rest {
        out += &quote(address(p)?);
        if let Some(d) = p["duration"].as_f64() {
            out += &format!(",length={d}");
        }
        out.push(';');
    }
    Some(out)
}

impl Media {
    pub fn videos(&self) -> Vec<&Format> {
        self.formats.iter().filter(|f| f.video).collect()
    }
    /// Which of `sounds()` to start with: the best in this language, or the
    /// best there is.
    pub fn first_sound(&self, lang: &str) -> Option<usize> {
        let v = self.sounds();
        v.iter()
            .position(|f| crate::lang::is(lang, &f.lang))
            .or((!v.is_empty()).then_some(0))
    }
    pub fn sounds(&self) -> Vec<&Format> {
        let mut v: Vec<&Format> = self.formats.iter().filter(|f| !f.video).collect();
        v.sort_by(|a, b| b.kbps.total_cmp(&a.kbps));
        v
    }

    /// The picks as formats: video `v` (of `videos()`), sound `a` (of
    /// `sounds()`; not needed when the video has its own).
    fn picked(&self, v: Option<usize>, a: Option<usize>) -> (Option<&Format>, Option<&Format>) {
        let video = v.and_then(|i| self.videos().get(i).copied());
        let sound = a
            .and_then(|i| self.sounds().get(i).copied())
            .filter(|_| video.is_none_or(|v| !v.audio));
        (video, sound)
    }

    /// What to give the player to stream it.
    pub fn source(&self, v: Option<usize>, a: Option<usize>) -> Result<Source> {
        let (video, sound) = self.picked(v, a);
        let first = video
            .or(sound)
            .context("choose a video or a sound format")?;
        Ok(Source {
            url: first.url.clone(),
            audio: video.and(sound).map(|s| s.url.clone()),
            headers: first.headers.clone(),
            cookies: first.cookies.clone(),
        })
    }
}

pub const SAVE_AS: [&str; 6] = [
    "MP4",
    "MKV",
    "WebM",
    "MP3 (sound)",
    "M4A (sound)",
    "Opus (sound)",
];
const SAVE_EXT: [&str; 6] = ["mp4", "mkv", "webm", "mp3", "m4a", "opus"];

#[derive(Debug, Clone, PartialEq)]
pub struct Save {
    pub media: Media,
    pub video: Option<usize>,
    pub audio: Option<usize>,
    /// Into `SAVE_AS`.
    pub container: usize,
    pub subtitles: bool,
    pub dir: PathBuf,
    pub cookies: Cookies,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SaveProgress {
    /// 0..1, below 0 when not known.
    pub fraction: f32,
    pub text: String,
}

/// Saves it to disk and returns the file.
pub fn save(s: &Save, cancel: &Cancel, mut progress: impl FnMut(SaveProgress)) -> Result<PathBuf> {
    std::fs::create_dir_all(&s.dir)?;
    if s.media.via == "yt-dlp" {
        return save_ytdlp(s, cancel, progress);
    }
    // Found some other way: FFmpeg copies the stream into a file.
    use crate::export::{self, Container};
    let container = [
        Container::Mp4,
        Container::Mkv,
        Container::Webm,
        Container::Mp3,
        Container::M4a,
        Container::Opus,
    ][s.container.min(5)];
    let source = s.media.source(s.video, s.audio)?;
    let output = export::free_name(&s.dir, &s.media.title, container.ext());
    let encode = container.audio_only().then(|| export::Encode {
        codec: export::VideoCodec::H264,
        quality: 2,
        hardware: false,
        height: 0,
        interlaced: false,
        enhancements: Default::default(),
        own_shaders: Vec::new(),
        speed: 1.0,
        pitch: 0,
        caps: Default::default(),
    });
    let job = export::Job {
        source,
        output: output.clone(),
        container,
        encode,
        range: None,
    };
    export::run(&job, cancel, |p| {
        progress(SaveProgress {
            fraction: p.fraction,
            text: match p.fraction {
                f if f < 0.0 => "Saving…".into(),
                f => format!("{:.0} %", f * 100.0),
            },
        })
    })?;
    Ok(output)
}

fn save_arguments(s: &Save) -> Vec<String> {
    let ext = SAVE_EXT[s.container.min(5)];
    let sound_only = s.container >= 3;
    let (video, sound) = s.media.picked(s.video, s.audio);
    let ids: Vec<&str> = match sound_only {
        true => sound.or(video).into_iter().map(|f| f.id.as_str()).collect(),
        false => [video, sound]
            .into_iter()
            .flatten()
            .map(|f| f.id.as_str())
            .collect(),
    };
    let mut a: Vec<String> = [
        "--no-playlist",
        "--no-warnings",
        "--newline",
        "--progress",
        "--no-simulate",
        "--windows-filenames",
        "--trim-filenames",
        "180",
        "--progress-template",
        "download:@%(progress.downloaded_bytes)s|%(progress.total_bytes,progress.total_bytes_estimate)s|%(progress._speed_str)s|%(progress._eta_str)s",
        "--print",
        "after_move:=%(filepath)s",
        "--embed-metadata",
    ]
    .map(String::from)
    .to_vec();
    if !ids.is_empty() {
        a.extend(["-f".into(), ids.join("+")]);
    }
    if sound_only {
        a.extend(["-x", "--audio-format", ext, "--audio-quality", "0"].map(String::from));
    } else {
        a.extend(["--merge-output-format", ext, "--remux-video", ext].map(String::from));
        if s.subtitles {
            a.extend(
                [
                    "--write-subs",
                    "--embed-subs",
                    "--sub-langs",
                    "all,-live_chat",
                ]
                .map(String::from),
            );
        }
    }
    a.extend(s.cookies.args());
    a.extend([
        "-P".into(),
        s.dir.to_string_lossy().into_owned(),
        "-o".into(),
        "%(title)s.%(ext)s".into(),
        "--".into(),
        s.media.page.clone(),
    ]);
    a
}

fn save_ytdlp(
    s: &Save,
    cancel: &Cancel,
    mut progress: impl FnMut(SaveProgress),
) -> Result<PathBuf> {
    let mut c = ytdlp()?;
    c.args(save_arguments(s));
    let mut file = None;
    let done = process::run(c, cancel, |l| {
        if let Some(p) = l.strip_prefix('=') {
            file = Some(PathBuf::from(p));
        } else if let Some(p) = l.trim_start().strip_prefix('@') {
            progress(read_progress(p));
        } else if l.starts_with("[Merger]")
            || l.starts_with("[ExtractAudio]")
            || l.starts_with("[VideoRemuxer]")
        {
            progress(SaveProgress {
                fraction: -1.0,
                text: "Putting it together…".into(),
            });
        }
    })?;
    if done.cancelled {
        bail!("cancelled");
    }
    anyhow::ensure!(done.ok, "{}", process::reason(&done.errors));
    file.filter(|f: &PathBuf| Path::exists(f))
        .context("yt-dlp did not say where the file is")
}

fn read_progress(l: &str) -> SaveProgress {
    let f: Vec<&str> = l.split('|').map(str::trim).collect();
    let n = |i: usize| f.get(i).and_then(|v| v.parse::<f64>().ok());
    let word = |i: usize| {
        f.get(i)
            .filter(|w| !w.is_empty() && !w.contains("NA") && !w.contains("Unknown"))
            .copied()
    };
    let fraction = match (n(0), n(1)) {
        (Some(a), Some(b)) if b > 0.0 => (a / b).min(1.0) as f32,
        _ => -1.0,
    };
    let mut text = vec![match (n(0), fraction) {
        (_, x) if x >= 0.0 => format!("{:.0} %", x * 100.0),
        (Some(a), _) => time::size(a as u64),
        _ => "Saving…".into(),
    }];
    text.extend(word(2).map(String::from));
    text.extend(word(3).map(|e| format!("{e} left")));
    SaveProgress {
        fraction,
        text: text.join(" · "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Media {
        parse(
            &json!({
                "title": "A film", "channel": "Someone", "duration": 100.0, "language": "de",
                "formats": [
                    {"format_id": "sb0", "vcodec": "none", "acodec": "none", "url": "x", "protocol": "mhtml"},
                    {"format_id": "139", "vcodec": "none", "acodec": "mp4a.40.5", "abr": 48.0, "tbr": 48.0, "ext": "m4a", "url": "https://a/139"},
                    {"format_id": "251", "vcodec": "none", "acodec": "opus", "tbr": 130.0, "ext": "webm", "url": "https://a/251"},
                    {"format_id": "18", "vcodec": "avc1.42001E", "acodec": "mp4a.40.2", "height": 360, "fps": 30, "ext": "mp4", "url": "https://a/18"},
                    {"format_id": "313", "vcodec": "vp09.00", "acodec": "none", "height": 2160, "fps": 60, "tbr": 18000.0,
                     "filesize": 225000000, "ext": "webm", "url": "https://a/313", "http_headers": {"User-Agent": "U"},
                     "cookies": "a=1; Domain=.x.com; Path=/; Secure; b=2; Domain=.x.com"}
                ],
                "subtitles": {"en": [{"ext": "json3", "url": "j"}, {"ext": "vtt", "url": "v", "name": "English"}]},
                "automatic_captions": {"de": [{"ext": "vtt", "url": "d"}], "fr": [{"ext": "vtt", "url": "f"}]}
            }),
            "https://site/1",
            "yt-dlp",
        )
    }

    #[test]
    fn formats_and_streams() {
        let m = sample();
        assert_eq!(m.author, "Someone");
        let labels: Vec<&str> = m.videos().iter().map(|f| f.label.as_str()).collect();
        assert_eq!(labels[0], "2160p60 · VP9 · webm · ~225.0 MB");
        assert!(
            labels[1].starts_with("360p · H.264 · AAC · mp4") && labels[1].ends_with("with sound")
        );
        assert_eq!(m.sounds()[0].id, "251");
        let s = m.source(Some(0), Some(0)).unwrap();
        assert_eq!(
            (s.url.as_str(), s.audio.as_deref()),
            ("https://a/313", Some("https://a/251"))
        );
        assert_eq!(
            s.cookies,
            ["a=1; Domain=.x.com; Path=/; Secure", "b=2; Domain=.x.com"]
        );
        // The small one has its own sound.
        assert_eq!(m.source(Some(1), Some(0)).unwrap().audio, None);
        assert!(m.source(None, None).is_err());
        let subs: Vec<&str> = m.subtitles.iter().map(|s| s.lang.as_str()).collect();
        assert_eq!(subs, ["en", "de"]);
        assert_eq!(m.subtitles[0].url, "v");
    }

    #[test]
    fn what_yt_dlp_is_asked() {
        let mut s = Save {
            media: sample(),
            video: Some(0),
            audio: Some(1),
            container: 1,
            subtitles: true,
            dir: "/d".into(),
            cookies: Cookies::None,
        };
        let l = save_arguments(&s).join(" ");
        assert!(
            l.contains("-f 313+139 ") && l.contains("--merge-output-format mkv"),
            "{l}"
        );
        assert!(!l.contains("cookies"), "{l}");
        assert!(l.ends_with("-- https://site/1"), "{l}");
        s.container = 3;
        s.cookies = Cookies::Firefox;
        let l = save_arguments(&s).join(" ");
        assert!(
            l.contains("-x --audio-format mp3") && l.contains("--cookies-from-browser firefox"),
            "{l}"
        );
    }

    #[test]
    fn progress_lines() {
        let p = read_progress("50|200|  1.2MiB/s|00:10");
        assert_eq!(p.fraction, 0.25);
        assert_eq!(p.text, "25 % · 1.2MiB/s · 00:10 left");
        assert_eq!(read_progress("NA|NA|NA|NA").fraction, -1.0);
    }

    #[test]
    fn playlists_and_pieces() {
        let m = parse(
            &json!({"title": "P", "entries": [{"title": "One", "url": "https://s/1"}, {"url": "https://s/2"}]}),
            "u",
            "yt-dlp",
        );
        assert_eq!(m.entries[0], ("One".into(), "https://s/1".into()));
        assert_eq!(m.entries[1].0, "https://s/2");
        let e = edl(
            &json!({"protocol": "http_dash_segments", "fragment_base_url": "https://c/d/",
                "fragments": [{"path": "init"}, {"path": "1", "duration": 4.0}, {"url": "https://c/2"}]}),
            false,
        );
        assert_eq!(
            e.unwrap(),
            "edl://!mp4_dash,init=%16%https://c/d/init;%13%https://c/d/1,length=4;%11%https://c/2;"
        );
    }

    #[test]
    fn not_addresses() {
        let c = Cancel::default();
        assert!(scan("hello there", &Cookies::None, &c).is_err());
        assert_eq!(
            scan("https://a.b/x%20y.mp4", &Cookies::None, &c)
                .unwrap()
                .title,
            "x y.mp4"
        );
    }
}
