//! The file browser: listing folders, their order, the path's levels, and
//! looking for files below a folder.

use crate::files::{self, Meta};
use crate::formats::{self, Kind};
use crate::process::Cancel;
use crate::smb;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
    pub size: u64,
    /// A link: when it is a folder, it may lead back up.
    pub link: bool,
}

/// The folder's entries, folders first, in the order people count in. Hidden
/// files, and those Viddy can't play, only when `all`.
pub fn list(dir: &Path, all: bool) -> std::io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for (path, meta) in files::list(dir)? {
        out.extend(entry(&path, meta, all));
    }
    sort(&mut out);
    Ok(out)
}

fn entry(path: &Path, meta: Meta, all: bool) -> Option<Entry> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    if name.starts_with('.') && !all {
        return None;
    }
    let kind = if meta.dir {
        Kind::Folder
    } else {
        formats::kind(path)
    };
    if !all && matches!(kind, Kind::Other | Kind::Subtitle) {
        return None;
    }
    Some(Entry {
        path: path.to_path_buf(),
        name,
        kind,
        size: if meta.dir { 0 } else { meta.len },
        link: meta.link,
    })
}

fn sort(v: &mut [Entry]) {
    v.sort_by(|a, b| {
        (a.kind != Kind::Folder)
            .cmp(&(b.kind != Kind::Folder))
            .then_with(|| natural(&a.name, &b.name))
    });
}

/// "Part 2" before "Part 10", whatever the case.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let number = |i: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = i.next_if(char::is_ascii_digit) {
                        s.push(c);
                    }
                    s.trim_start_matches('0').to_string()
                };
                let (m, n) = (number(&mut a), number(&mut b));
                let o = m.len().cmp(&n.len()).then_with(|| m.cmp(&n));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(x), Some(y)) => {
                let o = x.to_lowercase().cmp(y.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                a.next();
                b.next();
            }
        }
    }
}

/// The playable file before (-1) or after (1) this one in its folder.
pub fn neighbour(path: &Path, step: i32) -> Option<PathBuf> {
    let files: Vec<PathBuf> = list(path.parent()?, false)
        .ok()?
        .into_iter()
        .filter(|e| e.kind != Kind::Folder)
        .map(|e| e.path)
        .collect();
    let i = files.iter().position(|p| p == path)?;
    files.get(i.checked_add_signed(step as isize)?).cloned()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Crumb {
    pub label: String,
    pub path: PathBuf,
}

/// The path's levels, the home folder as "~", a network share as one.
pub fn crumbs(path: &Path, home: Option<&Path>) -> Vec<Crumb> {
    if let Some(u) = smb::url_of(path).and_then(|u| smb::Url::parse(&u)) {
        let depth = u.path.split('/').filter(|s| !s.is_empty()).count();
        let levels: Vec<&Path> = path.ancestors().take(depth + 1).collect();
        return levels
            .into_iter()
            .rev()
            .enumerate()
            .map(|(i, p)| Crumb {
                label: match i {
                    0 => u.shown_share(),
                    _ => p.file_name().unwrap_or_default().to_string_lossy().into(),
                },
                path: p.to_path_buf(),
            })
            .collect();
    }
    let mut out = Vec::new();
    let mut at = PathBuf::new();
    let mut rest = path;
    if let Some((home, below)) = home.and_then(|h| Some((h, path.strip_prefix(h).ok()?))) {
        at = home.to_path_buf();
        out.push(Crumb {
            label: "~".into(),
            path: at.clone(),
        });
        rest = below;
    }
    for c in rest.components() {
        at.push(c);
        out.push(Crumb {
            label: c.as_os_str().to_string_lossy().into_owned(),
            path: at.clone(),
        });
    }
    out
}

/// What people type in a path field: "~/x", "file:///x", "x".
pub fn typed_path(s: &str, home: Option<&Path>) -> PathBuf {
    let s = s.trim();
    if let Some(p) = s.strip_prefix("file://") {
        return PathBuf::from(percent_decode(p));
    }
    match (s.strip_prefix('~'), home) {
        (Some(""), Some(h)) => h.to_path_buf(),
        (Some(r), Some(h)) if r.starts_with('/') => h.join(r.trim_start_matches('/')),
        _ => PathBuf::from(s),
    }
}

/// How a path being typed can be finished: what is in the folder typed so
/// far (up to the last "/") whose name starts with what follows it, in any
/// case. A folder ends in "/"; the start stays as typed. Hidden files only
/// when `all`, or when a "." is typed. It reads the folder, which on a share
/// can take a while; a share not gone to yet is not read.
pub fn completions(typed: &str, home: Option<&Path>, all: bool, max: usize) -> Vec<String> {
    let Some(cut) = typed.rfind('/') else {
        return Vec::new();
    };
    let (head, start) = typed.split_at(cut + 1);
    let dir = typed_path(head, home);
    // (Typing a share's path does not wake it.)
    if !(dir.is_absolute() || smb::is_url(&dir)) || smb::is_asleep(&dir) {
        return Vec::new();
    }
    let Ok(entries) = smb::local(&dir).and_then(|at| Ok(list(&at, all || start.starts_with('.'))?))
    else {
        return Vec::new();
    };
    let start = start.to_lowercase();
    entries
        .into_iter()
        .filter(|e| e.name.to_lowercase().starts_with(&start))
        .map(|e| {
            let end = if e.kind == Kind::Folder { "/" } else { "" };
            format!("{head}{}{end}", e.name)
        })
        .filter(|s| s != typed)
        .take(max)
        .collect()
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| s.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Which of `folders` `dir` is in (the deepest, should they nest).
pub fn place_in(dir: &Path, folders: &[PathBuf]) -> Option<usize> {
    let dir = smb::place(dir);
    folders
        .iter()
        .map(|f| smb::place(f))
        .enumerate()
        .filter(|(_, f)| dir.starts_with(f))
        .max_by_key(|(_, f)| f.components().count())
        .map(|(i, _)| i)
}

/// The one of `folders` that `dir` is in: what a search from `dir` looks
/// through, rather than only below it. (A share's as `dir` has it: where it
/// is mounted.)
pub fn root_of<'a>(dir: &'a Path, folders: &[PathBuf]) -> Option<&'a Path> {
    let f = &folders[place_in(dir, folders)?];
    let levels = |p: &Path| smb::place(p).components().count();
    dir.ancestors().nth(levels(dir) - levels(f))
}

/// Everything playable below `dir` that has all of the words, in any order, in
/// its name or those of the folders down to it from `dir`, and one at least
/// in its name (so a folder found doesn't bring all that is in it); handed
/// over as it is found, at most `max`.
pub fn search(dir: &Path, words: &str, max: usize, cancel: &Cancel, mut found: impl FnMut(Entry)) {
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return;
    }
    let mut left = max;
    // Nearest folders first. Folders that are links are not followed (they
    // may lead back up).
    let mut queue = std::collections::VecDeque::from([(dir.to_path_buf(), String::new())]);
    while let Some((d, folders)) = queue.pop_front() {
        let Ok(entries) = list(&d, false) else {
            continue;
        };
        for e in entries {
            if cancel.is_cancelled() || left == 0 {
                return;
            }
            let name = e.name.to_lowercase();
            if e.kind == Kind::Folder && !e.link {
                queue.push_back((e.path.clone(), format!("{folders}/{name}")));
            }
            if words.iter().any(|w| name.contains(w))
                && words
                    .iter()
                    .all(|w| name.contains(w) || folders.contains(w))
            {
                left -= 1;
                found(e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_path_is_finished() {
        let d = std::env::temp_dir().join(format!("viddy-complete-{}", std::process::id()));
        for f in ["Movies", "Music", ".mine"] {
            std::fs::create_dir_all(d.join(f)).unwrap();
        }
        std::fs::write(d.join("my film.mkv"), "").unwrap();
        let top = d.to_string_lossy();
        let at = |typed: &str| completions(typed, Some(&d), false, 8);
        let all = [
            format!("{top}/Movies/"),
            format!("{top}/Music/"),
            format!("{top}/my film.mkv"),
        ];
        assert_eq!(at(&format!("{top}/")), all);
        assert_eq!(at(&format!("{top}/m")), all);
        assert_eq!(at("~/mo"), ["~/Movies/"]);
        assert_eq!(at("~/."), ["~/.mine/"]);
        assert_eq!(completions("~/", Some(&d), false, 1), ["~/Movies/"]);
        assert!(at("Mo").is_empty() && at("~/none/").is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn counts_as_people_do() {
        let mut v = vec!["Part 10", "part 2", "Part 1", "a", "Part 02b"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["a", "Part 1", "part 2", "Part 02b", "Part 10"]);
    }

    #[test]
    fn lists_searches_and_steps() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        std::fs::create_dir_all(d.join("Shows/S1")).unwrap();
        for f in [
            "2.mkv",
            "10.mp4",
            "x.txt",
            ".h.mkv",
            "Shows/S1/Ep 1 Pilot.mkv",
        ] {
            std::fs::write(d.join(f), "x").unwrap();
        }
        let names =
            |all| -> Vec<String> { list(d, all).unwrap().into_iter().map(|e| e.name).collect() };
        assert_eq!(names(false), ["Shows", "2.mkv", "10.mp4"]);
        assert_eq!(names(true).len(), 5);
        assert_eq!(neighbour(&d.join("2.mkv"), 1), Some(d.join("10.mp4")));
        assert_eq!(neighbour(&d.join("2.mkv"), -1), None);
        let mut hits = Vec::new();
        search(d, "pilot EP", 9, &Cancel::default(), |e| hits.push(e.name));
        assert_eq!(hits, ["Ep 1 Pilot.mkv"]);
        // Words of its folders count too, beside one of its own.
        let found = |words: &str| {
            let mut hits = Vec::new();
            search(d, words, 9, &Cancel::default(), |e| hits.push(e.name));
            hits
        };
        assert_eq!(found("pilot shows"), ["Ep 1 Pilot.mkv"]);
        assert_eq!(found("s1 shows"), ["S1"]);
        assert_eq!(found("shows"), ["Shows"]);
        let folders = [d.to_path_buf(), d.join("Shows")];
        assert_eq!(root_of(&d.join("Shows/S1"), &folders), Some(&*folders[1]));
        assert_eq!(root_of(&d.join("Other"), &folders), Some(d));
        assert_eq!(root_of(Path::new("/elsewhere"), &folders), None);
        // A share's folder, wherever it is mounted this time.
        let folders = ["smb://nas/films".into(), "smb://nas/films/Old".into()];
        let at = Path::new("/run/user/1/kio-fuse-x/smb/me@nas/films/New/A");
        assert_eq!(place_in(at, &folders), Some(0));
        assert_eq!(root_of(at, &folders), at.ancestors().nth(2));
        let at = Path::new("smb://nas/films/Old");
        assert_eq!(root_of(at, &folders), Some(at));
    }

    #[test]
    fn paths() {
        let home = Path::new("/home/me");
        let labels = |p: &str| -> Vec<String> {
            crumbs(Path::new(p), Some(home))
                .into_iter()
                .map(|c| c.label)
                .collect()
        };
        assert_eq!(labels("/home/me/Videos/a"), ["~", "Videos", "a"]);
        assert_eq!(labels("/mnt/x"), ["/", "mnt", "x"]);
        assert_eq!(labels("smb://nas/films"), ["smb://nas/films"]);
        let mounted = "/run/user/1/kio-fuse-x/smb/nas/films/New/A";
        assert_eq!(labels(mounted), ["smb://nas/films", "New", "A"]);
        let up = crumbs(Path::new(mounted), Some(home)).swap_remove(0);
        assert_eq!(up.path, Path::new("/run/user/1/kio-fuse-x/smb/nas/films"));
        assert_eq!(typed_path("~/V", Some(home)), PathBuf::from("/home/me/V"));
        assert_eq!(typed_path("file:///a%20b", None), PathBuf::from("/a b"));
        assert_eq!(percent_decode("100%é"), "100%é");
    }
}
