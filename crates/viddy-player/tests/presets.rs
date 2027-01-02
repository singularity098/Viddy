//! A RetroArch preset over a playing video, drawn off screen with OpenGL ES as
//! on a phone. Skipped where there is no libmpv, ffmpeg or EGL.

#![cfg(unix)]

use std::path::Path;
use std::time::{Duration, Instant};
use viddy_core::enhance::Caps;
use viddy_core::export::Source;
use viddy_player::{Event, Options, Player};

/// The left quarter shows the preset's own picture, the next how far down the
/// shader thinks it is, and the right half the video.
const SHADER: &str = r#"#version 450
layout(push_constant) uniform Push { float unused; } params;
layout(std140, set = 0, binding = 0) uniform UBO { mat4 MVP; } global;

#pragma stage vertex
layout(location = 0) in vec4 Position;
layout(location = 1) in vec2 TexCoord;
layout(location = 0) out vec2 vTexCoord;
void main() {
    gl_Position = global.MVP * Position;
    vTexCoord = TexCoord;
}

#pragma stage fragment
layout(location = 0) in vec2 vTexCoord;
layout(location = 0) out vec4 FragColor;
layout(set = 0, binding = 2) uniform sampler2D Source;
layout(set = 0, binding = 3) uniform sampler2D MARK;
void main() {
    if (vTexCoord.x < 0.25) FragColor = texture(MARK, vTexCoord);
    else if (vTexCoord.x < 0.5) FragColor = vec4(vec3(vTexCoord.y), 1.0);
    else FragColor = texture(Source, vTexCoord);
}
"#;

/// A video of 4:3, red above and blue below.
fn make(dir: &Path) -> Option<std::path::PathBuf> {
    let f = dir.join("halves.mkv");
    let ok = viddy_core::tools::get()
        .ffmpeg?
        .command()
        .args(["-v", "error", "-f", "lavfi"])
        .args(["-i", "color=red:s=320x240:r=25:d=2", "-vf"])
        .arg("drawbox=y=120:h=120:color=blue:t=fill")
        .args(["-c:v", "libx264"])
        .arg(&f)
        .status()
        .ok()?
        .success();
    ok.then_some(f)
}

/// Green above and white below.
fn mark(path: &Path) {
    let file = std::fs::File::create(path).unwrap();
    let mut png = png::Encoder::new(file, 8, 8);
    png.set_color(png::ColorType::Rgba);
    let data: Vec<u8> = (0..64)
        .flat_map(|i| {
            if i < 32 {
                [0, 255, 0, 255]
            } else {
                [255, 255, 255, 255]
            }
        })
        .collect();
    png.write_header().unwrap().write_image_data(&data).unwrap();
}

fn until(p: &mut Player, what: &str, mut done: impl FnMut(&Player, &[Event]) -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        let e = p.poll();
        p.go_on();
        if done(p, &e) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("never: {what}; {:?}", p.state());
}

const W: u32 = 640;
const H: u32 = 360;

fn near(picture: &[u8], x: u32, y: u32, rgb: [u8; 3]) -> bool {
    let at = ((y * W + x) * 4) as usize;
    (0..3).all(|i| picture[at + i].abs_diff(rgb[i]) < 40)
}

#[test]
fn a_preset_draws_the_right_way_up() {
    let _ = env_logger::try_init();
    viddy_player::prepare();
    let dir = tempfile::tempdir().unwrap();
    let o = Options {
        wake: Box::new(|| {}),
        mpv: vec![("ao".into(), "null".into())],
        caps: Caps::default(),
        shader_dir: dir.path().join("shaders"),
        hardware_decoding: false,
    };
    let mut p = match Player::new(o) {
        Ok(p) => p,
        Err(e) => return eprintln!("skipped: {e:#}"),
    };
    let Some(file) = make(dir.path()) else {
        return eprintln!("skipped: no ffmpeg");
    };
    if let Err(e) = p.draw_unseen(W, H) {
        return eprintln!("skipped: {e:#}");
    }
    p.open(&Source::file(&file), "", 0.0, true);
    until(&mut p, "loaded", |p, _| p.state().has_video());

    // Without one: pillars at the sides of the 4:3 picture.
    let plain = |p: &Player| {
        let shot = p.unseen_picture(W, H).unwrap();
        near(&shot, 20, 20, [0, 0, 0])
            && near(&shot, 320, 60, [255, 0, 0])
            && near(&shot, 320, 300, [0, 0, 255])
    };
    until(&mut p, "drawn plainly", |p, _| plain(p));

    std::fs::write(dir.path().join("a.slang"), SHADER).unwrap();
    mark(&dir.path().join("mark.png"));
    let preset = dir.path().join("a.slangp");
    std::fs::write(
        &preset,
        "shaders = 1\nshader0 = a.slang\nscale_type0 = viewport\ntextures = MARK\nMARK = mark.png\n",
    )
    .unwrap();
    p.set_preset(Some((preset, 120)));
    // The picture is 480 wide, from 80 on.
    until(&mut p, "drawn through the preset", |p, e| {
        assert!(!e.iter().any(|e| matches!(e, Event::Preset(_))), "{e:?}");
        let shot = p.unseen_picture(W, H).unwrap();
        [
            // Bars stay black, and outside the preset.
            (20, 20, [0, 0, 0]),
            (620, 340, [0, 0, 0]),
            // Its own picture, the top at the top.
            (130, 60, [0, 255, 0]),
            (130, 300, [255, 255, 255]),
            // Its coordinates run downwards.
            (260, 4, [0, 0, 0]),
            (260, 355, [255, 255, 255]),
            // The video as it was.
            (420, 60, [255, 0, 0]),
            (420, 300, [0, 0, 255]),
        ]
        .iter()
        .all(|&(x, y, rgb)| near(&shot, x, y, rgb))
    });
    // The edges are told in the window's pixels, not the small picture's.
    until(&mut p, "the edges", |p, _| {
        let [l, t, r, b] = p.edges();
        (l - 80).abs() <= 4 && (r - 80).abs() <= 4 && t <= 2 && b <= 2
    });

    // One that can't be read says so, and the video goes on plainly.
    let bad = dir.path().join("bad.slangp");
    std::fs::write(&bad, "shaders = 1\nshader0 = nowhere.slang\n").unwrap();
    p.set_preset(Some((bad, 120)));
    let mut told = false;
    until(&mut p, "told of the bad one", |_, e| {
        told |= e.iter().any(|e| matches!(e, Event::Preset(_)));
        told
    });
    until(&mut p, "plainly again", |p, _| plain(p));
}
