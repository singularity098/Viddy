//! Drawing the video into OpenGL textures, for whoever shows them.

use crate::retro::{self, Chain, Margins, Surfaces as Target};
use crate::{mpv, Core};
use anyhow::{ensure, Result};
use glow::HasContext;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Belongs to the OpenGL context (and thread) it was made on, which has to
/// be current for every call, and for dropping it.
pub struct Renderer {
    core: Arc<Core>,
    ctx: mpv::RenderCtx,
    gl: Arc<glow::Context>,
    /// The preset in use.
    retro: Option<Chain>,
    /// One is asked for and not loaded yet: it is on the next draw, so that
    /// what is said of it can be shown first.
    loading: bool,
    /// The frame at hand has not been through the preset.
    new_frame: bool,
    /// Two, taken in turn: the one shown is not drawn over.
    targets: [Option<Target>; 2],
    next: usize,
    size: (u32, u32),
    _update: Box<Box<dyn Fn() + Send + Sync>>,
    _drm: Option<std::fs::File>,
}

extern "C" fn proc_address(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    let f = unsafe { &*(ctx as *const &dyn Fn(&CStr) -> *const c_void) };
    f(unsafe { CStr::from_ptr(name) }) as *mut c_void
}

extern "C" fn updated(p: *mut c_void) {
    let f = unsafe { &*(p as *const Box<dyn Fn() + Send + Sync>) };
    f();
}

impl Renderer {
    pub(crate) fn new(
        core: Arc<Core>,
        get: &dyn Fn(&CStr) -> *const c_void,
        update: Box<dyn Fn() + Send + Sync>,
    ) -> Result<Renderer> {
        let gl = Arc::new(unsafe { glow::Context::from_loader_function_cstr(|n| get(n)) });
        let v = gl.version();
        let name = unsafe { gl.get_parameter_string(glow::RENDERER) };
        let computes = !v.is_embedded && (v.major, v.minor) >= (4, 3);
        log::info!(
            "drawing with OpenGL{} {}.{} on {name}",
            if v.is_embedded { " ES" } else { "" },
            v.major,
            v.minor
        );
        core.on_cpu.store(crate::is_cpu(&name), Ordering::Relaxed);
        core.computes.store(computes, Ordering::Relaxed);
        // The GPU's own device, for frames that stay on it (VA-API).
        let drm = (128..136)
            .filter_map(|n| {
                std::fs::File::options()
                    .read(true)
                    .write(true)
                    .open(format!("/dev/dri/renderD{n}"))
                    .ok()
            })
            .next();
        #[cfg(unix)]
        let render_fd = drm.as_ref().map_or(-1, std::os::fd::AsRawFd::as_raw_fd);
        #[cfg(not(unix))]
        let render_fd = -1;
        let mut request = std::ptr::null_mut();
        let mut drm_params = mpv::DrmParams {
            fd: -1,
            crtc_id: -1,
            connector_id: -1,
            request: &mut request,
            render_fd,
        };
        let mut init = mpv::GlInit {
            get_proc_address: proc_address,
            ctx: &get as *const _ as *mut c_void,
        };
        let mut params = vec![
            mpv::RenderParam {
                kind: mpv::PARAM_API_TYPE,
                data: c"opengl".as_ptr() as *mut c_void,
            },
            mpv::RenderParam {
                kind: mpv::PARAM_GL_INIT,
                data: &mut init as *mut _ as *mut c_void,
            },
        ];
        if render_fd >= 0 {
            params.push(mpv::RenderParam {
                kind: mpv::PARAM_DRM,
                data: &mut drm_params as *mut _ as *mut c_void,
            });
        }
        params.push(mpv::RenderParam {
            kind: 0,
            data: std::ptr::null_mut(),
        });
        let mut ctx = std::ptr::null_mut();
        let r =
            unsafe { (core.api.render_context_create)(&mut ctx, core.handle, params.as_mut_ptr()) };
        ensure!(
            r >= 0,
            "the player can't draw with this OpenGL: {}",
            core.api.error(r)
        );
        let update: Arc<dyn Fn() + Send + Sync> = Arc::from(update);
        core.set_redraw(Some(update.clone()));
        let update = Box::new(Box::new(move || update()) as Box<dyn Fn() + Send + Sync>);
        unsafe {
            (core.api.render_context_set_update_callback)(
                ctx,
                Some(updated),
                &*update as *const _ as *mut c_void,
            );
        }
        Ok(Renderer {
            core,
            ctx,
            gl,
            retro: None,
            loading: false,
            new_frame: false,
            targets: [None, None],
            next: 0,
            size: (0, 0),
            _update: update,
            _drm: drm,
        })
    }

    /// Whether there is a new frame to draw, or another way to draw it.
    pub fn has_frame(&mut self) -> bool {
        let new = unsafe { (self.core.api.render_context_update)(self.ctx) & 1 != 0 };
        self.new_frame |= new;
        new | self.core.take_changed()
    }

    /// Draws the frame of this moment, letterboxed into `w`×`h`, and returns
    /// the texture's name. Its first row is the picture's top.
    pub fn draw(&mut self, w: u32, h: u32) -> Result<u32> {
        let (w, h) = (w.max(1), h.max(1));
        if self.size != (w, h) {
            self.free_targets();
            self.size = (w, h);
        }
        unsafe {
            let saved = State::save(&self.gl);
            self.follow_preset();
            let r = self.draw_inner(w, h);
            saved.restore(&self.gl);
            r
        }
    }

    unsafe fn draw_inner(&mut self, w: u32, h: u32) -> Result<u32> {
        unsafe {
            if self.targets[self.next].is_none() {
                self.targets[self.next] = Some(self.target(w, h)?);
            }
            let fbo = self.targets[self.next].as_ref().unwrap().fbo;
            let margins = self.core.margins();
            self.draw_into(fbo, w, h, margins)?;
            let t = self.targets[self.next].as_ref().unwrap();
            let texture = t.texture.0.get();
            self.next = 1 - self.next;
            Ok(texture)
        }
    }

    /// The frame into `target`, `w`×`h`, through the preset if there is one.
    unsafe fn draw_into(
        &mut self,
        target: glow::Framebuffer,
        w: u32,
        h: u32,
        margins: Margins,
    ) -> Result<()> {
        let Some(lines) = self.core.wanted().map(|w| w.lines) else {
            return unsafe { self.draw_mpv(target, w, h) };
        };
        let Some(mut chain) = self.retro.take() else {
            return unsafe { self.draw_mpv(target, w, h) };
        };
        let (sw, sh) = retro::small((w, h), margins, lines);
        let r = unsafe {
            self.core.set_sizes((w, h), (sw, sh));
            chain.whole(&self.gl, sw, sh).and_then(|whole| {
                self.draw_mpv(whole, sw, sh)?;
                let new = std::mem::take(&mut self.new_frame);
                chain.draw(&self.gl, target, (w, h), margins, new)
            })
        };
        self.retro = Some(chain);
        if let Err(e) = r {
            self.drop_preset();
            self.core.preset_failed(format!("{e:#}"));
            return unsafe { self.draw_mpv(target, w, h) };
        }
        Ok(())
    }

    /// Loads or drops the preset as is asked.
    unsafe fn follow_preset(&mut self) {
        let wanted = self.core.wanted();
        let have = self.retro.as_ref().map(|c| &c.wanted);
        if have == wanted.as_ref().map(|w| &w.preset) {
            self.loading = false;
            return;
        }
        self.drop_preset();
        let Some(wanted) = wanted else {
            self.loading = false;
            return;
        };
        if !std::mem::replace(&mut self.loading, true) {
            self.core.changed();
            return;
        }
        self.loading = false;
        match Chain::load(&self.gl, &wanted.preset) {
            Ok(chain) => {
                self.retro = Some(chain);
                self.core.preset_loaded();
            }
            Err(e) => self.core.preset_failed(format!("{e:#}")),
        }
    }

    fn drop_preset(&mut self) {
        if let Some(chain) = self.retro.take() {
            unsafe { chain.free(&self.gl) }
        }
        self.core.set_sizes((0, 0), (0, 0));
    }

    /// mpv's own drawing into `target`, with its first row at the top.
    unsafe fn draw_mpv(&self, target: glow::Framebuffer, w: u32, h: u32) -> Result<()> {
        unsafe {
            let mut fbo = mpv::GlFbo {
                fbo: target.0.get() as c_int,
                w: w as c_int,
                h: h as c_int,
                internal_format: glow::RGBA8 as c_int,
            };
            // (Frames are drawn in time by the window's own rhythm: waiting
            // here would hold the interface up.)
            let mut block: c_int = 0;
            let mut flip: c_int = 0;
            let mut params = [
                mpv::RenderParam {
                    kind: mpv::PARAM_GL_FBO,
                    data: &mut fbo as *mut _ as *mut c_void,
                },
                mpv::RenderParam {
                    kind: mpv::PARAM_FLIP_Y,
                    data: &mut flip as *mut _ as *mut c_void,
                },
                mpv::RenderParam {
                    kind: mpv::PARAM_BLOCK,
                    data: &mut block as *mut _ as *mut c_void,
                },
                mpv::RenderParam {
                    kind: 0,
                    data: std::ptr::null_mut(),
                },
            ];
            // mpv expects the state a new context has.
            let gl = &self.gl;
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            gl.bind_buffer(glow::PIXEL_UNPACK_BUFFER, None);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.disable(glow::STENCIL_TEST);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::DEPTH_TEST);
            gl.color_mask(true, true, true, true);
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            for unit in 0..UNITS {
                gl.active_texture(glow::TEXTURE0 + unit);
                gl.bind_sampler(unit, None);
            }
            gl.active_texture(glow::TEXTURE0);
            let r = (self.core.api.render_context_render)(self.ctx, params.as_mut_ptr());
            ensure!(r >= 0, "drawing: {}", self.core.api.error(r));
            Ok(())
        }
    }

    /// The same frame once more, `w`×`h` large and not to be shown: its pixels,
    /// four bytes each, the top line first. The next `draw` has to be of the
    /// window again before it is shown.
    pub fn picture(&mut self, w: u32, h: u32) -> Result<Vec<u8>> {
        unsafe {
            let saved = State::save(&self.gl);
            let r = self.picture_inner(w, h);
            saved.restore(&self.gl);
            r
        }
    }

    /// The frame drawn last, `w`×`h` large, four bytes a pixel, the top line
    /// first.
    #[cfg(unix)]
    pub(crate) fn last(&mut self, w: u32, h: u32) -> Result<Vec<u8>> {
        let t = self.targets[1 - self.next].as_ref();
        let fbo = anyhow::Context::context(t, "nothing is drawn yet")?.fbo;
        unsafe {
            let saved = State::save(&self.gl);
            let pixels = self.pixels(fbo, w, h);
            saved.restore(&self.gl);
            Ok(pixels)
        }
    }

    unsafe fn pixels(&self, fbo: glow::Framebuffer, w: u32, h: u32) -> Vec<u8> {
        let gl = &self.gl;
        let mut pixels = vec![0; w as usize * h as usize * 4];
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
        gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
        gl.read_pixels(
            0,
            0,
            w as i32,
            h as i32,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelPackData::Slice(Some(&mut pixels)),
        );
        pixels
    }

    unsafe fn picture_inner(&mut self, w: u32, h: u32) -> Result<Vec<u8>> {
        let t = self.target(w, h)?;
        // (It has no bars: it is of the video's own shape.)
        self.follow_preset();
        let r = self
            .draw_into(t.fbo, w, h, [0.0; 4])
            .map(|_| self.pixels(t.fbo, w, h));
        t.free(&self.gl);
        r
    }

    /// The frame drawn is on the screen.
    pub fn shown(&self) {
        unsafe { (self.core.api.render_context_report_swap)(self.ctx) }
    }

    /// Puts what was drawn last, `w`×`h`, on the context's own surface.
    #[cfg(unix)]
    pub(crate) fn present(&mut self, w: u32, h: u32) {
        let Some(t) = &self.targets[1 - self.next] else {
            return;
        };
        unsafe {
            let gl = &self.gl;
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(t.fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, None);
            let (w, h) = (w as i32, h as i32);
            // (A surface's first row is its bottom one.)
            gl.blit_framebuffer(
                0,
                0,
                w,
                h,
                0,
                h,
                w,
                0,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
        }
    }

    unsafe fn target(&self, w: u32, h: u32) -> Result<Target> {
        unsafe { Target::new(&self.gl, w, h) }
    }

    fn free_targets(&mut self) {
        for t in &mut self.targets {
            if let Some(t) = t.take() {
                unsafe { t.free(&self.gl) }
            }
        }
    }
}

const UNITS: u32 = 16;
const SWITCHES: [u32; 6] = [
    glow::BLEND,
    glow::SCISSOR_TEST,
    glow::STENCIL_TEST,
    glow::CULL_FACE,
    glow::DEPTH_TEST,
    glow::DITHER,
];
const PIXEL_STORE: [u32; 5] = [
    glow::UNPACK_ROW_LENGTH,
    glow::UNPACK_ALIGNMENT,
    glow::UNPACK_SKIP_ROWS,
    glow::UNPACK_SKIP_PIXELS,
    glow::PACK_ALIGNMENT,
];

const DESKTOP: [u32; 2] = [glow::FRAMEBUFFER_SRGB, glow::PRIMITIVE_RESTART];

unsafe fn set(gl: &glow::Context, switch: u32, on: bool) {
    unsafe {
        if on {
            gl.enable(switch);
        } else {
            gl.disable(switch);
        }
    }
}

/// What mpv changes of the context's state. Whoever draws the window (Skia)
/// remembers what it set and takes it to be so still: all of it is put back.
struct State {
    program: i32,
    vertex_array: i32,
    array_buffer: i32,
    unpack_buffer: i32,
    pack_buffer: i32,
    draw_fbo: i32,
    read_fbo: i32,
    viewport: [i32; 4],
    scissor: [i32; 4],
    switches: [bool; 6],
    blend: [i32; 6],
    color_mask: [bool; 4],
    pixel_store: [i32; 5],
    active: i32,
    uniform_buffer: i32,
    /// Desktop OpenGL's switches, which the presets set.
    desktop: Option<[bool; 2]>,
    /// Each unit's texture and sampler.
    units: Vec<(i32, i32)>,
}

impl State {
    unsafe fn save(gl: &glow::Context) -> State {
        unsafe {
            let get = |k| gl.get_parameter_i32(k);
            let mut viewport = [0; 4];
            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
            let mut scissor = [0; 4];
            gl.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut scissor);
            let active = get(glow::ACTIVE_TEXTURE);
            let units = (0..UNITS)
                .map(|u| {
                    gl.active_texture(glow::TEXTURE0 + u);
                    (get(glow::TEXTURE_BINDING_2D), get(glow::SAMPLER_BINDING))
                })
                .collect();
            State {
                program: get(glow::CURRENT_PROGRAM),
                vertex_array: get(glow::VERTEX_ARRAY_BINDING),
                array_buffer: get(glow::ARRAY_BUFFER_BINDING),
                unpack_buffer: get(glow::PIXEL_UNPACK_BUFFER_BINDING),
                pack_buffer: get(glow::PIXEL_PACK_BUFFER_BINDING),
                draw_fbo: get(glow::DRAW_FRAMEBUFFER_BINDING),
                read_fbo: get(glow::READ_FRAMEBUFFER_BINDING),
                viewport,
                scissor,
                switches: SWITCHES.map(|s| gl.is_enabled(s)),
                blend: [
                    glow::BLEND_SRC_RGB,
                    glow::BLEND_DST_RGB,
                    glow::BLEND_SRC_ALPHA,
                    glow::BLEND_DST_ALPHA,
                    glow::BLEND_EQUATION_RGB,
                    glow::BLEND_EQUATION_ALPHA,
                ]
                .map(get),
                color_mask: gl.get_parameter_bool_array(glow::COLOR_WRITEMASK),
                pixel_store: PIXEL_STORE.map(get),
                active,
                uniform_buffer: get(glow::UNIFORM_BUFFER_BINDING),
                desktop: (!gl.version().is_embedded).then(|| DESKTOP.map(|s| gl.is_enabled(s))),
                units,
            }
        }
    }

    unsafe fn restore(&self, gl: &glow::Context) {
        use std::num::NonZeroU32;
        let id = |v: i32| NonZeroU32::new(v as u32);
        unsafe {
            for (u, (texture, sampler)) in self.units.iter().enumerate() {
                gl.active_texture(glow::TEXTURE0 + u as u32);
                gl.bind_texture(glow::TEXTURE_2D, id(*texture).map(glow::NativeTexture));
                gl.bind_sampler(u as u32, id(*sampler).map(glow::NativeSampler));
            }
            gl.active_texture(self.active as u32);
            gl.bind_buffer(
                glow::UNIFORM_BUFFER,
                id(self.uniform_buffer).map(glow::NativeBuffer),
            );
            for (s, on) in DESKTOP.into_iter().zip(self.desktop.unwrap_or_default()) {
                if self.desktop.is_some() {
                    set(gl, s, on);
                }
            }
            gl.use_program(id(self.program).map(glow::NativeProgram));
            gl.bind_vertex_array(id(self.vertex_array).map(glow::NativeVertexArray));
            for (target, b) in [
                (glow::ARRAY_BUFFER, self.array_buffer),
                (glow::PIXEL_UNPACK_BUFFER, self.unpack_buffer),
                (glow::PIXEL_PACK_BUFFER, self.pack_buffer),
            ] {
                gl.bind_buffer(target, id(b).map(glow::NativeBuffer));
            }
            for (target, f) in [
                (glow::DRAW_FRAMEBUFFER, self.draw_fbo),
                (glow::READ_FRAMEBUFFER, self.read_fbo),
            ] {
                gl.bind_framebuffer(target, id(f).map(glow::NativeFramebuffer));
            }
            let [x, y, w, h] = self.viewport;
            gl.viewport(x, y, w, h);
            let [x, y, w, h] = self.scissor;
            gl.scissor(x, y, w, h);
            for (s, on) in SWITCHES.into_iter().zip(self.switches) {
                set(gl, s, on);
            }
            let [src, dst, src_a, dst_a, eq, eq_a] = self.blend.map(|v| v as u32);
            gl.blend_func_separate(src, dst, src_a, dst_a);
            gl.blend_equation_separate(eq, eq_a);
            let [r, g, b, a] = self.color_mask;
            gl.color_mask(r, g, b, a);
            for (k, v) in PIXEL_STORE.into_iter().zip(self.pixel_store) {
                gl.pixel_store_i32(k, v);
            }
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            let saved = State::save(&self.gl);
            (self.core.api.render_context_set_update_callback)(
                self.ctx,
                None,
                std::ptr::null_mut(),
            );
            (self.core.api.render_context_free)(self.ctx);
            self.core.set_redraw(None);
            self.drop_preset();
            saved.restore(&self.gl);
        }
        self.free_targets();
    }
}
