//! Finding the subtitle files that go with a video.

use crate::formats;
use std::path::{Path, PathBuf};

const FOLDERS: &[&str] = &[
    "subs",
    "sub",
    "subtitles",
    "subtitle",
    "legendas",
    "untertitel",
];

/// The subtitle files for `video`: those beside it whose name starts with
/// its own, and those in a "Subs" folder beside it, there either under the
/// video's name (as a file or a folder), or all of them when this is the
/// folder's only video.
pub fn find(video: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(stem)) = (video.parent(), video.file_stem()) else {
        return Vec::new();
    };
    let stem = stem.to_string_lossy().to_lowercase();
    let mut out = Vec::new();
    let mut subdirs = Vec::new();
    let mut videos = 0;
    for p in list(dir) {
        if p.is_dir() {
            if FOLDERS.contains(&name(&p).as_str()) {
                subdirs.push(p);
            }
        } else if formats::kind(&p) == formats::Kind::Video {
            videos += 1;
        } else if is_sub(&p) && belongs(&name(&p), &stem) {
            out.push(p);
        }
    }
    for d in subdirs {
        for p in list(&d) {
            if p.is_dir() {
                if name(&p) == stem {
                    out.extend(list(&p).into_iter().filter(|p| is_sub(p)));
                }
            } else if is_sub(&p) && (videos <= 1 || belongs(&name(&p), &stem)) {
                out.push(p);
            }
        }
    }
    out.sort_by(|a, b| crate::browse::natural(&a.to_string_lossy(), &b.to_string_lossy()));
    out
}

/// "movie.en.srt" goes with "movie", "movie 2.srt" does not.
fn belongs(file: &str, stem: &str) -> bool {
    file.strip_prefix(stem)
        .is_some_and(|rest| rest.starts_with(['.', '_', '-', '[', '(']))
}

fn is_sub(p: &Path) -> bool {
    let e = formats::ext(p);
    // A .sub with an .idx beside it is that one's pictures.
    formats::SUBTITLE.contains(&e.as_str())
        && e != "txt"
        && !(e == "sub" && p.with_extension("idx").is_file())
}

fn name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn list(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beside_and_in_subs() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        std::fs::create_dir_all(d.join("Subs/Film")).unwrap();
        for f in [
            "Film.mkv",
            "Film.srt",
            "Film.en.ass",
            "Film 2.srt",
            "notes.txt",
            "Subs/2_English.srt",
            "Subs/Film/3_German.srt",
        ] {
            std::fs::write(d.join(f), "").unwrap();
        }
        let got = |v: &str| -> Vec<String> {
            find(&d.join(v))
                .iter()
                .map(|p| p.strip_prefix(d).unwrap().display().to_string())
                .collect()
        };
        assert_eq!(
            got("Film.mkv"),
            [
                "Film.en.ass",
                "Film.srt",
                "Subs/2_English.srt",
                "Subs/Film/3_German.srt"
            ]
        );
        // With a second video, only those that name it.
        std::fs::write(d.join("Film 2.mkv"), "").unwrap();
        assert_eq!(got("Film 2.mkv"), ["Film 2.srt"]);
        assert_eq!(got("Film.mkv").len(), 3);
    }
}
