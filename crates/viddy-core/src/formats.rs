//! Which files are what, by their extension.

use std::path::Path;

/// Everything FFmpeg plays under a name people use. (Not .bk2, Bink 2, which
/// it has no decoder for, nor .swf, of which it plays only videos put in it.)
pub const VIDEO: &[&str] = &[
    "mkv", "mk3d", "mp4", "m4v", "mov", "qt", "webm", "avi", "divx", "wmv", "asf", "flv", "f4v",
    "mpg", "mpeg", "mpe", "m1v", "m2v", "mpv", "vob", "evo", "ts", "m2ts", "mts", "m2t", "tp",
    "trp", "3gp", "3g2", "ogv", "ogm", "rm", "rmvb", "h264", "264", "avc", "h265", "265", "hevc",
    "h266", "266", "vvc", "av1", "ivf", "obu", "y4m", "mxf", "gxf", "dv", "dif", "nut", "nsv",
    "wtv", "dvr-ms", "bik", "smk", "roq", "amv", "mjpeg", "mjpg", "mj2", "insv", "360", "lrv",
    "dav", "gif", "apng", "avif",
];

/// Files that hold a whole disc: only on the desktop, as discs are.
pub const DISC: &[&str] = if cfg!(target_os = "android") {
    &[]
} else {
    &["iso"]
};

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
    if VIDEO.contains(&e) || PLAYLIST.contains(&e) || DISC.contains(&e) {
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

/// An address rather than a file: `https://…`, `rtsp://…`. (Not one of a
/// network share, which is a folder like others: [`crate::smb`].)
pub fn is_url(s: &str) -> bool {
    s.split_once("://").is_some_and(|(scheme, rest)| {
        !rest.is_empty()
            && scheme.len() > 1
            && scheme != "file"
            && !scheme.eq_ignore_ascii_case("smb")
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
        assert_eq!(kind(Path::new("Film.iso")), Kind::Video);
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
            assert!(android.contains(&format!("\".*\\\\.{e}\"")), "Android: {e}");
            // Most are photos: they are offered Viddy, but keep their icon.
            if *e == "avif" {
                assert!(entry.contains("image/avif;"));
                continue;
            }
            assert!(types.contains(&format!("\"*.{e}\"")), "no type: {e}");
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

    /// What KDE's Default Applications page makes a video player the default
    /// for (Plasma 6.6's componentchooservideoplayer.cpp). It lists programs of
    /// the category Video, and warns of each type they do not name.
    #[test]
    fn can_be_the_default_in_kde() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let entry = std::fs::read_to_string(root.join("packaging/linux/viddy.desktop")).unwrap();
        let list = |key: &str| -> Vec<&str> {
            let line = entry.lines().find_map(|l| l.strip_prefix(key)).unwrap();
            line.split(';').collect()
        };
        assert!(list("Categories=").contains(&"Video"));
        let types = list("MimeType=");
        for t in [
            "3gp",
            "3gpp",
            "3gpp2",
            "avi",
            "divx",
            "dv",
            "fli",
            "flv",
            "mp2t",
            "mp4",
            "mp4v-es",
            "mpeg",
            "msvideo",
            "ogg",
            "quicktime",
            "vnd.divx",
            "vnd.mpegurl",
            "vnd.rn-realvideo",
            "webm",
            "x-avi",
            "x-flv",
            "x-m4v",
            "x-matroska",
            "x-mpeg2",
            "x-ms-asf",
            "x-msvideo",
            "x-ms-wmv",
            "x-ms-wmx",
            "x-ogm",
            "x-ogm+ogg",
            "x-theora",
            "x-theora+ogg",
        ] {
            assert!(types.contains(&format!("video/{t}").as_str()), "{t}");
        }
        assert!(types.contains(&"application/x-matroska"));
    }

    #[test]
    fn urls() {
        assert!(is_url("https://example.com/watch?v=1"));
        assert!(is_url("rtsp://cam/1"));
        assert!(!is_url("/home/me/a.mkv"));
        assert!(!is_url("file:///home/me/a.mkv"));
        assert!(!is_url("https://"));
        assert!(!is_url("smb://nas/films"));
    }
}
