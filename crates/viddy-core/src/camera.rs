//! Files as a 360° camera writes them, which hold the whole sphere in a way
//! of the camera's own: GoPro's Max (.360) as two videos, each half of an
//! even cube map; Insta360's (.insv) as the circles its two lenses saw, in
//! one video, in two, or in two files. Here is told which it is, and how
//! each lens of an Insta360 bends what it sees, as measured in the factory
//! and written at the end of the file.

use crate::view::Projection;
use std::fs::File;
use std::path::{Path, PathBuf};

/// How a lens bends what it sees: the unified camera model with the usual
/// distortion, in widths (and heights) of its picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lens {
    /// How far the model's sphere is off; below 0: as many pixels to every
    /// degree instead, and no distortion.
    pub xi: f64,
    pub focal: [f64; 2],
    pub center: [f64; 2],
    pub radial: [f64; 3],
    pub tangential: [f64; 2],
    /// What lies along the picture's width and height, seen from the front
    /// lens: x to the right, y down, z ahead.
    pub right: [f64; 3],
    pub down: [f64; 3],
}

impl Lens {
    /// A lens nothing is known of: it sees 200° around, as Insta360's do.
    /// `back`: the one looking the other way.
    pub const fn usual(back: bool) -> Lens {
        // (Half a picture is 100°.)
        let focal = 0.5 / (100.0 * std::f64::consts::PI / 180.0);
        Lens {
            xi: -1.0,
            focal: [focal, focal],
            center: [0.5, 0.5],
            radial: [0.0; 3],
            tangential: [0.0; 2],
            right: [if back { -1.0 } else { 1.0 }, 0.0, 0.0],
            down: [0.0, 1.0, 0.0],
        }
    }
}

/// The two circles of an Insta360's picture, side by side; the second is
/// what lies ahead.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lenses {
    pub both: [Lens; 2],
    /// The picture is only that of this one.
    pub only: Option<usize>,
}

impl Default for Lenses {
    fn default() -> Self {
        Lenses {
            both: [Lens::usual(true), Lens::usual(false)],
            only: None,
        }
    }
}

/// Two videos of a file that make one picture together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    Beside,
    Above,
}

impl Join {
    pub fn filter(self) -> &'static str {
        match self {
            Join::Beside => "hstack",
            Join::Above => "vstack",
        }
    }
}

/// How the sphere is in a file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sphere {
    pub projection: Projection,
    /// Its first two videos belong together, in this order.
    pub join: Option<Join>,
    pub swapped: bool,
    pub lenses: Lenses,
    /// The other half is in another file, which has to be added first.
    pub lacks_other: bool,
}

/// A file of such a camera, by its name.
#[derive(Debug, Clone, PartialEq)]
pub struct Camera {
    gopro: bool,
    lenses: Lenses,
    /// Of a pair of files: this one has the second lens, and the other file.
    second: bool,
    pub other: Option<PathBuf>,
}

/// What is known of a file before it plays: `url` as the player gets it, and
/// its name (or path).
pub fn look(url: &str, name: &str) -> Option<Camera> {
    let name = name.rsplit('/').next().unwrap_or(name);
    let ext = crate::formats::ext(Path::new(name));
    if !matches!(ext.as_str(), "insv" | "360" | "lrv") {
        return None;
    }
    let mut camera = Camera {
        gopro: ext == "360",
        lenses: Lenses::default(),
        second: false,
        other: None,
    };
    if camera.gopro {
        return Some(camera);
    }
    let mut from = Source::open(url);
    if !crate::formats::is_url(url) {
        if let Some((second, other)) = pair(name) {
            camera.second = second;
            let other = Path::new(url).with_file_name(other);
            if crate::files::is_file(&other) {
                // (Only the first of them tells of the lenses.)
                if second {
                    from = Source::open(&other.to_string_lossy());
                }
                camera.other = Some(other);
            }
        }
    }
    if let Some(both) = from.and_then(|f| f.lenses()) {
        camera.lenses.both = both;
    }
    Some(camera)
}

/// Whether a file is the second of a pair, which plays with the first.
pub fn second_of_pair(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    crate::formats::ext(path) == "insv"
        && pair(&name)
            .is_some_and(|(second, o)| second && crate::files::is_file(&path.with_file_name(o)))
}

/// `VID_20200101_120000_00_001.insv` and `…_10_001.insv`: whether it is the
/// second one, and the other's name.
fn pair(name: &str) -> Option<(bool, String)> {
    let parts: Vec<&str> = name.split('_').collect();
    let [.., lens, _] = parts.as_slice() else {
        return None;
    };
    let other = match *lens {
        "00" => "10",
        "10" => "00",
        _ => return None,
    };
    let at = parts.len() - 2;
    let mut new = parts.clone();
    new[at] = other;
    (parts[0].eq_ignore_ascii_case("VID")).then(|| (*lens == "10", new.join("_")))
}

impl Camera {
    /// How the sphere is in the videos the file has (width and height);
    /// None if it is none, but a usual picture.
    pub fn sphere(&self, videos: &[(u32, u32)]) -> Option<Sphere> {
        let (w, h) = *videos.first()?;
        let two = videos.get(1) == Some(&(w, h));
        let shape = w as f64 / h.max(1) as f64;
        let near = |to: f64| (shape / to - 1.0).abs() < 0.03;
        let of = |projection| Sphere {
            projection,
            join: None,
            swapped: false,
            lenses: self.lenses,
            lacks_other: false,
        };
        // (A low-resolution copy, .lrv, may be of either.)
        if two && (2.8..3.4).contains(&shape) {
            return Some(Sphere {
                join: Some(Join::Above),
                ..of(Projection::GoProMax)
            });
        }
        if self.gopro {
            return near(2.0).then(|| of(Projection::Whole));
        }
        if two && near(1.0) {
            return Some(Sphere {
                join: Some(Join::Beside),
                swapped: self.second,
                ..of(Projection::TwoFisheyes)
            });
        }
        if near(1.0) {
            let mut s = of(Projection::TwoFisheyes);
            s.lenses.only = Some(self.second as usize);
            s.lacks_other = self.other.is_some();
            return Some(s);
        }
        near(2.0).then(|| of(Projection::TwoFisheyes))
    }
}

/// The end of an Insta360 file: 72 bytes, the last 32 of them this.
const MAGIC: &[u8] = b"8db42d694ccc418790edff439fe026bf";
const FOOTER: u64 = 72;
/// The record that describes the video.
const METADATA: u8 = 1;

pub(crate) struct Source {
    from: From,
    len: u64,
}

enum From {
    File(File),
    /// On a network share.
    Share(PathBuf),
}

impl Source {
    pub(crate) fn open(url: &str) -> Option<Source> {
        let path = Path::new(url);
        if crate::files::on_share(path) {
            return Some(Source {
                len: crate::files::metadata(path).ok()?.len,
                from: From::Share(path.into()),
            });
        }
        let file = match url.strip_prefix("fdclose://") {
            // One lent by another app, by its number: it is left as it is.
            #[cfg(unix)]
            Some(n) => {
                use std::os::fd::BorrowedFd;
                let n: i32 = n.parse().ok().filter(|n| *n >= 0)?;
                let fd = unsafe { BorrowedFd::borrow_raw(n) };
                File::from(fd.try_clone_to_owned().ok()?)
            }
            _ if crate::formats::is_url(url) => return None,
            _ => File::open(url).ok()?,
        };
        let len = file.metadata().ok()?.len();
        let from = From::File(file);
        Some(Source { from, len })
    }

    fn read(&self, at: u64, len: usize) -> Option<Vec<u8>> {
        let f = match &self.from {
            From::File(f) => f,
            From::Share(p) => return crate::files::read_piece(p, at, len),
        };
        let mut b = vec![0; len];
        #[cfg(unix)]
        std::os::unix::fs::FileExt::read_exact_at(f, &mut b, at).ok()?;
        #[cfg(not(unix))]
        {
            use std::io::{Read, Seek, SeekFrom};
            let mut f = f;
            f.seek(SeekFrom::Start(at)).ok()?;
            f.read_exact(&mut b).ok()?;
        }
        Some(b)
    }

    /// What the camera wrote about its lenses.
    pub(crate) fn lenses(&self) -> Option<[Lens; 2]> {
        let footer = self.read(self.len.checked_sub(FOOTER)?, FOOTER as usize)?;
        if &footer[40..] != MAGIC {
            return None;
        }
        let extra = u32::from_le_bytes(footer[32..36].try_into().ok()?) as u64;
        let first = self.len.checked_sub(extra)?;
        // Records before it, each followed by what it is and its size.
        let mut end = self.len - FOOTER;
        for _ in 0..64 {
            let head = end.checked_sub(6).filter(|h| *h >= first)?;
            let h = self.read(head, 6)?;
            let size = u32::from_le_bytes(h[2..6].try_into().ok()?) as u64;
            let start = head.checked_sub(size).filter(|s| *s >= first)?;
            if h[1] == METADATA {
                let m = self.read(start, usize::try_from(size).ok().filter(|s| *s < 1 << 24)?)?;
                return calibration(&m);
            }
            end = start;
        }
        None
    }
}

/// A protocol buffer's fields, by number: numbers, and what has a length.
pub(crate) fn fields(mut b: &[u8]) -> Vec<(u64, u64, &[u8])> {
    fn number(b: &mut &[u8]) -> Option<u64> {
        let mut v = 0;
        for i in 0..10 {
            let (first, rest) = b.split_first()?;
            *b = rest;
            v |= ((first & 127) as u64) << (7 * i);
            if first & 128 == 0 {
                return Some(v);
            }
        }
        None
    }
    let mut out = Vec::new();
    while let Some(key) = number(&mut b) {
        let (mut v, mut bytes) = (0, &b[..0]);
        let skip = match key & 7 {
            0 => match number(&mut b) {
                Some(n) => {
                    v = n;
                    0
                }
                None => break,
            },
            1 => 8,
            5 => 4,
            2 => match number(&mut b) {
                Some(n) => n as usize,
                None => break,
            },
            _ => break,
        };
        if skip > b.len() {
            break;
        }
        if skip > 0 {
            (bytes, b) = b.split_at(skip);
        }
        out.push((key >> 3, v, bytes));
    }
    out
}

pub(crate) fn calibration(metadata: &[u8]) -> Option<[Lens; 2]> {
    let all = fields(metadata);
    let text = all.iter().find(|f| f.0 == 54)?.2;
    // The part of the sensor in the video.
    let crop = all.iter().find(|f| f.0 == 27).map_or(Vec::new(), |f| {
        fields(f.2).iter().map(|f| (f.0, f.1)).collect()
    });
    let used = |n: u64| crop.iter().find(|c| c.0 == n).map(|c| c.1 as f64);
    lenses(std::str::from_utf8(text).ok()?, used(3).zip(used(4)))
}

/// "2_" and what is known of each lens, then a version. `used`: the size of
/// the part of a lens's picture that is in the video.
pub(crate) fn lenses(text: &str, used: Option<(f64, f64)>) -> Option<[Lens; 2]> {
    const EACH: usize = 19;
    let n: Vec<f64> = text.split('_').map_while(|v| v.parse().ok()).collect();
    if n.first() != Some(&2.0) || n.len() < 1 + 2 * EACH {
        return None;
    }
    let lens = |i: usize| {
        let v = &n[1 + i * EACH..][..EACH];
        // (Measured on both lenses' pictures side by side.)
        let (width, height) = (v[16] / 2.0, v[17]);
        let (w, h) = used
            .filter(|u| u.0 > 0.0 && u.1 > 0.0 && u.0 <= width && u.1 <= height)
            .unwrap_or((width, height));
        let turn = turned([v[5], v[6], v[7]]);
        // The first looks back: half around from what lies ahead.
        let ahead = |row: [f64; 3]| match i {
            0 => [-row[0], row[1], -row[2]],
            _ => row,
        };
        let l = Lens {
            xi: v[0],
            focal: [v[1] / w, v[2] / h],
            center: [
                0.5 + (v[3] - (i as f64 + 0.5) * width) / w,
                0.5 + (v[4] - 0.5 * height) / h,
            ],
            radial: [v[11], v[12], v[13]],
            tangential: [v[14], v[15]],
            right: ahead(turn[0]),
            down: ahead(turn[1]),
        };
        // (Else it is something other than thought.)
        let fine = (0.0..5.0).contains(&l.xi)
            && l.focal.iter().all(|f| (0.1..5.0).contains(f))
            && l.center.iter().all(|c| (0.3..0.7).contains(c))
            && v.iter().all(|v| v.is_finite());
        fine.then_some(l)
    };
    Some([lens(0)?, lens(1)?])
}

/// The rows of the matrix that turns what the camera sees to how a lens is
/// built in: degrees sideways, up, and around its axis, where 90 is upright.
fn turned([yaw, pitch, roll]: [f64; 3]) -> [[f64; 3]; 3] {
    let (sy, cy) = yaw.to_radians().sin_cos();
    let (sx, cx) = pitch.to_radians().sin_cos();
    let (sz, cz) = (roll - 90.0).to_radians().sin_cos();
    let times = |a: [[f64; 3]; 3], b: [[f64; 3]; 3]| {
        let cell = |r: usize, c: usize| (0..3).map(|k| a[r][k] * b[k][c]).sum();
        [0, 1, 2].map(|r| [0, 1, 2].map(|c| cell(r, c)))
    };
    let x = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
    let y = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let z = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
    times(times(z, y), x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As an X4 Air says it.
    const X4: &str = "2_2.31494_7087.49_7090.35_3837.88_3854.42_-0.103_-0.07_90.534_0_0_0_0.1_0.2_-0.3_0.0001_0.0002_15360_7680_131\
        _2.31_7080_7081_11550.7_3870.18_0.039_-0.193_89.076_0_0_0_0.1_0.2_-0.3_0.0001_0.0002_15360_7680_131_199680";

    fn field(n: u8, kind: u8, body: &[u8]) -> Vec<u8> {
        let key = (n as u32) << 3 | kind as u32;
        let mut out = vec![key as u8 | 128, (key >> 7) as u8];
        if kind == 2 {
            out.extend([body.len() as u8 | 128, (body.len() >> 7) as u8]);
        }
        out.extend(body);
        out
    }

    /// A file's end, as the camera writes it.
    fn insv() -> Vec<u8> {
        let mut crop = Vec::new();
        for (n, v) in [(1, 7680u32), (2, 7680), (3, 7424), (4, 7424)] {
            crop.extend(field(n, 0, &[v as u8 | 128, (v >> 7) as u8]));
        }
        let mut meta = field(2, 2, b"Insta360 X4 Air");
        meta.extend(field(27, 2, &crop));
        meta.extend(field(54, 2, X4.as_bytes()));
        let mut out = b"the video".to_vec();
        let start = out.len();
        for (id, body) in [(3u8, vec![9; 50]), (METADATA, meta), (0, vec![0; 20])] {
            out.extend(&body);
            out.extend([1, id]);
            out.extend((body.len() as u32).to_le_bytes());
        }
        out.extend([0; 32]);
        let size = (out.len() - start + 40) as u32;
        out.extend(size.to_le_bytes());
        out.extend(3u32.to_le_bytes());
        out.extend(MAGIC);
        out
    }

    #[test]
    fn reads_the_lenses() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("VID_20250101_120000_00_001.insv");
        std::fs::write(&f, insv()).unwrap();
        let url = f.to_string_lossy();
        let c = look(&url, &url).unwrap();
        let [back, front] = c.lenses.both;
        assert!((back.focal[0] - 7087.49 / 7424.0).abs() < 1e-9);
        assert!((front.center[0] - 0.5 - 30.7 / 7424.0).abs() < 1e-9);
        // Upright, one looking ahead and one back.
        assert!(front.right[0] > 0.99 && front.down[1] > 0.99);
        assert!(back.right[0] < -0.99 && back.down[1] > 0.99);
        // Broken in any way, a usual lens it is.
        for cut in [0, 5, 60, 72, 100, 300] {
            let all = insv();
            std::fs::write(&f, &all[..all.len() - cut.min(all.len())]).unwrap();
            let c = look(&url, &url).unwrap();
            assert_eq!(c.lenses == Lenses::default(), cut > 0, "{cut}");
        }
        assert!(
            lenses("2_1_2", None).is_none() && lenses(&X4.replace("7087", "7"), None).is_none()
        );
        assert!(calibration(&[255; 40]).is_none());
    }

    #[test]
    fn tells_how_the_sphere_is_in_it() {
        let of = |name: &str, videos: &[(u32, u32)]| {
            let s = look(&format!("/nowhere/{name}"), name)?.sphere(videos)?;
            Some((s.projection, s.join, s.lenses.only))
        };
        use Projection::*;
        let max = Some((GoProMax, Some(Join::Above), None));
        assert_eq!(of("GS01.360", &[(4096, 1344), (4096, 1344)]), max);
        assert_eq!(of("GS01.360", &[(5888, 1920), (5888, 1920)]), max);
        assert_eq!(
            of("VID_a_00_1.INSV", &[(3840, 3840), (3840, 3840)]),
            Some((TwoFisheyes, Some(Join::Beside), None))
        );
        assert_eq!(
            of("LRV_a_11_1.lrv", &[(1440, 720)]),
            Some((TwoFisheyes, None, None))
        );
        assert_eq!(
            of("VID_a_10_1.insv", &[(2880, 2880)]),
            Some((TwoFisheyes, None, Some(1)))
        );
        // Not all that such a camera films is a sphere.
        assert_eq!(of("PRO_VID_a.insv", &[(3840, 2160)]), None);
        assert_eq!(of("GX01.lrv", &[(1280, 720)]), None);
        assert_eq!(of("a.mp4", &[(3840, 3840), (3840, 3840)]), None);
    }

    #[test]
    fn finds_the_other_file() {
        let dir = tempfile::tempdir().unwrap();
        let names = ["VID_1_2_00_003.insv", "VID_1_2_10_003.insv"];
        for n in names {
            std::fs::write(dir.path().join(n), insv()).unwrap();
        }
        for (i, n) in names.iter().enumerate() {
            let f = dir.path().join(n);
            let c = look(&f.to_string_lossy(), &f.to_string_lossy()).unwrap();
            assert_eq!(c.other, Some(dir.path().join(names[1 - i])));
            assert_eq!(second_of_pair(&f), i == 1);
            assert!(c.sphere(&[(2880, 2880)]).unwrap().lacks_other);
            let s = c.sphere(&[(2880, 2880); 2]).unwrap();
            assert_eq!((s.swapped, s.lenses.only), (i == 1, None));
        }
        assert_eq!(pair("LRV_1_2_11_003.insv"), None);
    }
}
