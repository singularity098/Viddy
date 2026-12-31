//! Viddy on the desktop: a window (Slint) over the player and everything
//! else, which live in `viddy-player` and `viddy-core` and know nothing of
//! it.

mod app;
mod appicon;
mod desktop;
mod files;
mod glide;
mod icons;
mod pills;
mod single;
mod video;
mod window;

slint::include_modules!();

pub use app::StartOptions;

/// Opens the window and runs until it is closed.
pub fn run(opts: StartOptions) -> anyhow::Result<()> {
    use slint::ComponentHandle;
    desktop::mend_desktop_entry();
    let settings = viddy_core::settings::Settings::load();
    let dir = viddy_core::settings::config_dir();
    if settings.single_instance && single::hand_over(&dir, opts.open.as_slice()) {
        return Ok(());
    }
    desktop::select_backend(settings.native_wayland);
    let ui = MainWindow::new()?;
    icons::install(&ui);
    let app = match app::App::new(&ui, opts) {
        Ok(a) => a,
        Err(e) => {
            // (Without the system's mpv, say.)
            let p = Problem::new()?;
            p.set_text(format!("{e:#}").into());
            p.on_close(|| {
                let _ = slint::quit_event_loop();
            });
            p.run()?;
            return Err(e);
        }
    };
    video::install(&ui, &app);
    // Later starts hand their file to this window.
    let _listening = {
        let weak = std::rc::Rc::downgrade(&app);
        let window = ui.as_weak();
        single::on_open(move |paths| {
            let (Some(app), Some(ui)) = (weak.upgrade(), window.upgrade()) else {
                return;
            };
            single::raise(ui.window());
            let Ok(mut a) = app.try_borrow_mut() else {
                return;
            };
            if let Some(p) = paths.first() {
                a.open_from_outside(p);
            }
        });
        single::listen(&dir)
    };
    ui.run()?;
    app.borrow_mut().shutdown();
    Ok(())
}
