//! A RetroArch preset over the picture, by librashader. mpv draws the frame
//! small, in as many lines as chosen, and the preset draws it at the size it
//! is shown.
//!
//! mpv draws its bars and subtitles as it does for the window, only smaller.
//! The bars are cut off here and put back afterwards, so that the preset sees
//! the picture alone.

use anyhow::{anyhow, Result};
use glow::HasContext;
use librashader::presets::ShaderFeatures;
use librashader::runtime::gl::{FilterChain, FilterChainOptions, GLImage};
use librashader::runtime::{Size, Viewport};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What is asked of whoever draws.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Wanted {
    pub preset: PathBuf,
    /// How many lines the picture has when the preset gets it.
    pub lines: u32,
}

/// The parts of the window the picture leaves free: left, top, right, bottom.
pub(crate) type Margins = [f32; 4];

/// The size mpv draws at, for a window of `w`×`h`.
pub(crate) fn small((w, h): (u32, u32), margins: Margins, lines: u32) -> (u32, u32) {
    let [_, top, _, bottom] = margins.map(|m| m.clamp(0.0, 1.0));
    let picture = (h as f32 * (1.0 - top - bottom)).max(1.0);
    let by = (lines as f32 / picture).min(1.0);
    let part = |v: u32| ((v as f32 * by).round() as u32).max(1);
    (part(w), part(h))
}

/// Where the picture is in `w`×`h`: x, y (from the top), width and height.
pub(crate) fn picture((w, h): (u32, u32), margins: Margins) -> [u32; 4] {
    let [l, t, r, b] = margins.map(|m| m.clamp(0.0, 1.0));
    let at = |v: u32, part: f32| (v as f32 * part).round() as u32;
    let (x, y) = (at(w, l).min(w - 1), at(h, t).min(h - 1));
    let (right, bottom) = (w - at(w, r).min(w), h - at(h, b).min(h));
    [x, y, right.max(x + 1) - x, bottom.max(y + 1) - y]
}

pub(crate) struct Surfaces {
    pub texture: glow::Texture,
    pub fbo: glow::Framebuffer,
    pub size: (u32, u32),
}

impl Surfaces {
    pub(crate) unsafe fn new(gl: &glow::Context, w: u32, h: u32) -> Result<Surfaces> {
        let e = |e: String| anyhow!(e);
        unsafe {
            let texture = gl.create_texture().map_err(e)?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                w as i32,
                h as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            for (k, v) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                // (There is no other level: the presets' samplers ask for
                // them, and would find the texture wanting.)
                (glow::TEXTURE_MAX_LEVEL, 0),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
            }
            gl.bind_texture(glow::TEXTURE_2D, None);
            let fbo = gl.create_framebuffer().map_err(e)?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(texture),
                0,
            );
            Ok(Surfaces {
                texture,
                fbo,
                size: (w, h),
            })
        }
    }

    pub(crate) unsafe fn free(self, gl: &glow::Context) {
        unsafe {
            gl.delete_framebuffer(self.fbo);
            gl.delete_texture(self.texture);
        }
    }

    /// `slot` with surfaces of this size in it.
    unsafe fn fit<'a>(
        slot: &'a mut Option<Surfaces>,
        gl: &glow::Context,
        w: u32,
        h: u32,
    ) -> Result<&'a Surfaces> {
        unsafe {
            if slot.as_ref().is_none_or(|s| s.size != (w, h)) {
                if let Some(old) = slot.take() {
                    old.free(gl);
                }
                *slot = Some(Surfaces::new(gl, w, h)?);
            }
        }
        Ok(slot.as_ref().unwrap())
    }

    fn image(&self) -> GLImage {
        GLImage {
            handle: Some(self.texture),
            format: glow::RGBA8,
            size: Size::new(self.size.0, self.size.1),
        }
    }
}

/// One preset, ready to draw.
pub(crate) struct Chain {
    pub wanted: PathBuf,
    chain: FilterChain,
    /// mpv's frame with its bars, the picture alone, and what comes out.
    /// All three with their first row at the top, as the presets take it.
    whole: Option<Surfaces>,
    input: Option<Surfaces>,
    output: Option<Surfaces>,
    frames: usize,
}

impl Chain {
    /// Reads and compiles it: that can take many seconds.
    pub(crate) fn load(gl: &Arc<glow::Context>, preset: &Path) -> Result<Chain> {
        let options = FilterChainOptions {
            glsl_version: 0,
            use_dsa: false,
            force_no_mipmaps: false,
            disable_cache: true,
        };
        // (Some presets trip the library up.)
        let load = || unsafe {
            FilterChain::load_from_path(preset, ShaderFeatures::NONE, gl.clone(), Some(&options))
                .map_err(|e| anyhow!("{e}"))
        };
        let chain = std::panic::catch_unwind(std::panic::AssertUnwindSafe(load))
            .map_err(|_| anyhow!("the preset could not be read"))??;
        Ok(Chain {
            wanted: preset.to_path_buf(),
            chain,
            whole: None,
            input: None,
            output: None,
            frames: 0,
        })
    }

    /// Where mpv is to draw, `w`×`h` large.
    pub(crate) unsafe fn whole(
        &mut self,
        gl: &glow::Context,
        w: u32,
        h: u32,
    ) -> Result<glow::Framebuffer> {
        unsafe { Ok(Surfaces::fit(&mut self.whole, gl, w, h)?.fbo) }
    }

    /// Draws what mpv has drawn into `target`, `w`×`h` large, with its first
    /// row at the top. `new` when it is another frame than last time.
    pub(crate) unsafe fn draw(
        &mut self,
        gl: &glow::Context,
        target: glow::Framebuffer,
        (w, h): (u32, u32),
        margins: Margins,
        new: bool,
    ) -> Result<()> {
        let whole = self.whole.as_ref().ok_or_else(|| anyhow!("no frame"))?;
        let [x, y, pw, ph] = picture(whole.size, margins);
        // (The same part of the window, in its own pixels.)
        let (sw, sh) = (whole.size.0 as u64, whole.size.1 as u64);
        let scale = |v: u32, of: u32, to: u64| (v as u64 * of as u64 / to) as i32;
        let (left, top) = (scale(x, w, sw), scale(y, h, sh));
        let (right, bottom) = (scale(x + pw, w, sw), scale(y + ph, h, sh));
        unsafe {
            let input = Surfaces::fit(&mut self.input, gl, pw, ph)?;
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(whole.fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(input.fbo));
            gl.blit_framebuffer(
                x as i32,
                y as i32,
                (x + pw) as i32,
                (y + ph) as i32,
                0,
                0,
                pw as i32,
                ph as i32,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
            let output = Surfaces::fit(
                &mut self.output,
                gl,
                (right - left).max(1) as u32,
                (bottom - top).max(1) as u32,
            )?;
            let image = output.image();
            let viewport = Viewport::new_render_target_sized_origin(&image, None)
                .map_err(|e| anyhow!("{e}"))?;
            self.frames += new as usize;
            self.chain
                .frame(&input.image(), &viewport, self.frames, None)
                .map_err(|e| anyhow!("{e}"))?;
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
            gl.color_mask(true, true, true, true);
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(output.fbo));
            gl.blit_framebuffer(
                0,
                0,
                output.size.0 as i32,
                output.size.1 as i32,
                left,
                top,
                left + output.size.0 as i32,
                top + output.size.1 as i32,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
        }
        Ok(())
    }

    pub(crate) unsafe fn free(mut self, gl: &glow::Context) {
        for s in [self.whole.take(), self.input.take(), self.output.take()]
            .into_iter()
            .flatten()
        {
            unsafe { s.free(gl) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_small_and_cuts_the_bars() {
        // A 4:3 picture in a window of 1920×1080.
        let bars = [0.125, 0.0, 0.125, 0.0];
        assert_eq!(small((1920, 1080), bars, 240), (427, 240));
        assert_eq!(picture((427, 240), bars), [53, 0, 321, 240]);
        // Never larger than the window.
        assert_eq!(small((320, 200), [0.0; 4], 576), (320, 200));
        // Zoomed in, the picture goes on past the edges.
        assert_eq!(picture((100, 100), [-0.5; 4]), [0, 0, 100, 100]);
        assert_eq!(picture((100, 100), [1.0; 4]), [99, 99, 1, 1]);
    }
}
