//! DVDs and Blu-rays: in a drive, as a file that holds all of one (.iso), or
//! copied into a folder. Here is found out which it is and what it is called;
//! mpv plays it.

use anyhow::{bail, Context, Result};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Dvd,
    Bluray,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Disc {
    pub kind: Kind,
    /// The drive, the file or the folder.
    pub path: PathBuf,
    pub name: String,
}

/// What of a disc plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Part {
    /// The longest of its videos: the film.
    #[default]
    Main,
    /// One of them, counted from 0.
    Title(u32),
    Menu,
}

impl Disc {
    /// As mpv takes it.
    pub fn url(&self, part: Part) -> String {
        let scheme = match self.kind {
            Kind::Dvd => "dvd",
            Kind::Bluray => "bd",
        };
        let what = match part {
            Part::Main => "longest".into(),
            Part::Menu => "menu".into(),
            Part::Title(n) => n.to_string(),
        };
        format!("{scheme}://{what}/{}", self.path.display())
    }

    /// What the place in it is remembered by, wherever it is played.
    pub fn id(&self, part: Part) -> Option<String> {
        let title = match part {
            Part::Main => String::new(),
            Part::Title(n) => format!("#{n}"),
            Part::Menu => return None,
        };
        Some(format!("disc:{}{title}", self.name))
    }
}

/// The drives there are, those of a laptop and at USB alike.
pub fn drives() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir("/sys/block")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("sr"))
        .map(|e| Path::new("/dev").join(e.file_name()))
        .collect();
    out.sort();
    out
}

/// A drive, or a file that holds a disc, by its name.
pub fn may_be(path: &Path) -> bool {
    path.starts_with("/dev") || crate::formats::ext(path) == "iso"
}

/// Its folder with the videos, VIDEO_TS or BDMV itself: in the file browser
/// it is what plays.
pub fn is_folder(path: &Path) -> bool {
    in_folder(path).is_some_and(|d| d.path != path)
}

/// The disc a folder holds: `path` is its folder with the videos (VIDEO_TS,
/// BDMV), or the one that is in.
pub fn in_folder(path: &Path) -> Option<Disc> {
    let kind = |name: &str| match name.to_uppercase().as_str() {
        "VIDEO_TS" => Some(Kind::Dvd),
        "BDMV" => Some(Kind::Bluray),
        _ => None,
    };
    let name = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let (kind, path) = match kind(&name(path)) {
        Some(k) if path.is_dir() => (k, path.parent()?),
        _ => {
            let k = std::fs::read_dir(path)
                .ok()?
                .flatten()
                .filter(|e| e.path().is_dir())
                .find_map(|e| kind(&e.file_name().to_string_lossy()))?;
            (k, path)
        }
    };
    Some(Disc {
        kind,
        path: path.to_path_buf(),
        name: name(path),
    })
}

/// The disc in a drive or a file. (A drive may take a while to say.)
pub fn look(path: &Path) -> Result<Disc> {
    let drive = path.starts_with("/dev");
    let mut f = File::open(path).map_err(|e| {
        // ENOMEDIUM, which has no name in the standard library.
        if e.raw_os_error() == Some(123) {
            anyhow::anyhow!("There is no disc in the drive")
        } else {
            anyhow::anyhow!("{} can't be read: {e}", path.display())
        }
    })?;
    let (kind, mut name) = kind_of(&mut f).with_context(|| {
        let what = if drive { "the disc" } else { "this file" };
        format!("There is no DVD or Blu-ray video on {what}")
    })?;
    if name.is_empty() {
        name = match (drive, kind) {
            (false, _) => path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
            (_, Kind::Dvd) => "DVD".into(),
            (_, Kind::Bluray) => "Blu-ray".into(),
        };
    }
    Ok(Disc {
        kind,
        path: path.to_path_buf(),
        name,
    })
}

/// The disc in one of the drives.
pub fn in_drives() -> Result<Disc> {
    let mut why = None;
    for d in drives() {
        match look(&d) {
            Ok(d) => return Ok(d),
            // (What the first one says is as good as any.)
            Err(e) => why = why.or(Some(e)),
        }
    }
    match why {
        Some(e) => Err(e),
        None => bail!("This computer has no disc drive"),
    }
}

const SECTOR: usize = 2048;

pub(crate) fn kind_of<F: Read + Seek>(f: &mut F) -> Result<(Kind, String)> {
    let mut sector = |n: u64, count: usize| -> Result<Vec<u8>> {
        let mut b = vec![0; count * SECTOR];
        f.seek(SeekFrom::Start(n * SECTOR as u64))?;
        f.read_exact(&mut b)?;
        Ok(b)
    };
    let u32_at = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    // As DVDs have it (ISO 9660): the name, and the first folder.
    let first = sector(16, 1)?;
    if &first[1..6] == b"CD001" && first[0] == 1 {
        let name = String::from_utf8_lossy(&first[40..72]);
        let name = name.trim_matches([' ', '\0']).to_string();
        let (at, size) = (u32_at(&first, 158), u32_at(&first, 166) as usize);
        let dir = sector(at as u64, size.div_ceil(SECTOR).clamp(1, 64))?;
        let has = |what: &str| dir.windows(what.len()).any(|w| w == what.as_bytes());
        if has("VIDEO_TS") {
            return Ok((Kind::Dvd, name));
        }
        if has("BDMV") {
            return Ok((Kind::Bluray, name));
        }
        bail!("neither");
    }
    // Blu-rays have only the newer kind (UDF). Its folders are not read here:
    // whether it is a Blu-ray video shows as it is played.
    let udf = (16..32).any(|n| sector(n, 1).is_ok_and(|s| matches!(&s[1..6], b"NSR02" | b"NSR03")));
    if !udf {
        bail!("no disc known");
    }
    let mut name = String::new();
    if let Ok(anchor) = sector(256, 1) {
        let (len, at) = (u32_at(&anchor, 16) as usize, u32_at(&anchor, 20));
        for n in 0..(len / SECTOR).min(32) as u64 {
            let Ok(d) = sector(at as u64 + n, 1) else {
                break;
            };
            // (The descriptor of the disc.)
            if d[..2] == [1, 0] {
                name = udf_text(&d[24..56]);
                break;
            }
        }
    }
    Ok((Kind::Bluray, name))
}

/// UDF's strings: how it is written, the text, and at the end its length.
fn udf_text(b: &[u8]) -> String {
    let len = (b[b.len() - 1] as usize).min(b.len() - 1);
    let text = b[..len].get(1..).unwrap_or_default();
    let text: String = match b[0] {
        16 => {
            let units: Vec<u16> = text
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
        _ => text.iter().map(|&c| c as char).collect(),
    };
    text.trim_matches([' ', '\0']).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Where in the sector, and what.
    type Bytes<'a> = (usize, &'a [u8]);

    fn image(sectors: &[(usize, &[Bytes])]) -> Cursor<Vec<u8>> {
        let mut out = vec![0; 300 * SECTOR];
        for (n, parts) in sectors {
            for (at, bytes) in *parts {
                let from = n * SECTOR + at;
                out[from..from + bytes.len()].copy_from_slice(bytes);
            }
        }
        Cursor::new(out)
    }

    #[test]
    fn tells_discs_apart() {
        let head: &[(usize, &[u8])] = &[
            (0, b"\x01CD001"),
            (40, b"THE_FILM                        "),
            (158, &20u32.to_le_bytes()),
            (166, &2048u32.to_le_bytes()),
        ];
        let mut dvd = image(&[(16, head), (20, &[(100, b"AUDIO_TS"), (200, b"VIDEO_TS")])]);
        assert_eq!(kind_of(&mut dvd).unwrap(), (Kind::Dvd, "THE_FILM".into()));
        let mut data = image(&[(16, head), (20, &[(100, b"SETUP.EXE")])]);
        assert!(kind_of(&mut data).is_err());
        let mut bd = image(&[
            (16, &[(0, b"\0BEA01")]),
            (17, &[(0, b"\0NSR03")]),
            (
                256,
                &[(16, &4096u32.to_le_bytes()), (20, &32u32.to_le_bytes())],
            ),
            (33, &[(0, &[1, 0]), (24, b"\x08A FILM"), (55, &[7])]),
        ]);
        assert_eq!(kind_of(&mut bd).unwrap(), (Kind::Bluray, "A FILM".into()));
        assert!(kind_of(&mut image(&[])).is_err());
        assert!(kind_of(&mut Cursor::new(b"short".to_vec())).is_err());
        assert_eq!(udf_text(&[16, 0, 65, 0, 66, 0, 0, 5]), "AB");
        assert_eq!(udf_text(&[0; 32]), "");
    }

    #[test]
    fn finds_them_in_folders() {
        let dir = tempfile::tempdir().unwrap();
        let film = dir.path().join("Film");
        std::fs::create_dir_all(film.join("video_ts")).unwrap();
        for p in [film.clone(), film.join("video_ts")] {
            let d = in_folder(&p).unwrap();
            assert_eq!(
                (d.kind, d.path, d.name),
                (Kind::Dvd, film.clone(), "Film".into())
            );
        }
        assert!(in_folder(dir.path()).is_none());
        assert!(is_folder(&film.join("video_ts")) && !is_folder(&film));
    }

    #[test]
    fn addresses() {
        let d = Disc {
            kind: Kind::Bluray,
            path: "/films/A film.iso".into(),
            name: "A film".into(),
        };
        assert_eq!(d.url(Part::Main), "bd://longest//films/A film.iso");
        assert_eq!(d.url(Part::Title(3)), "bd://3//films/A film.iso");
        assert_eq!(d.id(Part::Title(3)).unwrap(), "disc:A film#3");
        assert_eq!(d.id(Part::Menu), None);
        assert!(may_be(&d.path) && may_be(Path::new("/dev/sr0")));
        assert!(!may_be(Path::new("/films/a.mkv")));
    }
}
