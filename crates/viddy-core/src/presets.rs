//! RetroArch's shader presets (`.slangp`), in a folder you choose, such as its
//! `slang-shaders`. There are thousands, in folders within folders: they are
//! gone through folder by folder, or searched.

use std::path::Path;

/// How far below the folder they are looked for, how many files are looked
/// at, and how many a search shows.
const DEPTH: u32 = 8;
const MOST: usize = 60_000;
const SHOWN: usize = 300;

/// The presets in the folder: their places in it, with `/`, in order.
pub fn find(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = 0;
    look(dir, "", DEPTH, &mut seen, &mut out);
    out.sort_by_key(|p| p.to_lowercase());
    out
}

fn look(dir: &Path, within: &str, depth: u32, seen: &mut usize, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        *seen += 1;
        // (A folder chosen by mistake may hold no end of files.)
        if *seen > MOST {
            return;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = format!("{within}{name}");
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            if depth > 0 {
                look(&entry.path(), &format!("{path}/"), depth - 1, seen, out);
            }
        } else if name.to_ascii_lowercase().ends_with(".slangp") {
            out.push(path);
        }
    }
}

/// A line of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// Its name, without folders (a search's have them) and ending.
    pub name: String,
    /// Its place in the folder.
    pub path: String,
    pub folder: bool,
}

fn without_ending(p: &str) -> &str {
    p.rsplit_once('.').map_or(p, |(name, _)| name)
}

/// What is listed: the folders and presets in `at` ("" for the top, else
/// "crt/"), or with words in `search`, the presets anywhere that have them all.
pub fn rows(found: &[String], at: &str, search: &str) -> Vec<Row> {
    let words: Vec<String> = search.split_whitespace().map(str::to_lowercase).collect();
    if !words.is_empty() {
        return found
            .iter()
            .filter(|p| {
                let p = without_ending(p).to_lowercase();
                words.iter().all(|w| p.contains(w))
            })
            .take(SHOWN)
            .map(|p| Row {
                name: without_ending(p).to_string(),
                path: p.clone(),
                folder: false,
            })
            .collect();
    }
    let mut folders: Vec<Row> = Vec::new();
    let mut presets = Vec::new();
    for p in found {
        let Some(rest) = p.strip_prefix(at) else {
            continue;
        };
        match rest.split_once('/') {
            Some((folder, _)) => {
                if folders.last().is_none_or(|f| f.name != folder) {
                    folders.push(Row {
                        name: folder.to_string(),
                        path: format!("{at}{folder}/"),
                        folder: true,
                    });
                }
            }
            None => presets.push(Row {
                name: without_ending(rest).to_string(),
                path: p.clone(),
                folder: false,
            }),
        }
    }
    folders.append(&mut presets);
    folders
}

/// The folder above `at`.
pub fn above(at: &str) -> String {
    match at.trim_end_matches('/').rsplit_once('/') {
        Some((up, _)) => format!("{up}/"),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_through_folders_and_searches() {
        let dir = tempfile::tempdir().unwrap();
        for p in [
            "crt/crt-geom.slangp",
            "crt/shaders/geom.slang",
            "bezel/Mega/Presets/smooth.slangp",
            "top.SLANGP",
            "old.glslp",
            ".git/x.slangp",
        ] {
            let p = dir.path().join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        }
        let found = find(dir.path());
        assert_eq!(
            found,
            [
                "bezel/Mega/Presets/smooth.slangp",
                "crt/crt-geom.slangp",
                "top.SLANGP"
            ]
        );
        let names = |at, search| {
            rows(&found, at, search)
                .into_iter()
                .map(|r| (r.name, r.folder))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names("", ""),
            [
                ("bezel".into(), true),
                ("crt".into(), true),
                ("top".into(), false)
            ]
        );
        assert_eq!(names("crt/", ""), [("crt-geom".into(), false)]);
        assert_eq!(
            names("crt/", "SMOOTH mega"),
            [("bezel/Mega/Presets/smooth".into(), false)]
        );
        assert_eq!(above("bezel/Mega/"), "bezel/");
        assert_eq!(above("bezel/"), "");
    }
}
