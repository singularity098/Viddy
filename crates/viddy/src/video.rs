//! The picture: before each frame of the window is drawn, the player draws
//! the video's into a texture of the same OpenGL context, which the window
//! then shows as an image.

use crate::app::App;
use crate::{MainWindow, Now};
use slint::{ComponentHandle, GraphicsAPI, RenderingState};
use std::cell::{Cell, RefCell};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};
use viddy_player::Renderer;

thread_local! {
    /// When the user last moved the pointer, pressed or turned something.
    static LAST_INPUT: Cell<Instant> = Cell::new(Instant::now());
}

thread_local! {
    /// A picture of the video is wanted, of this size.
    static PICTURE: Cell<Option<(u32, u32)>> = const { Cell::new(None) };
}

/// Saves a picture of the video the next time the window is drawn.
pub(crate) fn take_picture(w: u32, h: u32) {
    PICTURE.with(|p| p.set(Some((w, h))));
}

/// Notes input: the window draws every frame for a moment after it.
pub(crate) fn note_input() {
    LAST_INPUT.with(|t| t.set(Instant::now()));
}

pub(crate) fn install(ui: &MainWindow, app: &Rc<RefCell<App>>) {
    let weak = ui.as_weak();
    let app = Rc::downgrade(app);
    let mut renderer: Option<Renderer> = None;
    let mut size = (0, 0);
    let last = Cell::new(Instant::now());
    let result = ui.window().set_rendering_notifier(move |state, api| {
        let Some(ui) = weak.upgrade() else { return };
        match state {
            RenderingState::RenderingSetup => {
                let made = match api {
                    GraphicsAPI::NativeOpenGL { get_proc_address } => {
                        let weak = weak.clone();
                        let update = Box::new(move || {
                            let _ = weak.upgrade_in_event_loop(|ui| ui.window().request_redraw());
                        });
                        app.upgrade()
                            .and_then(|a| a.try_borrow().ok()?.renderer(get_proc_address, update))
                    }
                    _ => Some(Err(anyhow::anyhow!("Viddy needs OpenGL to show videos"))),
                };
                match made {
                    Some(Ok(r)) => renderer = Some(r),
                    Some(Err(e)) => {
                        log::error!("{e:#}");
                        ui.set_toast(format!("{e:#}").into());
                    }
                    None => log::error!("the video can't be drawn: the app was busy"),
                }
                App::ready();
            }
            RenderingState::BeforeRendering => {
                let Some(r) = &mut renderer else { return };
                let scale = ui.window().scale_factor();
                let now = (
                    (ui.get_video_width() * scale).round() as u32,
                    (ui.get_video_height() * scale).round() as u32,
                );
                let mut new = r.has_frame();
                if let Some((w, h)) = PICTURE.with(Cell::take) {
                    let made = r.picture(w, h);
                    crate::app::with_app(move |a| match made {
                        Ok(pixels) => a.session.save_picture(w, h, pixels),
                        Err(e) => a.toast(&format!("No picture could be made: {e:#}"), true),
                    });
                    // (For the window it is another size.)
                    new = true;
                }
                if now.0 == 0 || now.1 == 0 || !(new || now != size) {
                    return;
                }
                size = now;
                match r.draw(now.0, now.1) {
                    Ok(texture) => {
                        let Some(id) = NonZeroU32::new(texture) else {
                            return;
                        };
                        let image = unsafe {
                            slint::BorrowedOpenGLTextureBuilder::new_gl_2d_rgba_texture(
                                id,
                                now.into(),
                            )
                            .build()
                        };
                        ui.global::<Now>().set_frame(image);
                    }
                    Err(e) => log::warn!("{e:#}"),
                }
            }
            RenderingState::AfterRendering => {
                if let Some(r) = &renderer {
                    r.shown();
                }
                keep_moving(&ui, &last);
            }
            RenderingState::RenderingTeardown => {
                ui.global::<Now>().set_frame(slint::Image::default());
                renderer = None;
            }
            _ => {}
        }
    });
    if let Err(e) = result {
        log::error!("the video can't be drawn: {e:?}");
    }
}

/// While something of the interface moves, and for a moment after the last
/// input, the window is drawn at every frame of the display: drawn on
/// demand, frames come out of step with it and animations stutter. The
/// video asks for its own frames, so an idle window costs nothing.
fn keep_moving(ui: &MainWindow, last: &Cell<Instant>) {
    const MIN_FRAME: Duration = Duration::from_micros(4_150);
    const GRACE: Duration = Duration::from_millis(1200);
    let now = Instant::now();
    let recent = LAST_INPUT.with(|t| now.duration_since(t.get()) < GRACE);
    if !ui.window().has_active_animations() && !recent {
        return;
    }
    let since = last.replace(now).elapsed();
    let weak = ui.as_weak();
    let redraw = move || {
        if let Some(ui) = weak.upgrade() {
            ui.window().request_redraw();
        }
    };
    if since >= MIN_FRAME {
        redraw();
    } else {
        slint::Timer::single_shot(MIN_FRAME.saturating_sub(since), redraw);
    }
}
