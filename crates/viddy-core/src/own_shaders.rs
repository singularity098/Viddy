//! Shaders of your own, from a folder you choose: mpv's kind (`//!HOOK`),
//! which playing and the desktop's exports run as they are.

use crate::enhance::Shader;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};

/// One found in the folder.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnShader {
    pub path: PathBuf,
    /// Its place in the folder, without the ending: "Anime4K/Restore".
    pub name: String,
    /// It draws with compute shaders, which phones can't.
    pub computes: bool,
}

/// How far below the folder they are looked for, how many are listed, and how
/// large one may be.
const DEPTH: u32 = 3;
const MOST: usize = 300;
const LARGEST: u64 = 4 << 20;

fn read(path: &Path) -> Option<String> {
    let mut code = String::new();
    // (Only files: a pipe would be waited for.)
    if !path.metadata().ok()?.is_file() {
        return None;
    }
    std::fs::File::open(path)
        .ok()?
        .take(LARGEST + 1)
        .read_to_string(&mut code)
        .ok()?;
    (code.len() as u64 <= LARGEST && code.lines().any(|l| l.starts_with("//!HOOK"))).then_some(code)
}

/// Those in the folder, by name. Files of other kinds, RetroArch's among
/// them, are left out.
pub fn find(dir: &Path) -> Vec<OwnShader> {
    let mut out = Vec::new();
    let mut seen = 0;
    look(dir, dir, DEPTH, &mut seen, &mut out);
    out.sort_by_key(|s| s.name.to_lowercase());
    out
}

fn look(root: &Path, dir: &Path, depth: u32, seen: &mut usize, out: &mut Vec<OwnShader>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        *seen += 1;
        // (A folder chosen by mistake may hold no end of files.)
        if *seen > 20 * MOST || out.len() >= MOST {
            return;
        }
        let path = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            if depth > 0 {
                look(root, &path, depth - 1, seen, out);
            }
            continue;
        }
        let ending = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !["glsl", "hook"]
            .iter()
            .any(|e| e.eq_ignore_ascii_case(ending))
        {
            continue;
        }
        let Some(code) = read(&path) else {
            continue;
        };
        let within = path.strip_prefix(root).unwrap_or(&path);
        out.push(OwnShader {
            name: within.with_extension("").to_string_lossy().into_owned(),
            computes: code.lines().any(|l| l.starts_with("//!COMPUTE")),
            path,
        });
    }
}

/// One as the player takes it, as the file is now.
pub fn load(path: &Path) -> Option<Shader> {
    let code = read(path)? + "\n";
    let mut h = DefaultHasher::new();
    code.hash(&mut h);
    Some(Shader {
        // (Its own name may hold what mpv's list of files can't.)
        name: format!("own-{:016x}.glsl", h.finish()),
        code,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_mpv_shaders_alone() {
        let dir = tempfile::tempdir().unwrap();
        let put = |name: &str, code: &str| {
            let p = dir.path().join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, code).unwrap();
        };
        let hook = "//!HOOK MAIN\n//!BIND HOOKED\nvec4 hook() { return HOOKED_tex(HOOKED_pos); }";
        put("b.glsl", hook);
        put("A/c.hook", &format!("//!COMPUTE 8 8\n{hook}"));
        put("retroarch.glsl", "#version 130\nvoid main() {}");
        put("notes.txt", hook);
        let found = find(dir.path());
        let names: Vec<_> = found
            .iter()
            .map(|s| (s.name.as_str(), s.computes))
            .collect();
        assert_eq!(names, [("A/c", true), ("b", false)]);
        let shader = load(&found[1].path).unwrap();
        assert!(shader.name.starts_with("own-") && shader.code.ends_with('\n'));
        assert_eq!(load(&dir.path().join("notes")), None);
    }
}
