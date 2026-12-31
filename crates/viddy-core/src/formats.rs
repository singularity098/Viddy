//! Which files are what, by their extension.

use std::path::Path;

/// Everything FFmpeg plays under a name people use.
pub const VIDEO: &[&str] = &[
    "mkv", "mk3d", "mp4", "m4v", "mov", "qt", "webm", "avi", "divx", "wmv", "asf", "flv", "f4v",
    "mpg", "mpeg", "mpe", "m1v", "m2v", "mpv", "vob", "evo", "ts", "m2ts", "mts", "m2t", "tp",
    "trp", "3gp", "3g2", "ogv", "ogm", "rm", "rmvb", "h264", "264", "avc", "h265", "265", "hevc",
    "h266", "266", "vvc", "av1", "ivf", "obu", "y4m", "mxf", "gxf", "dv", "dif", "nut", "nsv",
    "wtv", "dvr-ms", "bik", "bk2", "smk", "roq", "amv", "mjpeg", "mjpg", "swf", "gif", "apng",
];

pub const AUDIO: &[&str] = &[
    "mp3", "m4a", "m4b", "aac", "flac", "ogg", "oga", "opus", "wav", "w64", "rf64", "aif", "aiff",
    "aifc", "wma", "alac", "ape", "wv", "tta", "tak", "mka", "weba", "ac3", "eac3", "dts", "dtshd",
    "thd", "truehd", "mpa", "mp2", "mp1", "amr", "awb", "au", "snd", "caf", "ra", "mpc", "mp+",
    "spx", "gsm", "voc", "dsf", "dff", "shn", "ofr", "mlp",
];

pub const SUBTITLE: &[&str] = &[
    "srt", "ass", "ssa", "vtt", "sub", "idx", "sup", "smi", "sami", "ttml", "dfxp", "lrc", "mpl2",
    "txt",
];

pub const PLAYLIST: &[&str] = &["m3u8", "mpd"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Folder,
    Video,
    Audio,
    Subtitle,
    Other,
}

pub fn ext(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// By name only: the file is not opened.
pub fn kind(path: &Path) -> Kind {
    let e = ext(path);
    let e = e.as_str();
    if VIDEO.contains(&e) || PLAYLIST.contains(&e) {
        Kind::Video
    } else if AUDIO.contains(&e) {
        Kind::Audio
    } else if SUBTITLE.contains(&e) {
        Kind::Subtitle
    } else {
        Kind::Other
    }
}

pub fn playable(path: &Path) -> bool {
    matches!(kind(path), Kind::Video | Kind::Audio)
}

/// An address rather than a file: `https://…`, `rtsp://…`.
pub fn is_url(s: &str) -> bool {
    s.split_once("://").is_some_and(|(scheme, rest)| {
        !rest.is_empty()
            && scheme.len() > 1
            && scheme != "file"
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(kind(Path::new("/a/B.MKV")), Kind::Video);
        assert_eq!(kind(Path::new("x.flac")), Kind::Audio);
        assert_eq!(kind(Path::new("x.en.srt")), Kind::Subtitle);
        assert_eq!(kind(Path::new("x")), Kind::Other);
    }

    /// Every kind of video has a type and an icon on Linux, and is offered
    /// Viddy on Android.
    #[test]
    fn none_without_type_or_icon() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap();
        let types = read("packaging/linux/viddy-video.xml");
        let entry = read("packaging/linux/viddy.desktop");
        let android = read("android/app/src/main/AndroidManifest.xml");
        for e in VIDEO.iter().chain(PLAYLIST) {
            assert!(types.contains(&format!("\"*.{e}\"")), "no type: {e}");
            assert!(android.contains(&format!("\".*\\\\.{e}\"")), "Android: {e}");
        }
        for t in types.split("<mime-type type=\"").skip(1) {
            let (name, rest) = t.split_once('"').unwrap();
            assert!(
                entry.contains(&format!("{name};")),
                "not in the entry: {name}"
            );
            let icon = rest.split_once("<icon name=\"viddy-").unwrap().1;
            let icon = icon.split_once('"').unwrap().0;
            let dir = root.join("assets/icons/file-icons");
            assert!(dir.join(format!("svg/{icon}.svg")).exists(), "{icon}");
            for size in [16, 32, 48, 64, 128, 256, 512] {
                assert!(dir.join(format!("png/{size}/{icon}.png")).exists());
            }
        }
    }

    #[test]
    fn urls() {
        assert!(is_url("https://example.com/watch?v=1"));
        assert!(is_url("rtsp://cam/1"));
        assert!(!is_url("/home/me/a.mkv"));
        assert!(!is_url("file:///home/me/a.mkv"));
        assert!(!is_url("https://"));
    }
}
