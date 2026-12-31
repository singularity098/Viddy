//! What of the picture is in view: zoomed into and moved about, or, for a 3D
//! or VR video on a flat screen, one eye's picture bent back into what the
//! camera saw, to look around in. A shader (`shaders/view.glsl`) draws it;
//! here is where one looks, and what a video's name says of its kind.

use crate::camera::Lenses;
use std::f64::consts::PI;

/// Where the two eyes' pictures are in the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    /// The same for both eyes.
    Mono,
    #[default]
    SideBySide,
    OverUnder,
}

impl Layout {
    pub const ALL: [Layout; 3] = [Layout::Mono, Layout::SideBySide, Layout::OverUnder];
    pub fn label(self) -> &'static str {
        match self {
            Layout::Mono => "One picture (2D)",
            Layout::SideBySide => "Side by side",
            Layout::OverUnder => "One above the other",
        }
    }
}

/// How the world is laid out in one eye's picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Projection {
    /// A window, as in the cinema.
    Flat,
    /// Half the world, or all of it, as on a map.
    #[default]
    Half,
    Whole,
    /// Circles, as the lens saw it.
    Fisheye180,
    Fisheye190,
    Fisheye200,
    Fisheye220,
    /// Six faces of a cube, three by two.
    Cube,
    /// YouTube's: the same with even angles.
    EvenCube,
    /// The same as a GoPro Max writes it.
    GoProMax,
    /// The circles of an Insta360's two lenses, beside each other.
    TwoFisheyes,
}

impl Projection {
    pub const ALL: [Projection; 11] = [
        Projection::Flat,
        Projection::Half,
        Projection::Whole,
        Projection::Fisheye180,
        Projection::Fisheye190,
        Projection::Fisheye200,
        Projection::Fisheye220,
        Projection::Cube,
        Projection::EvenCube,
        Projection::GoProMax,
        Projection::TwoFisheyes,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Projection::Flat => "3D film (flat)",
            Projection::Half => "VR 180°",
            Projection::Whole => "VR 360°",
            Projection::Fisheye180 => "Fisheye 180°",
            Projection::Fisheye190 => "Fisheye 190° (RF52)",
            Projection::Fisheye200 => "Fisheye 200° (MKX200)",
            Projection::Fisheye220 => "Fisheye 220° (MKX220, VRCA220)",
            Projection::Cube => "Cube map 360° (3×2)",
            Projection::EvenCube => "YouTube's cube map 360° (EAC)",
            Projection::GoProMax => "GoPro Max 360° (.360)",
            Projection::TwoFisheyes => "Insta360 360° (.insv)",
        }
    }
    /// As the shader calls it, and how far around it reaches (degrees).
    fn shader(self) -> (u32, f64) {
        match self {
            Projection::Flat => (0, 0.0),
            Projection::Half => (1, 180.0),
            Projection::Whole => (1, 360.0),
            Projection::Fisheye180 => (2, 180.0),
            Projection::Fisheye190 => (2, 190.0),
            Projection::Fisheye200 => (2, 200.0),
            Projection::Fisheye220 => (2, 220.0),
            Projection::Cube => (3, 360.0),
            Projection::EvenCube => (4, 360.0),
            Projection::TwoFisheyes => (5, 360.0),
            Projection::GoProMax => (6, 360.0),
        }
    }
}

/// A 3D video, and how it is watched.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThreeD {
    /// Watched as such; else the frame is shown as it is.
    pub on: bool,
    pub layout: Layout,
    pub projection: Projection,
    /// The picture on the right (or below) is shown, not the other.
    pub second: bool,
    /// Each eye's picture is squeezed to half its width (or height), so that
    /// both fit into a usual frame. (Of a flat one: VR ones are bent anyway.)
    pub squeezed: bool,
}

impl ThreeD {
    /// What to call the two eyes' pictures.
    pub fn pictures(&self) -> [&'static str; 2] {
        match self.layout {
            Layout::OverUnder => ["Upper", "Lower"],
            _ => ["Left", "Right"],
        }
    }
}

impl Default for ThreeD {
    fn default() -> Self {
        ThreeD {
            on: false,
            layout: Layout::SideBySide,
            projection: Projection::Half,
            second: false,
            squeezed: false,
        }
    }
}

const ZOOM_MOST: f64 = 64.0;
/// The angle seen along the window's longer side, in degrees.
pub const ANGLE: f64 = 90.0;
const ANGLE_LEAST: f64 = 5.0;
const ANGLE_MOST: f64 = 140.0;

/// The picture's shape as shown, and what is cut off its sides (0..1 each:
/// left, right, top, bottom).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shape {
    pub aspect: f64,
    pub crop: [f64; 4],
}

/// Where one looks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// 1: the whole picture.
    pub zoom: f64,
    /// How far the picture is moved, in its own (zoomed) widths and heights.
    pub pan: (f64, f64),
    /// How much of the bars beside the picture it fills, 0 (none) to 1, when
    /// its edges are cut off instead.
    pub fill: f64,
    pub three_d: ThreeD,
    /// Those of an Insta360's file.
    pub lenses: Lenses,
    /// Right and up, in radians.
    pub yaw: f64,
    pub pitch: f64,
    /// The angle seen, in degrees.
    pub angle: f64,
}

impl Default for View {
    fn default() -> Self {
        View {
            zoom: 1.0,
            pan: (0.0, 0.0),
            fill: 0.0,
            three_d: ThreeD::default(),
            lenses: Lenses::default(),
            yaw: 0.0,
            pitch: 0.0,
            angle: ANGLE,
        }
    }
}

impl View {
    /// Inside a VR video, looking around.
    pub fn inside(&self) -> bool {
        self.three_d.on && self.three_d.projection != Projection::Flat
    }

    /// Not simply the whole frame. (To `fill` the window mpv does itself.)
    pub fn changed(&self) -> bool {
        self.three_d.on || self.zoom > 1.0
    }

    /// Dragging does something.
    pub fn movable(&self) -> bool {
        self.inside() || self.zoom > 1.0
    }

    /// All of the picture again, or straight ahead.
    pub fn reset(&mut self) {
        *self = View {
            three_d: self.three_d,
            lenses: self.lenses,
            ..View::default()
        };
    }

    /// One eye's part of the frame: x, y, width, height, 0..1.
    fn eye(&self) -> [f64; 4] {
        let t = self.three_d;
        let second = if t.second { 0.5 } else { 0.0 };
        match t.layout {
            Layout::SideBySide if t.on => [second, 0.0, 0.5, 1.0],
            Layout::OverUnder if t.on => [0.0, second, 1.0, 0.5],
            _ => [0.0, 0.0, 1.0, 1.0],
        }
    }

    /// The flat picture shown: its part of the frame, and its shape.
    fn picture(&self, s: &Shape) -> ([f64; 4], f64) {
        let t = self.three_d;
        let [x, y, w, h] = self.eye();
        let whole = if s.aspect > 0.0 { s.aspect } else { 16.0 / 9.0 };
        let aspect = match t.layout {
            _ if !t.on || t.squeezed => whole,
            Layout::Mono => whole,
            Layout::SideBySide => whole / 2.0,
            Layout::OverUnder => whole * 2.0,
        };
        let [l, r, u, d] = s.crop;
        let (kw, kh) = ((1.0 - l - r).max(0.01), (1.0 - u - d).max(0.01));
        ([x + l * w, y + u * h, w * kw, h * kh], aspect * kw / kh)
    }

    /// The shape of what is seen; inside a VR video that of a usual screen.
    pub fn aspect(&self, s: &Shape) -> f64 {
        if self.inside() {
            16.0 / 9.0
        } else {
            self.picture(s).1
        }
    }

    /// How large the picture is in a window (`w`×`h` of anything).
    fn size(&self, s: &Shape, w: f64, h: f64) -> (f64, f64) {
        let aspect = self.picture(s).1;
        let (least, most) = (w.min(h * aspect), w.max(h * aspect));
        let fit = least + (most - least) * self.fill;
        (fit * self.zoom, fit / aspect * self.zoom)
    }

    /// The picture never leaves the window's edge for its middle.
    fn hold(&mut self, s: &Shape, w: f64, h: f64) {
        let (pw, ph) = self.size(s, w, h);
        let hold = |pan: f64, size: f64, room: f64| {
            let most = ((size - room) / 2.0 / size).max(0.0);
            pan.clamp(-most, most)
        };
        self.pan = (hold(self.pan.0, pw, w), hold(self.pan.1, ph, h));
        // (Only filling the window, it stays in the middle.)
        if self.zoom <= 1.0 {
            self.pan = (0.0, 0.0);
        }
    }

    /// The picture follows a finger (or the mouse) by `dx`, `dy` in a window
    /// of `w`×`h`.
    pub fn drag(&mut self, dx: f64, dy: f64, s: &Shape, w: f64, h: f64) {
        if w <= 0.0 || h <= 0.0 || !dx.is_finite() || !dy.is_finite() {
            return;
        }
        if self.inside() {
            // (As far as things in the middle move with the finger.)
            let by = 2.0 * (self.angle.to_radians() / 2.0).tan() / w.max(h);
            self.look(-dx * by, dy * by);
        } else {
            let (pw, ph) = self.size(s, w, h);
            self.pan.0 += dx / pw;
            self.pan.1 += dy / ph;
            self.hold(s, w, h);
        }
    }

    /// Turns the head: right and up.
    pub fn look(&mut self, right: f64, up: f64) {
        self.pitch = (self.pitch + up).clamp(-PI / 2.0, PI / 2.0);
        self.yaw += right;
        let two = self.three_d.projection == Projection::TwoFisheyes;
        let around = match self.lenses.only {
            Some(_) if two => 200.0,
            _ => self.three_d.projection.shader().1,
        };
        if around >= 360.0 {
            self.yaw = (self.yaw + PI).rem_euclid(2.0 * PI) - PI;
        } else {
            // (Behind one there is nothing.)
            let most = around.to_radians() / 2.0;
            self.yaw = self.yaw.clamp(-most, most);
        }
    }

    /// Nearer by `by` (below 1: further away). What is at `x`, `y` of the
    /// window (from its middle) stays there; inside a VR video the middle.
    pub fn nearer(&mut self, by: f64, x: f64, y: f64, s: &Shape, w: f64, h: f64) {
        if !by.is_finite() || by <= 0.0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        if self.inside() {
            let half = (self.angle.to_radians() / 2.0).tan() / by;
            self.angle = (2.0 * half.atan().to_degrees()).clamp(ANGLE_LEAST, ANGLE_MOST);
            return;
        }
        let (pw, ph) = self.size(s, w, h);
        let at = (x / pw - self.pan.0, y / ph - self.pan.1);
        self.zoom = (self.zoom * by).clamp(1.0, ZOOM_MOST);
        // (So that pinching back ends at the whole picture. Only back: a slow
        // pinch comes nearer by less than this at a time.)
        if by < 1.0 && self.zoom < 1.005 {
            self.zoom = 1.0;
        }
        let (pw, ph) = self.size(s, w, h);
        self.pan = (x / pw - at.0, y / ph - at.1);
        self.hold(s, w, h);
    }

    /// "2.5×", or the angle seen.
    pub fn label(&self) -> String {
        if self.inside() {
            format!("{:.0}°", self.angle)
        } else if self.zoom >= 10.0 {
            format!("{:.0}×", self.zoom)
        } else {
            format!("{:.1}×", self.zoom)
        }
    }

    /// For the shader, as mpv's `glsl-shader-opts`.
    pub fn shader_options(&self, s: &Shape) -> String {
        let (kind, around) = if self.three_d.on {
            self.three_d.projection.shader()
        } else {
            (0, 0.0)
        };
        let ([x, y, w, h], aspect) = if kind == 0 {
            self.picture(s)
        } else {
            (self.eye(), 1.0)
        };
        let values = [
            ("x", x),
            ("y", y),
            ("w", w),
            ("h", h),
            // (A flat picture has no angle: how much it fills goes there.)
            (
                "angle",
                if kind == 0 {
                    self.fill
                } else {
                    around.to_radians()
                },
            ),
            ("yaw", self.yaw),
            ("pitch", self.pitch),
            ("reach", (self.angle.to_radians() / 2.0).tan()),
            ("aspect", aspect),
            ("zoom", self.zoom),
            ("pan_x", self.pan.0),
            ("pan_y", self.pan.1),
        ];
        let mut out = format!("view_kind={kind}");
        for (name, v) in values {
            out += &format!(",view_{name}={v:.7}");
        }
        if kind == 6 {
            out += &format!(",view_twice={:.7}", twice(s.aspect * h / w));
        }
        out
    }

    /// The shader, with what the lenses of this file are like. (mpv takes
    /// only so many values while it runs; these stay the same.)
    pub fn shader(&self) -> String {
        let only = self.lenses.only.map_or(0, |i| i + 1);
        let mut out = format!("const int ONLY = {only};\n");
        let list = |v: &[f64]| {
            let v: Vec<String> = v.iter().map(|v| format!("{v:.8}")).collect();
            format!("vec{}({})", v.len(), v.join(", "))
        };
        // (Seen alone, the one that looks back is what lies ahead.)
        let flip = if only == 1 { -1.0 } else { 1.0 };
        let ahead = |v: [f64; 3]| list(&[v[0] * flip, v[1], v[2] * flip]);
        for (i, l) in self.lenses.both.iter().enumerate() {
            out += &format!("const float XI_{i} = {:.8};\n", l.xi);
            for (name, kind, v) in [
                ("FOCAL", 2, list(&l.focal)),
                ("MIDDLE", 2, list(&l.center)),
                ("RADIAL", 3, list(&l.radial)),
                ("TANGENTIAL", 2, list(&l.tangential)),
                ("RIGHT", 3, ahead(l.right)),
                ("DOWN", 3, ahead(l.down)),
            ] {
                out += &format!("const vec{kind} {name}_{i} = {v};\n");
            }
        }
        let (before, rest) = SHADER.split_once("// LENSES\n").unwrap();
        let (_, after) = rest.split_once("// END\n").unwrap();
        format!("{before}{out}{after}")
    }
}

/// The side faces of a GoPro Max's picture have a strip in their middle
/// twice, where two pieces were put together: how wide it is, in heights of
/// a face. `aspect` is that of both of its videos, one above the other.
fn twice(aspect: f64) -> f64 {
    // (Each is so much wider than high: two sides, and a square between.)
    let wide = aspect * 2.0;
    // At 4096×1344 the sides are squeezed besides.
    if (wide - 4096.0 / 1344.0).abs() < 0.005 {
        64.0 / 1344.0
    } else {
        ((wide - 1.0) / 2.0 - 1.0).clamp(0.0, 0.2)
    }
}

const SHADER: &str = include_str!("../shaders/view.glsl");

/// What kind of 3D a video is, by its name, its frame's shape and what the
/// file says (Matroska's stereo mode, as mpv calls it: "sbs2l"); and whether
/// that is more than a guess.
pub fn guess(name: &str, aspect: f64, stereo: &str) -> (ThreeD, bool) {
    let name = name.to_uppercase();
    let words: Vec<&str> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |list: &[&str]| words.iter().any(|w| list.contains(w));
    // ("180LR" and "LR180" are said in one word as well.)
    let has_part = |list: &[&str]| {
        words.iter().any(|w| {
            let rest = ["180X180", "360X180", "180", "360"]
                .iter()
                .find_map(|n| w.strip_prefix(n).or(w.strip_suffix(n)))
                .unwrap_or(w);
            list.contains(&rest)
        })
    };
    let angle = |n: &str| {
        words.iter().any(|w| {
            w.strip_prefix(n)
                .or(w.strip_suffix(n))
                .is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_digit()) && r != "P")
        })
    };

    let beside = has_part(&[
        "SBS", "HSBS", "FSBS", "SBSH", "SBSF", "LR", "RL", "LRF", "3DH",
    ]) || name.contains("SIDE BY SIDE")
        || name.contains("SIDE-BY-SIDE");
    let above = has_part(&[
        "OU",
        "HOU",
        "FOU",
        "TB",
        "BT",
        "TAB",
        "HTAB",
        "FTAB",
        "OVERUNDER",
        "3DV",
    ]) || name.contains("OVER UNDER")
        || name.contains("OVER-UNDER")
        || name.contains("TOP-BOTTOM");
    let vr = has(&["VR"]) || has_part(&["VR"]);

    let projection = if has(&["MKX220", "VRCA220", "FISHEYE220", "F220"]) {
        Some(Projection::Fisheye220)
    } else if has(&["MKX200", "FISHEYE200", "F200"]) {
        Some(Projection::Fisheye200)
    } else if has(&["RF52", "FISHEYE190", "F190"]) {
        Some(Projection::Fisheye190)
    } else if has(&["FISHEYE", "FISHEYE180", "F180"]) {
        Some(Projection::Fisheye180)
    } else if has(&["EAC", "EAC360"]) {
        Some(Projection::EvenCube)
    } else if has(&["CUBEMAP", "C3X2"]) {
        Some(Projection::Cube)
    // (A bare number may be anything in a name: only where the rest agrees.)
    } else if angle("360") && (vr || beside || above || near(aspect, 2.0) || near(aspect, 1.0)) {
        Some(Projection::Whole)
    } else if (angle("180") && (vr || beside || above || near(aspect, 2.0))) || vr {
        Some(Projection::Half)
    } else {
        None
    };
    let told = match stereo {
        s if s.starts_with("sbs") => Some((Layout::SideBySide, s.ends_with('r'))),
        s if s.starts_with("ab") => Some((Layout::OverUnder, s.ends_with('r'))),
        _ => None,
    };
    // One of the two is more likely by the frame's shape.
    let shaped = |mono: f64| {
        if aspect > mono * 1.5 {
            Layout::SideBySide
        } else if aspect > 0.0 && aspect < mono * 0.75 {
            Layout::OverUnder
        } else {
            Layout::Mono
        }
    };
    let layout = match told {
        Some((l, _)) => l,
        None if beside => Layout::SideBySide,
        None if above => Layout::OverUnder,
        None => match projection {
            Some(Projection::Whole) => shaped(2.0),
            Some(Projection::Cube | Projection::EvenCube) => shaped(1.5),
            Some(_) => shaped(1.0),
            // Nothing is known: VR's usual shapes, else a film's.
            None if near(aspect, 1.0) || (aspect > 0.0 && aspect < 0.95) => Layout::OverUnder,
            None => Layout::SideBySide,
        },
    };
    let sure = projection.is_some() || beside || above || told.is_some();
    let projection = projection.unwrap_or(match layout {
        Layout::SideBySide if near(aspect, 2.0) => Projection::Half,
        Layout::OverUnder if near(aspect, 1.0) => Projection::Whole,
        _ => Projection::Flat,
    });
    // Left as it is, a film's half would be too narrow or too flat.
    let squeezed = match layout {
        Layout::Mono => false,
        Layout::SideBySide => aspect < 3.0,
        Layout::OverUnder => aspect > 1.4,
    };
    let t = ThreeD {
        on: false,
        layout,
        projection,
        // (Of a file that has the right eye first, still the left.)
        second: told.is_some_and(|(_, right_first)| right_first),
        squeezed,
    };
    (t, sure)
}

fn near(aspect: f64, to: f64) -> bool {
    (aspect / to - 1.0).abs() < 0.03
}

#[cfg(test)]
mod tests {
    use super::*;

    const HD: Shape = Shape {
        aspect: 16.0 / 9.0,
        crop: [0.0; 4],
    };

    #[test]
    fn fills_the_window() {
        let mut v = View {
            fill: 1.0,
            ..View::default()
        };
        assert!(!v.changed() && !v.movable());
        // A window twice as wide as high: the top and bottom are cut off.
        let (w, h) = v.size(&HD, 2000.0, 1000.0);
        assert!((w - 2000.0).abs() < 0.1 && (h - 1125.0).abs() < 0.1);
        v.fill = 0.5;
        assert!((v.size(&HD, 2000.0, 1000.0).1 - 1062.5).abs() < 0.1);
        // Come nearer to and gone back from, it is in the middle again.
        v.nearer(2.0, 500.0, 300.0, &HD, 2000.0, 1000.0);
        assert!(v.pan != (0.0, 0.0) && v.shader_options(&HD).contains("view_angle=0.5"));
        v.nearer(0.1, 0.0, 0.0, &HD, 2000.0, 1000.0);
        assert_eq!((v.zoom, v.pan), (1.0, (0.0, 0.0)));
        v.reset();
        assert_eq!(v, View::default());
    }

    #[test]
    fn names_tell() {
        use Layout::*;
        use Projection::*;
        let got = |n: &str, aspect: f64| {
            let (t, sure) = guess(n, aspect, "");
            (t.projection, t.layout, t.squeezed, sure)
        };
        for (name, aspect, projection, layout) in [
            ("Dive_180_LR.mp4", 2.0, Half, SideBySide),
            ("Dive_180x180_3dh_LR.mp4", 2.0, Half, SideBySide),
            ("Dive LR_180", 2.0, Half, SideBySide),
            ("Dive_180LR", 2.0, Half, SideBySide),
            ("Dive_VR180", 2.0, Half, SideBySide),
            ("Dive_360_TB.mp4", 1.0, Whole, OverUnder),
            ("Dive_360.mp4", 2.0, Whole, Mono),
            ("Dive 360° VR", 2.0, Whole, Mono),
            ("Dive_360_SBS", 4.0, Whole, SideBySide),
            ("Dive_MKX200", 2.0, Fisheye200, SideBySide),
            ("Dive_FISHEYE190_alpha", 2.0, Fisheye190, SideBySide),
            ("Dive_LR_RF52", 2.0, Fisheye190, SideBySide),
            ("Dive_VRCA220_SBS", 2.0, Fisheye220, SideBySide),
            ("Dive_EAC", 1.5, EvenCube, Mono),
            ("Dive_EAC_TB", 0.75, EvenCube, OverUnder),
        ] {
            assert_eq!(
                got(name, aspect),
                (projection, layout, got(name, aspect).2, true),
                "{name}"
            );
        }
        assert_eq!(
            got("Film.3D.HSBS.1080p", 1.78),
            (Flat, SideBySide, true, true)
        );
        assert_eq!(got("Film.H-SBS", 1.78), (Flat, SideBySide, true, true));
        assert_eq!(got("Film.3D.SBS", 3.56), (Flat, SideBySide, false, true));
        assert_eq!(got("Film (2010) HOU", 1.78), (Flat, OverUnder, true, true));
        assert_eq!(got("Film.OU", 0.89), (Flat, OverUnder, false, true));
        // Only the shape, or nothing, tells.
        assert_eq!(got("IMG_0001", 2.0), (Half, SideBySide, true, false));
        assert_eq!(got("IMG_0001", 1.0), (Whole, OverUnder, false, false));
        for plain in ["Film.360p", "Room 180 (2011)", "Tube 1080p", "360", "Blr"] {
            assert!(!got(plain, 1.78).3, "{plain}");
        }
        let (t, sure) = guess("Film", 1.78, "ab2r");
        assert!(sure && t.second && t.layout == OverUnder);
    }

    #[test]
    fn zooms_where_one_points() {
        let mut v = View::default();
        let (w, h) = (1600.0, 900.0);
        // The point 400 right of the middle stays there.
        v.nearer(4.0, 400.0, 0.0, &HD, w, h);
        assert_eq!(v.zoom, 4.0);
        assert!((0.25 * 6400.0 + v.pan.0 * 6400.0 - 400.0).abs() < 1e-6);
        v.drag(-1e9, 10.0, &HD, w, h);
        assert!((v.pan.0 + 0.375).abs() < 1e-9 && (v.pan.1 - 10.0 / 3600.0).abs() < 1e-9);
        v.nearer(1000.0, 0.0, 0.0, &HD, w, h);
        assert_eq!(v.zoom, 64.0);
        v.nearer(1e-6, 100.0, 100.0, &HD, w, h);
        assert_eq!(v, View::default());
        // However slowly one goes nearer, it gets there.
        for _ in 0..500 {
            v.nearer(1.002, 0.0, 0.0, &HD, w, h);
        }
        assert!(v.zoom > 2.0);
        v.reset();
        // Where there are bars, it stays in the middle until it fills them.
        v.nearer(1.5, 0.0, 300.0, &HD, 900.0, 1600.0);
        assert_eq!(v.pan.1, 0.0);
        assert!(v.changed() && v.movable());
    }

    #[test]
    fn looks_around() {
        let mut v = View::default();
        v.three_d.on = true;
        assert!(v.inside());
        // Dragged to the left, one looks to the right.
        v.drag(-160.0, 0.0, &HD, 1600.0, 900.0);
        assert!((v.yaw - 0.2).abs() < 1e-9);
        v.look(9.0, 9.0);
        assert!((v.yaw - PI / 2.0).abs() < 1e-9 && (v.pitch - PI / 2.0).abs() < 1e-9);
        v.three_d.projection = Projection::Whole;
        v.look(PI, 0.0);
        assert!((v.yaw + PI / 2.0).abs() < 1e-9);
        v.nearer(2.0, 5.0, 5.0, &HD, 1600.0, 900.0);
        assert!((v.angle - 53.13).abs() < 0.01 && v.zoom == 1.0);
        v.nearer(1e-3, 0.0, 0.0, &HD, 1600.0, 900.0);
        assert_eq!(v.angle, ANGLE_MOST);
        v.reset();
        assert!(v.inside() && v.angle == ANGLE);
    }

    #[test]
    fn one_eye_of_a_film() {
        let mut v = View {
            three_d: ThreeD {
                on: true,
                projection: Projection::Flat,
                squeezed: true,
                second: true,
                ..ThreeD::default()
            },
            ..View::default()
        };
        let (part, aspect) = v.picture(&HD);
        assert_eq!((part, aspect), ([0.5, 0.0, 0.5, 1.0], HD.aspect));
        v.three_d.squeezed = false;
        assert_eq!(v.picture(&HD).1, HD.aspect / 2.0);
        // What is cut off is cut off each eye.
        let cut = Shape {
            crop: [0.1, 0.1, 0.0, 0.5],
            ..HD
        };
        v.three_d.layout = Layout::OverUnder;
        let (part, aspect) = v.picture(&cut);
        assert_eq!(part, [0.1, 0.5, 0.8, 0.25]);
        assert!((aspect - HD.aspect * 2.0 * 1.6).abs() < 1e-9);
        assert!(v.shader_options(&cut).starts_with("view_kind=0,view_x=0.1"));
    }

    /// Every value given is one the shader has.
    #[test]
    fn the_shader_takes_the_options() {
        for p in Projection::ALL {
            let mut v = View::default();
            v.three_d.on = true;
            v.three_d.projection = p;
            for o in v.shader_options(&HD).split(',') {
                let name = o.split('=').next().unwrap();
                assert!(SHADER.contains(&format!("//!PARAM {name}\n")), "{name}");
            }
            let most = format!(
                "//!MAXIMUM {}\n",
                Projection::ALL.map(|p| p.shader().0).iter().max().unwrap()
            );
            assert!(SHADER.contains(&most));
        }
        // (mpv takes no more of them.)
        assert!(SHADER.matches("//!PARAM ").count() <= 16);
    }

    #[test]
    fn what_a_gopro_has_twice() {
        for (w, h, strip) in [
            (4096.0, 1344.0, 64.0),
            (2272.0, 736.0, 32.0),
            (5888.0, 1920.0, 64.0),
        ] {
            assert!((twice(w / h / 2.0) * h - strip).abs() < 1e-6, "{w}");
        }
    }

    #[test]
    fn half_a_sphere_ends() {
        let mut v = View::default();
        v.three_d.on = true;
        v.three_d.projection = Projection::TwoFisheyes;
        v.look(3.0, 0.0);
        assert!((v.yaw - 3.0).abs() < 1e-9);
        v.lenses.only = Some(0);
        v.reset();
        v.look(3.0, 0.0);
        assert!((v.yaw.to_degrees() - 100.0).abs() < 1e-9);
        let code = v.shader();
        assert!(code.contains("const int ONLY = 1;"));
        assert!(code.contains("const vec3 RIGHT_0 = vec3(1.00000000, 0.00000000, -0.00000000);"));
        // As it is written in the file, but for that.
        let words = |s: &str| {
            let names = s.lines().filter(|l| l.starts_with("const "));
            names
                .map(|l| l.split(' ').take(3).collect())
                .collect::<Vec<String>>()
        };
        assert_eq!(words(&code), words(SHADER));
    }
}
