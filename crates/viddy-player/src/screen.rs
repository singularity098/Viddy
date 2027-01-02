//! A thread of its own that draws mpv's picture on a surface, with OpenGL ES.
//!
//! Android's output is mpv's own, straight onto the surface, where nothing can
//! come between. For a RetroArch preset Viddy draws the surface itself: mpv
//! draws into a texture, and this puts it on the screen. It is also what the
//! tests draw with, off screen.

// (Only Android has windows.)
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use crate::{Core, Renderer};
use anyhow::{anyhow, Context, Result};
use khronos_egl as egl;
use std::ffi::{c_void, CStr};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

type Egl = egl::DynamicInstance<egl::EGL1_4>;

/// An Android window, held on to while it may be drawn on.
pub struct Window(*mut c_void);

// SAFETY: ANativeWindow may be used from any thread, and is counted.
unsafe impl Send for Window {}

#[cfg(target_os = "android")]
#[link(name = "android")]
extern "C" {
    fn ANativeWindow_acquire(window: *mut c_void);
    fn ANativeWindow_release(window: *mut c_void);
}

impl Window {
    /// # Safety
    /// `window` is an `ANativeWindow` that is alive now.
    #[cfg(target_os = "android")]
    pub unsafe fn hold(window: *mut c_void) -> Window {
        unsafe { ANativeWindow_acquire(window) };
        Window(window)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        #[cfg(target_os = "android")]
        unsafe {
            ANativeWindow_release(self.0)
        };
    }
}

/// What is drawn on: a window, or nothing one sees.
pub(crate) enum Place {
    Window(Window),
    Unseen,
}

enum Msg {
    /// None: there is none for now.
    Place(Option<Place>),
    Size(u32, u32),
    Draw,
    /// New frames, as mpv says.
    Update,
    Read(u32, u32, Sender<Result<Vec<u8>>>),
    Stop,
}

pub(crate) struct Screen {
    tx: Sender<Msg>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Screen {
    /// Returns once mpv can be told to draw with it (`vo` to `libmpv`).
    pub(crate) fn start(core: Arc<Core>) -> Result<Screen> {
        let (tx, rx) = channel();
        let (ready_tx, ready) = channel();
        let update = tx.clone();
        let thread = std::thread::Builder::new()
            .name("screen".into())
            .spawn(move || {
                let update: Box<dyn Fn() + Send + Sync> = Box::new(move || {
                    let _ = update.send(Msg::Update);
                });
                match Gl::new(core, update) {
                    Ok(gl) => {
                        let _ = ready_tx.send(Ok(()));
                        gl.run(rx);
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
            })?;
        ready.recv().context("the drawing thread ended")??;
        Ok(Screen {
            tx,
            thread: Some(thread),
        })
    }

    /// Where to draw from now on. It does not wait: a preset may be compiling.
    pub(crate) fn place(&self, place: Option<Place>) {
        let _ = self.tx.send(Msg::Place(place));
    }

    pub(crate) fn size(&self, w: u32, h: u32) {
        let _ = self.tx.send(Msg::Size(w, h));
    }

    pub(crate) fn draw(&self) {
        let _ = self.tx.send(Msg::Draw);
    }

    /// The frame drawn last, `w`×`h` large, the top line first.
    pub(crate) fn picture(&self, w: u32, h: u32) -> Result<Vec<u8>> {
        let (tx, rx) = channel();
        let _ = self.tx.send(Msg::Read(w, h, tx));
        rx.recv().context("the drawing thread ended")?
    }
}

impl Drop for Screen {
    /// Waits until mpv is let go of: `vo` must not be `libmpv` any more.
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The thread's own.
struct Gl {
    egl: Egl,
    display: egl::Display,
    config: egl::Config,
    context: egl::Context,
    /// A surface of one pixel, current while there is no other.
    spare: egl::Surface,
    surface: Option<(egl::Surface, Place)>,
    renderer: Option<Renderer>,
    size: (u32, u32),
}

impl Gl {
    fn new(core: Arc<Core>, update: Box<dyn Fn() + Send + Sync>) -> Result<Gl> {
        let name = if cfg!(target_os = "android") {
            "libEGL.so"
        } else {
            "libEGL.so.1"
        };
        // SAFETY: the system's EGL.
        let egl = unsafe { Egl::load_required_from_filename(name) }
            .map_err(|e| anyhow!("no EGL: {e}"))?;
        let display =
            unsafe { egl.get_display(egl::DEFAULT_DISPLAY) }.context("no display for EGL")?;
        egl.initialize(display)?;
        egl.bind_api(egl::OPENGL_ES_API)?;
        let config = egl
            .choose_first_config(
                display,
                &[
                    egl::SURFACE_TYPE,
                    // (Without a screen, as in the tests, there are no windows.)
                    if cfg!(target_os = "android") {
                        egl::WINDOW_BIT | egl::PBUFFER_BIT
                    } else {
                        egl::PBUFFER_BIT
                    },
                    egl::RENDERABLE_TYPE,
                    egl::OPENGL_ES3_BIT,
                    egl::RED_SIZE,
                    8,
                    egl::GREEN_SIZE,
                    8,
                    egl::BLUE_SIZE,
                    8,
                    egl::NONE,
                ],
            )?
            .context("no OpenGL ES 3")?;
        let context = egl.create_context(
            display,
            config,
            None,
            &[egl::CONTEXT_CLIENT_VERSION, 3, egl::NONE],
        )?;
        let spare = egl.create_pbuffer_surface(
            display,
            config,
            &[egl::WIDTH, 1, egl::HEIGHT, 1, egl::NONE],
        )?;
        egl.make_current(display, Some(spare), Some(spare), Some(context))?;
        let get = |n: &CStr| -> *const c_void {
            n.to_str()
                .ok()
                .and_then(|n| egl.get_proc_address(n))
                .map_or(std::ptr::null(), |f| f as *const c_void)
        };
        let renderer = Renderer::new(core, &get, update)?;
        Ok(Gl {
            egl,
            display,
            config,
            context,
            spare,
            surface: None,
            renderer: Some(renderer),
            size: (0, 0),
        })
    }

    fn put(&mut self, place: Option<Place>) {
        if let Some((s, place)) = self.surface.take() {
            let _ = self.egl.make_current(
                self.display,
                Some(self.spare),
                Some(self.spare),
                Some(self.context),
            );
            let _ = self.egl.destroy_surface(self.display, s);
            drop(place);
        }
        let Some(place) = place else { return };
        let made = match &place {
            Place::Window(w) => unsafe {
                self.egl
                    .create_window_surface(self.display, self.config, w.0, None)
            },
            Place::Unseen => self.egl.create_pbuffer_surface(
                self.display,
                self.config,
                &[
                    egl::WIDTH,
                    self.size.0.max(1) as i32,
                    egl::HEIGHT,
                    self.size.1.max(1) as i32,
                    egl::NONE,
                ],
            ),
        };
        let made = made.and_then(|s| {
            self.egl
                .make_current(self.display, Some(s), Some(s), Some(self.context))?;
            Ok(s)
        });
        match made {
            Ok(s) => self.surface = Some((s, place)),
            Err(e) => log::error!("the surface can't be drawn on: {e}"),
        }
    }

    fn run(mut self, rx: Receiver<Msg>) {
        while let Ok(first) = rx.recv() {
            let mut draw = false;
            // (All that waits first: one drawing does for it.)
            for msg in std::iter::once(first).chain(rx.try_iter()) {
                match msg {
                    Msg::Place(p) => {
                        self.put(p);
                        draw = true;
                    }
                    Msg::Size(w, h) => {
                        draw |= self.size != (w, h);
                        self.size = (w, h);
                    }
                    Msg::Draw => draw = true,
                    Msg::Update => {}
                    Msg::Read(w, h, to) => {
                        if let Some(r) = &mut self.renderer {
                            let _ = to.send(r.last(w, h));
                        }
                    }
                    Msg::Stop => return,
                }
            }
            let Some(r) = &mut self.renderer else { return };
            draw |= r.has_frame();
            let (w, h) = self.size;
            let Some((surface, _)) = &self.surface else {
                continue;
            };
            if !draw || w == 0 || h == 0 {
                continue;
            }
            match r.draw(w, h) {
                Ok(_) => {
                    r.present(w, h);
                    if let Err(e) = self.egl.swap_buffers(self.display, *surface) {
                        log::debug!("the surface: {e}");
                    }
                    r.shown();
                }
                Err(e) => log::warn!("{e:#}"),
            }
        }
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        // (While its context is current.)
        self.renderer = None;
        self.put(None);
        let _ = self.egl.make_current(self.display, None, None, None);
        let _ = self.egl.destroy_surface(self.display, self.spare);
        let _ = self.egl.destroy_context(self.display, self.context);
    }
}
