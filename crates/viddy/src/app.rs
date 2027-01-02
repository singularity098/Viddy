//! The window's logic: what the user does goes to the session, and what the
//! session holds goes to the window.

use anyhow::Result;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::ffi::CStr;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use viddy_core::disc::{self, Part};
use viddy_core::enhance::{
    self, Aspect, Deinterlace, Interpolation, ToneCurve, INTERPOLATION_HEIGHTS, LOOK_LINES,
    SLIDERS, UPSCALE_HEIGHTS,
};
use viddy_core::export::{Container, VideoCodec, HEIGHTS, QUALITIES};
use viddy_core::online::{Cookies, SAVE_AS};
use viddy_core::settings::{pitch_label, speed_label, ReplayGain, Settings};
use viddy_core::view::{Layout, Projection};
use viddy_core::{formats, lang, smb, time};
use viddy_player::details::Section;
use viddy_player::session::{
    slider_at, slider_step, slider_value, ExportChoices, JobState, Notice, Repeat, Session,
};

use crate::appicon;
use crate::files::{tilde, Files, There};
use crate::pills::Pills;
use crate::window::{self, WinPhase};
use crate::{
    About, Address, Browser, Choice, Discs, Effect, Enhance, Export, Info, InfoRow, InfoSection,
    JobRow, Jobs, Look, MainWindow, Now, Panels, Prefs, PresetRow, ShaderChoice, ShaderGroup, Subs,
    Theme,
};

#[derive(Default)]
pub struct StartOptions {
    pub fullscreen: Option<bool>,
    pub close_at_end: bool,
    /// A file, a folder or an address.
    pub open: Option<PathBuf>,
}

pub(crate) fn ss(s: impl AsRef<str>) -> SharedString {
    SharedString::from(s.as_ref())
}

fn list<T: AsRef<str>>(items: impl IntoIterator<Item = T>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        items.into_iter().map(ss).collect::<Vec<_>>(),
    ))
}

/// Puts `new` in the rows there are, so that what is being pressed or dragged
/// in them is not made anew; or gives a new list, where it is not as long.
fn renewed<T: Clone + PartialEq + 'static>(old: ModelRc<T>, new: Vec<T>) -> Option<ModelRc<T>> {
    use slint::Model;
    if old.row_count() != new.len() {
        return Some(ModelRc::new(VecModel::from(new)));
    }
    for (i, x) in new.into_iter().enumerate() {
        if old.row_data(i).as_ref() != Some(&x) {
            old.set_row_data(i, x);
        }
    }
    None
}

fn audio_languages() -> Vec<(&'static str, String)> {
    lang::choices("The video's first", None)
}
fn subtitle_languages() -> Vec<(&'static str, String)> {
    lang::choices("The video's choice", Some("No subtitles"))
}

pub struct App {
    ui: slint::Weak<MainWindow>,
    pub(crate) session: Session,
    pub(crate) files: Files,
    /// The video folders' pills (laid out apart from the App).
    pub(crate) pills: Rc<RefCell<Pills>>,
    pub(crate) win_phase: WinPhase,
    toast_until: Option<Instant>,
    /// When the player was last asked for what the information shows.
    asked: Option<Instant>,
    picker_open: bool,
    looking_for_disc: bool,
    /// The window was asked to close while something was being exported.
    close_asked: bool,
    /// Opened once the player can draw.
    at_start: Option<PathBuf>,
    export_dir: PathBuf,
    ytdlp: String,
    /// The theme whose icon the window has.
    icon_of: Option<i32>,
    /// What the panels last showed, to leave them be when nothing changed.
    shown: Shown,
}

#[derive(Default, PartialEq, Clone)]
struct Shown {
    /// Of the session's enhancements.
    revision: u64,
    subs: Vec<String>,
    sounds: Vec<String>,
    open: Option<PathBuf>,
    gpu: bool,
    titles: Vec<(u32, f64)>,
    details: Vec<Section>,
}

macro_rules! on {
    ($app:expr, $target:expr, $method:ident, |$a:ident $(, $arg:ident : $t:ty)*| $body:expr) => {{
        let weak = Rc::downgrade(&$app);
        $target.$method(move |$($arg: $t),*| {
            if let Some(app) = weak.upgrade() {
                match app.try_borrow_mut() {
                    Ok(mut guard) => {
                        let $a: &mut App = &mut guard;
                        $body;
                    }
                    Err(_) => log::warn!("ignored a re-entrant call to {}", stringify!($method)),
                }
            }
        });
    }};
}

thread_local! {
    static CURSOR: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((0.0, 0.0)) };
    static APP: RefCell<std::rc::Weak<RefCell<App>>> = const { RefCell::new(std::rc::Weak::new()) };
}

/// Runs on the window's thread with the app, from any thread.
pub(crate) fn with_app(f: impl FnOnce(&mut App) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || run_with_app(f));
}

fn run_with_app(f: impl FnOnce(&mut App) + 'static) {
    let Some(app) = APP.with(|a| a.borrow().upgrade()) else {
        return;
    };
    match app.try_borrow_mut() {
        Ok(mut a) => f(&mut a),
        // In the middle of something: right after it.
        Err(_) => slint::Timer::single_shot(Duration::ZERO, move || run_with_app(f)),
    };
}

impl App {
    pub fn new(ui: &MainWindow, opts: StartOptions) -> Result<Rc<RefCell<App>>> {
        // However often the player calls, one look at it is under way.
        let waiting = Arc::new(AtomicBool::new(false));
        let wake = Arc::new(move || {
            if !waiting.swap(true, Ordering::AcqRel) {
                let waiting = waiting.clone();
                with_app(move |a| {
                    waiting.store(false, Ordering::Release);
                    a.poll();
                });
            }
        });
        let mut session = Session::new(wake, Vec::new(), Default::default())?;
        session.find_caps();
        session.close_this_time = opts.close_at_end;
        if let Some(f) = opts.fullscreen {
            session.settings.fullscreen = f;
        }
        let app = Rc::new(RefCell::new(App {
            ui: ui.as_weak(),
            session,
            files: Files::default(),
            pills: Pills::new(ui),
            win_phase: WinPhase::Waiting,
            toast_until: None,
            asked: None,
            picker_open: false,
            looking_for_disc: false,
            close_asked: false,
            at_start: None,
            export_dir: PathBuf::new(),
            ytdlp: "Looking for its version…".into(),
            icon_of: None,
            shown: Shown::default(),
        }));
        APP.with(|a| *a.borrow_mut() = Rc::downgrade(&app));
        Self::wire(&app, ui);
        {
            let mut a = app.borrow_mut();
            a.init_ui();
            // Never on a share, whose disks would be woken unasked.
            let start = a.session.settings.local_dir();
            a.navigate(&start);
            a.at_start = opts.open;
        }
        // For what no event tells of: the window's place, the search,
        // messages that go again.
        let timer = slint::Timer::default();
        let weak = Rc::downgrade(&app);
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(100),
            move || {
                if let Some(app) = weak.upgrade() {
                    if let Ok(mut a) = app.try_borrow_mut() {
                        a.tick();
                    }
                }
            },
        );
        std::mem::forget(timer);
        Ok(app)
    }

    pub(crate) fn ui(&self) -> MainWindow {
        self.ui.upgrade().expect("window")
    }

    pub(crate) fn renderer(
        &self,
        get: &dyn Fn(&CStr) -> *const std::ffi::c_void,
        update: Box<dyn Fn() + Send + Sync>,
    ) -> Option<Result<viddy_player::Renderer>> {
        Some(self.session.player.renderer(get, update))
    }

    /// The window can draw (or it is known that it can't draw videos).
    pub(crate) fn ready() {
        with_app(|a| {
            if let Some(p) = a.at_start.take() {
                a.open_from_outside(&p);
            }
        });
    }

    // ------------------------------------------------------------- wiring

    fn wire(app: &Rc<RefCell<App>>, ui: &MainWindow) {
        let b = ui.global::<Browser>();
        on!(app, b, on_activate, |a, i: i32| a.activate(i));
        on!(app, b, on_export, |a, i: i32| {
            a.activate(i);
            a.show_export();
        });
        on!(app, b, on_back, |a| a.go_history(-1));
        on!(app, b, on_forward, |a| a.go_history(1));
        on!(app, b, on_up, |a| a.go_up());
        on!(app, b, on_refresh, |a| a.refresh());
        on!(app, b, on_find, |a| a.find());
        on!(app, b, on_home, |a| {
            let h = a.session.settings.home_dir();
            a.navigate(&h)
        });
        on!(app, b, on_go, |a, t: SharedString| a.go(&t));
        on!(app, b, on_suggest, |a, t: SharedString| a.suggest(&t));
        {
            let n = ui.as_weak();
            b.on_open_file(move || n.unwrap().global::<Now>().invoke_open_file());
            let n = ui.as_weak();
            b.on_open_address(move || n.unwrap().global::<Now>().invoke_open_address());
        }
        on!(app, b, on_set_filter, |a, t: SharedString| a.set_filter(&t));
        on!(app, b, on_set_search, |a, t: SharedString| a.set_search(&t));
        on!(app, b, on_toggle_show_all, |a| {
            let v = !a.session.settings.show_all_files;
            a.set_flag("show-all", v)
        });

        let n = ui.global::<Now>();
        on!(app, n, on_play_pause, |a| {
            a.session.player.play_pause();
            a.sync_now()
        });
        on!(app, n, on_stop, |a| {
            a.session.stop();
            a.sync_now()
        });
        on!(app, n, on_next, |a| a.step_file(1));
        on!(app, n, on_previous, |a| a.step_file(-1));
        on!(app, n, on_step, |a, d: i32| {
            a.session.player.step(d < 0);
            a.sync_now()
        });
        on!(app, n, on_seek, |a, f: f32| {
            a.session.seek_fraction(f, false);
            a.sync_now()
        });
        on!(app, n, on_seek_drag, |a, f: f32| a
            .session
            .seek_fraction(f, true));
        on!(app, n, on_set_volume, |a, v: f32| {
            a.session.set_volume(v);
            a.sync_now()
        });
        on!(app, n, on_toggle_mute, |a| {
            a.session.toggle_mute();
            a.sync_now()
        });
        on!(app, n, on_toggle_repeat, |a| {
            let said = a.session.toggle_repeat();
            a.say(&said)
        });
        on!(app, n, on_toggle_close_at_end, |a| {
            let v = !a.session.settings.close_at_end;
            a.set_flag("close-at-end", v)
        });
        on!(app, n, on_cycle_ab, |a| {
            let said = a.session.cycle_ab();
            a.say(&said)
        });
        on!(app, n, on_press_repeat, |a| {
            let said = a.session.press_repeat();
            a.say(&said)
        });
        on!(app, n, on_pick_repeat, |a, i: i32| {
            let said = a.session.pick_repeat(Repeat::ALL[i.max(0) as usize]);
            a.say(&said)
        });
        on!(app, n, on_set_deinterlace, |a, i: i32| {
            let d = Deinterlace::ALL[(i.max(0) as usize).min(Deinterlace::ALL.len() - 1)];
            a.session.set_deinterlace(d);
            a.sync_now();
        });
        on!(app, n, on_toggle_fill, |a| {
            let fill = if a.session.view().fill < 1.0 {
                1.0
            } else {
                0.0
            };
            a.session.set_fill(fill);
            a.sync_now();
        });
        on!(app, n, on_set_speed, |a, v: f32| {
            a.session.set_speed(v as f64);
            a.sync_now();
            let t = format!("Speed {}", speed_label(a.session.speed()));
            a.toast(&t, false)
        });
        on!(app, n, on_set_pitch, |a, v: i32| {
            a.session.set_pitch(v);
            a.sync_now();
            let t = format!("Pitch {}", pitch_label(a.session.pitch()));
            a.toast(&t, false)
        });
        on!(app, n, on_open_file, |a| a.pick("open"));
        on!(app, n, on_open_address, |a| a.show_address("", false));
        on!(app, n, on_export, |a| a.show_export());
        {
            let weak = Rc::downgrade(app);
            n.on_time_at(move |f| {
                let d = weak
                    .upgrade()
                    .and_then(|a| Some(a.try_borrow().ok()?.session.player.state().duration));
                ss(time::clock(d.unwrap_or(0.0) * f as f64))
            });
        }

        {
            let glide = RefCell::new(crate::glide::Glide::default());
            n.on_glide(move |tick, position, duration, speed| {
                let at = glide.borrow_mut().frame(
                    tick as f64 / 1000.0,
                    position as f64 * duration as f64,
                    speed as f64,
                );
                (at / duration as f64).clamp(0.0, 1.0) as f32
            });
        }

        let d = ui.global::<Discs>();
        on!(app, d, on_open_disc, |a| a.look_for_disc(None, false));
        on!(app, d, on_pick, |a, i: i32| a.pick_title(i));
        on!(app, d, on_press, |a, k: SharedString| a
            .session
            .player
            .press_on_disc(&k));
        on!(app, d, on_point, |a, x: f32, y: f32, click: bool| a
            .session
            .player
            .point_on_disc(x as f64, y as f64, click));

        // (While it was shut, what it shows was left as it was; and a paused
        // video brings no news to show.)
        on!(app, ui.global::<Panels>(), on_opened, |a| {
            a.sync_enhance();
            a.sync_subs()
        });

        let s = ui.global::<Subs>();
        on!(app, s, on_pick, |a, i: i32| a
            .session
            .pick_subtitle(usize::try_from(i).ok()));
        on!(app, s, on_open_file, |a| a.pick("subtitle"));
        on!(app, s, on_step_delay, |a, d: i32| {
            a.session.step_sub_delay(d);
            a.sync_subs()
        });
        on!(app, s, on_step_size, |a, d: i32| {
            a.session.step_sub_size(d);
            a.sync_subs()
        });
        on!(app, s, on_pick_sound, |a, i: i32| a
            .session
            .pick_sound(i.max(0) as usize));
        on!(app, s, on_step_sound_delay, |a, d: i32| {
            a.session.step_audio_delay(d);
            a.sync_subs()
        });

        let e = ui.global::<Enhance>();
        on!(app, e, on_set_enabled, |a, v: bool| a
            .enhance(|e| e.enabled = v));
        on!(app, e, on_set_effect, |a, i: i32, at: f32| {
            let i = i.max(0) as usize;
            a.enhance(|e| e.set(SLIDERS[i].0, slider_value(i, at)))
        });
        on!(app, e, on_reset_effect, |a, i: i32| a
            .enhance(|e| e.reset(SLIDERS[i.max(0) as usize].0)));
        on!(app, e, on_set_eq_on, |a, v: bool| a
            .enhance(|e| e.eq_on = v));
        on!(app, e, on_flatten_eq, |a| {
            a.session.flatten_eq();
            a.sync_enhance()
        });
        on!(app, e, on_reset_effects, |a| {
            a.session.reset_effects();
            a.sync_enhance();
            a.sync_now()
        });
        on!(app, e, on_toggle_look, |a, i: i32| a.enhance(
            |e| e.toggle_look(enhance::Look::ALL[i.max(0) as usize])
        ));
        on!(app, e, on_shaders_off, |a| {
            a.session.shaders_off();
            a.sync_enhance();
            a.sync_now()
        });
        on!(app, e, on_set_look_lines, |a, i: i32| a
            .enhance(|e| e.look_lines = LOOK_LINES[i.max(0) as usize]));
        on!(app, e, on_set_curved, |a, v: bool| a
            .enhance(|e| e.curved = v));
        on!(app, e, on_toggle_shader, |a, i: i32| {
            a.session.toggle_shader(i.max(0) as usize);
            a.sync_enhance();
            a.sync_now()
        });
        on!(app, e, on_choose_shader_folder, |a| a.pick("shaders"));
        on!(app, e, on_rescan_shaders, |a| {
            a.session.rescan_shaders();
            a.sync_enhance()
        });
        on!(app, e, on_pick_preset, |a, i: i32| {
            if let Some(say) = a.session.pick_preset(i.max(0) as usize) {
                a.toast(say, false);
            }
            a.sync_enhance();
            a.sync_now()
        });
        on!(app, e, on_presets_up, |a| {
            a.session.presets_up();
            a.sync_enhance()
        });
        on!(app, e, on_search_presets, |a, words: SharedString| {
            a.session.search_presets(&words);
            a.sync_enhance()
        });
        on!(app, e, on_choose_preset_folder, |a| a.pick("presets"));
        on!(app, e, on_pick_script, |a, i: i32| {
            a.session.pick_script(i.max(0) as usize);
            a.sync_enhance()
        });
        on!(app, e, on_choose_script_folder, |a| a.pick("scripts"));
        on!(app, e, on_pick_upscaler, |a, i: i32| {
            a.session.pick_upscaler(i.max(0) as usize);
            a.sync_enhance();
            a.sync_now()
        });
        on!(app, e, on_pick_upscaler_version, |a, i: i32| {
            a.session.pick_upscaler_version(i.max(0) as usize);
            a.sync_enhance();
            a.sync_now()
        });
        on!(app, e, on_set_upscale_height, |a, i: i32| a.enhance(|e| {
            e.upscale_height = UPSCALE_HEIGHTS[i.max(0) as usize]
        }));
        on!(app, e, on_pick_interpolation, |a, i: i32| a.enhance(|e| {
            e.interpolation = Interpolation::ALL[i.max(0) as usize]
        }));
        on!(app, e, on_set_factor, |a, n: i32| a
            .enhance(|e| e.factor = n as u32));
        on!(app, e, on_set_full, |a, v: bool| a
            .enhance(|e| e.rife_full = v));
        on!(app, e, on_set_height, |a, i: i32| a.enhance(|e| {
            e.interpolation_height = INTERPOLATION_HEIGHTS[i.max(0) as usize]
        }));
        on!(app, e, on_set_ivtc, |a, v: bool| a.enhance(|e| e.ivtc = v));
        on!(app, e, on_set_rotation, |a, i: i32| a
            .enhance(|e| e.rotate = i.clamp(0, 3) as u32 * 90));
        on!(app, e, on_set_flip, |a, h: bool, v: bool| a
            .enhance(|e| (e.flip_h, e.flip_v) = (h, v)));
        on!(app, e, on_set_aspect, |a, i: i32| a
            .enhance(|e| e.aspect = Aspect::ALL[i.max(0) as usize]));
        on!(app, e, on_set_auto_crop, |a, v: bool| a
            .enhance(|e| e.auto_crop = v));
        on!(app, e, on_set_tone_curve, |a, i: i32| a.enhance(|e| e
            .tone_curve =
            ToneCurve::ALL[i.max(0) as usize]));
        on!(app, e, on_set_peak_detect, |a, v: bool| a
            .enhance(|e| e.peak_detect = v));

        let l = ui.global::<Look>();
        on!(app, l, on_drag, |a, x: f32, y: f32, w: f32, h: f32| {
            a.move_in_step();
            a.session.drag_view(x as f64, y as f64, w as f64, h as f64);
            a.sync_look()
        });
        on!(app, l, on_nearer, |a,
                                by: f32,
                                x: f32,
                                y: f32,
                                w: f32,
                                h: f32| {
            a.move_in_step();
            a.session
                .zoom_view(by as f64, x as f64, y as f64, w as f64, h as f64);
            a.sync_look()
        });
        on!(app, l, on_reset, |a| {
            a.session.reset_view();
            a.sync_look()
        });
        on!(app, l, on_set_on, |a, v: bool| {
            a.session.set_3d(v);
            a.sync_look()
        });
        on!(app, l, on_pick_projection, |a, i: i32| {
            a.session.set_projection(Projection::ALL[i.max(0) as usize]);
            a.sync_look()
        });
        on!(app, l, on_pick_layout, |a, i: i32| {
            a.session.set_layout(Layout::ALL[i.max(0) as usize]);
            a.sync_look()
        });
        on!(app, l, on_set_second, |a, v: bool| {
            a.session.set_second_eye(v);
            a.sync_look()
        });
        on!(app, l, on_set_squeezed, |a, v: bool| {
            a.session.set_squeezed(v);
            a.sync_look()
        });

        let j = ui.global::<Jobs>();
        on!(app, j, on_close, |a, id: i32| {
            a.session.close_job(id);
            a.sync_jobs()
        });
        on!(app, j, on_open, |a, id: i32| {
            if let Some(f) = a.session.job_file(id) {
                a.play(&f);
            }
        });
        on!(app, j, on_show_folder, |a, id: i32| {
            if let Some(f) = a.session.job_file(id) {
                a.reveal(&f);
                a.ui().invoke_open_left();
            }
        });

        let d = ui.global::<Address>();
        on!(app, d, on_scan, |a| {
            let ui = a.ui();
            let d = ui.global::<Address>();
            let cookies = if d.get_cookies() {
                Cookies::Firefox
            } else {
                Cookies::None
            };
            let url = d.get_url();
            if smb::is_url(Path::new(url.trim())) {
                // A network share's: no page, but a file or a folder.
                return a.open_external(Path::new(url.trim()));
            }
            a.session.look_up(&url, cookies);
            a.sync_address()
        });
        on!(app, d, on_pick_entry, |a, i: i32| {
            let picked = a.session.address().media.as_ref().and_then(|m| {
                let e = m.entries.get(i.max(0) as usize)?;
                Some((e.1.clone(), a.session.address().cookies.clone()))
            });
            if let Some((url, cookies)) = picked {
                a.ui().global::<Address>().set_url(ss(&url));
                a.session.look_up(&url, cookies);
                a.sync_address();
            }
        });
        on!(app, d, on_pick_video, |a, i: i32| {
            a.ui().global::<Address>().set_video(i);
            a.sync_sound_within()
        });
        on!(app, d, on_cancel, |a| {
            a.session.forget_address();
            a.ui().global::<Address>().set_shown(false)
        });
        on!(app, d, on_stream, |a| {
            let ui = a.ui();
            let d = ui.global::<Address>();
            let (v, s) = picks(&d);
            match a.session.stream_address(v, s, d.get_subtitles()) {
                Ok(()) => {
                    d.set_shown(false);
                    a.opened();
                }
                Err(e) => a.toast(&format!("{e:#}"), true),
            }
        });
        on!(app, d, on_save, |a| {
            let ui = a.ui();
            let d = ui.global::<Address>();
            let (v, s) = picks(&d);
            let c = d.get_container().max(0) as usize;
            match a.session.save_address(v, s, c, d.get_subtitles()) {
                Ok(()) => d.set_shown(false),
                Err(e) => a.toast(&format!("{e:#}"), true),
            }
            a.sync_jobs();
        });
        on!(app, d, on_choose_folder, |a| a.pick("download"));

        let x = ui.global::<Export>();
        on!(app, x, on_changed, |a| a.sync_export());
        on!(app, x, on_closed, |a| a.session.forget_estimate());
        on!(app, x, on_choose_folder, |a| a.pick("export"));
        on!(app, x, on_start, |a| {
            let c = a.export_choices();
            match a.session.start_export(&c) {
                Ok(()) => a.ui().global::<Export>().set_shown(false),
                Err(e) => a.toast(&format!("{e:#}"), true),
            }
            a.sync_jobs();
        });

        let about = ui.global::<About>();
        about.set_version(ss(viddy_core::version_line()));
        about.on_open_page(|| open_page(env!("CARGO_PKG_REPOSITORY")));

        let p = ui.global::<Prefs>();
        on!(app, p, on_add_video_dir, |a, t: SharedString| {
            if !t.trim().is_empty() {
                let d = viddy_core::browse::typed_path(&t, crate::files::home().as_deref());
                a.add_video_dir(d);
            }
        });
        on!(app, p, on_use_browser_dir, |a| {
            let d = a.files.dir.clone();
            a.add_video_dir(d)
        });
        on!(app, p, on_remove_video_dir, |a, i: i32| a
            .remove_video_dir(i));
        on!(app, p, on_move_video_dir, |a, i: i32, d: i32| a
            .move_video_dir(i, d));
        on!(app, p, on_set_home_dir, |a, i: i32| {
            a.session.settings.home = i.max(0) as usize;
            a.session.changed();
            a.sync_dirs()
        });
        on!(app, p, on_set_flag, |a, id: SharedString, v: bool| a
            .set_flag(&id, v));
        on!(app, p, on_set_choice, |a, id: SharedString, i: i32| {
            let i = i.max(0) as usize;
            match id.as_str() {
                "audio-language" => a.session.set_audio_language(audio_languages()[i].0),
                "subtitle-language" => a.session.set_subtitle_language(subtitle_languages()[i].0),
                _ => a.session.set_replaygain(ReplayGain::ALL[i]),
            }
            a.sync_prefs()
        });
        on!(app, p, on_step_zoom, |a, d: i32| a.zoom_by(d));
        on!(app, p, on_clear_export_dir, |a| {
            a.session.set_export_dir(None);
            a.sync_prefs()
        });
        on!(app, p, on_clear_shader_folder, |a| {
            a.session.set_shader_folder(None);
            a.sync_enhance();
            a.sync_prefs()
        });
        on!(app, p, on_clear_preset_folder, |a| {
            a.session.set_preset_folder(None);
            a.sync_enhance();
            a.sync_prefs()
        });
        on!(app, p, on_clear_script_folder, |a| {
            a.session.set_script_folder(None);
            a.sync_enhance();
            a.sync_prefs()
        });
        on!(app, p, on_choose_dir, |a, which: SharedString| a
            .pick(&which));
        on!(app, p, on_set_theme, |a, i: i32| {
            let ui = a.ui();
            let t = ui.global::<Theme>();
            t.set_index(i);
            if let Some(n) = slint::Model::row_data(&t.get_names(), i.max(0) as usize) {
                a.session.settings.theme = n.to_string();
            }
            a.session.changed();
            a.theme_icon();
            a.sync_prefs()
        });
        on!(app, p, on_update_ytdlp, |a| {
            let ui = a.ui();
            let p = ui.global::<Prefs>();
            p.set_ytdlp_busy(true);
            p.set_ytdlp(ss("Updating…"));
            std::thread::spawn(|| {
                let r = viddy_core::tools::update_ytdlp();
                with_app(move |a| {
                    let ui = a.ui();
                    let p = ui.global::<Prefs>();
                    p.set_ytdlp_busy(false);
                    match r {
                        Ok(v) => {
                            a.ytdlp = format!("Version {v}: the newest");
                            a.toast(&format!("yt-dlp is now {v}"), false);
                        }
                        Err(e) => a.toast(&format!("yt-dlp was not updated: {e:#}"), true),
                    }
                    p.set_ytdlp(ss(&a.ytdlp));
                });
            });
        });

        // ---- the window
        on!(app, ui, on_start_drag, |a| {
            a.with_winit(|w| {
                let _ = w.drag_window();
            });
            a.release_pointer();
        });
        on!(app, ui, on_browser_resized, |a, w: f32| {
            a.session.settings.browser_width = w;
            a.session.changed();
        });
        on!(app, ui, on_start_resize, |a, dir: SharedString| {
            use slint::winit_030::winit::window::ResizeDirection as D;
            let d = match dir.as_str() {
                "n" => D::North,
                "s" => D::South,
                "e" => D::East,
                "w" => D::West,
                "ne" => D::NorthEast,
                "nw" => D::NorthWest,
                "se" => D::SouthEast,
                _ => D::SouthWest,
            };
            a.with_winit(|w| {
                let _ = w.drag_resize_window(d);
            });
            a.release_pointer();
        });
        on!(app, ui, on_minimize_window, |a| a
            .ui()
            .window()
            .set_minimized(true));
        on!(app, ui, on_toggle_maximize, |a| {
            let ui = a.ui();
            let m = !ui.window().is_maximized();
            if m {
                a.remember_window();
            }
            ui.window().set_maximized(m);
            ui.set_window_maximized(m);
            a.session.settings.maximized = m;
            a.session.changed();
        });
        on!(app, ui, on_close_window, |a| {
            if a.may_close() {
                let _ = slint::quit_event_loop();
            }
        });
        on!(app, ui, on_zoom_by, |a, d: i32| a.zoom_by(d));
        on!(app, ui, on_rescaled, |a| a.apply_zoom());
        on!(app, ui, on_toggle_fullscreen, |a| {
            let v = !a.session.settings.fullscreen;
            a.set_fullscreen(v);
        });
        on!(app, ui, on_seek_by, |a, s: i32| {
            a.session.player.seek_by(s as f64);
            a.sync_now();
        });
        on!(app, ui, on_volume_by, |a, d: f32| {
            let v = a.session.settings.volume + d;
            a.session.set_volume(v);
            a.sync_now();
        });
        on!(app, ui, on_act, |a, what: SharedString, d: i32| a
            .act(&what, d));
        on!(app, ui.global::<Info>(), on_toggle, |a| a.toggle_info());
        let weak = ui.as_weak();
        ui.on_show_pointer(move |show| {
            use slint::winit_030::WinitWindowAccessor;
            if let Some(ui) = weak.upgrade() {
                ui.window()
                    .with_winit_window(|w| w.set_cursor_visible(show));
            }
        });
        watch_window(ui);
        ui.window().on_close_requested({
            let weak = Rc::downgrade(app);
            move || {
                if let Some(app) = weak.upgrade() {
                    if let Ok(mut a) = app.try_borrow_mut() {
                        if !a.may_close() {
                            return slint::CloseRequestResponse::KeepWindowShown;
                        }
                    }
                }
                slint::CloseRequestResponse::HideWindow
            }
        });
    }

    /// Once the window manager has taken over a move or a resize, the
    /// button's release goes to it, not to us: without one, the element
    /// pressed would keep the pointer and the window would ignore the mouse.
    fn release_pointer(&self) {
        let (x, y) = CURSOR.with(|c| c.get());
        let position = slint::LogicalPosition::new(x, y);
        let weak = self.ui.clone();
        // After the press being handled now has been delivered.
        slint::Timer::single_shot(Duration::ZERO, move || {
            let Some(ui) = weak.upgrade() else { return };
            let w = ui.window();
            w.dispatch_event(slint::platform::WindowEvent::PointerReleased {
                position,
                button: slint::platform::PointerEventButton::Left,
            });
            w.dispatch_event(slint::platform::WindowEvent::PointerExited);
        });
    }

    pub(crate) fn with_winit(&self, f: impl FnOnce(&slint::winit_030::winit::window::Window)) {
        use slint::winit_030::WinitWindowAccessor;
        self.ui().window().with_winit_window(f);
    }

    fn init_ui(&mut self) {
        let ui = self.ui();
        let s = &self.session.settings;
        let theme = ui.global::<Theme>();
        let i = slint::Model::iter(&theme.get_names()).position(|n| n == s.theme.as_str());
        theme.set_index(i.unwrap_or(0) as i32);
        self.theme_icon();
        let s = &self.session.settings;
        // The window comes back as it was (its size and place, maximised or
        // fullscreen) once it is on screen: see `window_tick`. Its size is
        // set before it shows, too: otherwise Slint first sizes it to its
        // preferred size, and that resize could land after ours.
        ui.window().set_size(slint::LogicalSize::new(
            s.window_width as f32,
            s.window_height as f32,
        ));
        ui.set_fullscreen(s.fullscreen);
        ui.set_browser_width(s.browser_width);
        ui.global::<Enhance>().set_upscale_heights(list(
            UPSCALE_HEIGHTS
                .map(|h| match h {
                    0 => "Automatic".into(),
                    h => format!("{h}p"),
                })
                .to_vec(),
        ));
        ui.global::<Enhance>()
            .set_heights(list(INTERPOLATION_HEIGHTS.map(|h| {
                if h == 0 {
                    "Its own".into()
                } else {
                    format!("{h}p")
                }
            })));
        let e = ui.global::<Enhance>();
        e.set_aspects(list(Aspect::ALL.map(|a| a.label())));
        e.set_line_counts(list(LOOK_LINES.map(|n| n.to_string())));
        e.set_looks(ModelRc::new(VecModel::from(
            enhance::Look::ALL
                .map(|l| Choice {
                    label: ss(l.label()),
                    detail: ss(l.detail()),
                    enabled: true,
                    versions: ModelRc::default(),
                })
                .to_vec(),
        )));
        e.set_tone_curves(ModelRc::new(VecModel::from(
            ToneCurve::ALL
                .map(|c| Choice {
                    label: ss(c.label()),
                    detail: ss(c.detail()),
                    enabled: true,
                    versions: ModelRc::default(),
                })
                .to_vec(),
        )));
        ui.global::<Address>().set_containers(list(SAVE_AS));
        let l = ui.global::<Look>();
        l.set_can(self.session.player.can_view());
        l.set_projections(list(Projection::ALL.map(|p| p.label())));
        l.set_layouts(list(Layout::ALL.map(|l| l.label())));
        let p = ui.global::<Prefs>();
        p.set_audio_languages(list(audio_languages().iter().map(|l| &l.1)));
        p.set_subtitle_languages(list(subtitle_languages().iter().map(|l| &l.1)));
        p.set_replaygains(list(ReplayGain::ALL.map(|r| r.label())));
        let x = ui.global::<Export>();
        x.set_codecs(list(VideoCodec::ALL.map(|c| c.label())));
        x.set_qualities(list(QUALITIES));
        x.set_heights(list(HEIGHTS.map(|h| match h {
            0 => "The video's own".into(),
            h => format!("{h}p"),
        })));
        self.sync_prefs();
        self.sync_now();
        self.sync_enhance();
        self.sync_subs();
        std::thread::spawn(|| {
            let v = viddy_core::tools::ytdlp_version();
            with_app(move |a| {
                a.ytdlp = match v {
                    Some(v) if viddy_core::tools::from_system() => {
                        format!("Version {v}, your system's: it is updated with your system")
                    }
                    Some(v) => format!("Version {v}"),
                    None => "Not found: online videos need it".into(),
                };
                a.ui().global::<Prefs>().set_ytdlp(ss(&a.ytdlp));
            });
        });
    }

    // ------------------------------------------------------------ opening

    pub(crate) fn play(&mut self, path: &Path) {
        match self.session.open_path(path) {
            Ok(()) => self.opened(),
            Err(e) => self.toast(&format!("{e:#}"), true),
        }
    }

    /// A file, or a disc copied into a folder.
    pub(crate) fn play_any(&mut self, path: &Path) {
        match disc::in_folder(path) {
            Some(d) => {
                self.session.open_disc(d, Part::Main);
                self.opened();
            }
            None => self.play(path),
        }
    }

    // --------------------------------------------------------------- discs

    /// Plays the disc in a drive: this one, or whichever has one. (It may
    /// have to spin up first: in the background.)
    fn look_for_disc(&mut self, drive: Option<PathBuf>, outside: bool) {
        if self.looking_for_disc {
            return;
        }
        self.looking_for_disc = true;
        self.toast("Looking at the disc…", false);
        std::thread::spawn(move || {
            let r = match &drive {
                Some(d) => disc::look(d),
                None => disc::in_drives(),
            };
            with_app(move |a| {
                a.looking_for_disc = false;
                match r {
                    Ok(d) => {
                        a.ui().set_toast(ss(""));
                        a.session.open_disc(d, Part::Main);
                        if outside {
                            a.session.from_outside();
                        }
                        a.opened();
                    }
                    Err(e) if drive.is_some() => a.toast(&format!("{e:#}"), true),
                    // There may be a copy of one.
                    Err(e) => {
                        a.toast(&format!("{e:#}: choose a disc image instead"), false);
                        a.pick("disc");
                    }
                }
            });
        });
    }

    /// One of the disc's videos, or its menu (-1).
    fn pick_title(&mut self, i: i32) {
        let part = match usize::try_from(i) {
            Ok(i) => match self.session.player.state().titles.get(i) {
                Some(t) => Part::Title(t.0),
                None => return,
            },
            Err(_) => Part::Menu,
        };
        let now = self.session.disc().map(|d| d.1);
        if (now, part) == (Some(Part::Menu), Part::Menu) {
            self.session.player.press_on_disc("menu");
        } else if self.session.disc_title() != Some(i) {
            self.session.open_part(part);
        }
        self.opened();
    }

    fn sync_disc(&mut self) {
        let ui = self.ui();
        let g = ui.global::<Discs>();
        let s = self.session.player.state();
        g.set_open(self.session.disc().is_some());
        g.set_in_menu(s.in_menu);
        g.set_title(self.session.disc_title().unwrap_or(-2));
        if s.titles != self.shown.titles {
            let label = |t: &(u32, f64)| format!("Title {} · {}", t.0 + 1, time::clock(t.1));
            g.set_titles(list(s.titles.iter().map(label)));
            self.shown.titles = s.titles.clone();
        }
    }

    /// The icon in the theme's colours. (The window has it from `tick` on.)
    fn theme_icon(&mut self) {
        let ui = self.ui();
        let t = ui.global::<Theme>();
        let paint = [t.get_paint_a(), t.get_paint_b(), t.get_paint_c()];
        let name = slint::Model::row_data(&t.get_names(), t.get_index().max(0) as usize);
        let name = name.unwrap_or_default();
        let svg = appicon::svg(&name, paint);
        t.set_icon(appicon::image(&svg));
        self.icon_of = None;
        appicon::put_in_menu(&name, &svg);
    }

    fn opened(&mut self) {
        self.sync_now();
        self.sync_enhance();
    }

    fn step_file(&mut self, d: i32) {
        match self.session.step_file(d) {
            Ok(()) => self.opened(),
            Err(e) => self.toast(&format!("{e:#}"), false),
        }
    }

    /// From the command line or another start: Viddy may be closed at the
    /// end of these alone.
    pub fn open_from_outside(&mut self, path: &Path) {
        self.open_any(&smb::from_outside(path), true);
    }

    /// From a drop or the system's picker: a file, a folder, an address.
    pub fn open_external(&mut self, path: &Path) {
        self.open_any(path, false);
    }

    fn open_any(&mut self, path: &Path, outside: bool) {
        let text = path.to_string_lossy();
        if formats::is_url(&text) {
            self.show_address(&text, outside);
            return;
        }
        if smb::is_url(path) {
            self.ui().global::<Address>().set_shown(false);
            self.reach(path, move |a, at, there| match there {
                There::Folder(_) => {
                    a.navigate(&at);
                    a.ui().invoke_open_left();
                }
                There::File => a.open_any(&at, outside),
            });
            return;
        }
        let path = if text.starts_with("file://") {
            viddy_core::browse::typed_path(&text, None)
        } else {
            path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
        };
        if path.starts_with("/dev") {
            self.look_for_disc(Some(path), outside);
        } else if disc::in_folder(&path).is_some() {
            self.play_any(&path);
            if outside {
                self.session.from_outside();
            }
        } else if path.is_dir() {
            self.navigate(&path);
            self.ui().invoke_open_left();
        } else {
            self.play(&path);
            if outside {
                self.session.from_outside();
            }
            self.reveal(&path);
        }
    }

    // ------------------------------------------------------------ dialogs

    fn show_address(&mut self, url: &str, outside: bool) {
        self.session.forget_address();
        if outside {
            self.session.address_from_outside();
        }
        let ui = self.ui();
        let d = ui.global::<Address>();
        d.set_url(ss(url));
        // Off each time, on purpose.
        d.set_cookies(false);
        self.sync_address();
        d.set_shown(true);
        // An address given from outside is looked up at once.
        if !url.is_empty() {
            self.session.look_up(url, Cookies::None);
            self.sync_address();
        }
    }

    fn sync_address(&mut self) {
        let ui = self.ui();
        let d = ui.global::<Address>();
        let s = &self.session;
        let a = s.address();
        d.set_busy(a.busy);
        d.set_error(ss(&a.error));
        d.set_folder(ss(tilde(&s.settings.save_dir(&s.settings.download_dir))));
        let was = d.get_found();
        d.set_found(a.media.is_some());
        let Some(m) = &a.media else { return };
        if was {
            return;
        }
        d.set_title(ss(&m.title));
        d.set_detail(ss(a.detail()));
        d.set_entries(list(m.entries.iter().map(|e| &e.0)));
        d.set_videos(list(m.videos().iter().map(|f| &f.label)));
        d.set_sounds(list(m.sounds().iter().map(|f| &f.label)));
        d.set_video(a.first_video().map_or(-1, |i| i as i32));
        d.set_sound(s.first_sound().map_or(-1, |i| i as i32));
        d.set_container(if m.videos().is_empty() { 3 } else { 0 });
        d.set_has_subtitles(!m.subtitles.is_empty());
        self.sync_sound_within();
    }

    fn sync_sound_within(&self) {
        let ui = self.ui();
        let d = ui.global::<Address>();
        let within = usize::try_from(d.get_video()).ok().and_then(|i| {
            let m = self.session.address().media.as_ref()?;
            m.videos().get(i).map(|f| f.audio)
        });
        d.set_sound_within(within == Some(true));
    }

    fn show_export(&mut self) {
        if !self.session.player.state().open {
            self.toast("Open something to export first", false);
            return;
        }
        let ui = self.ui();
        let x = ui.global::<Export>();
        let c = self.session.export_choices();
        x.set_encode(c.encode);
        x.set_containers(list(Container::ALL.map(|c| c.label())));
        x.set_container(c.container as i32);
        x.set_name(ss(&c.name));
        x.set_height(0);
        x.set_has_range(c.range);
        x.set_range(c.range);
        if let Some((a, b)) = self.session.ab_range() {
            x.set_range_text(ss(format!("{} to {}", time::clock(a), time::clock(b))));
        }
        x.set_enhance(c.enhance);
        self.export_dir = c.dir;
        self.sync_export();
        x.set_shown(true);
    }

    fn export_choices(&self) -> ExportChoices {
        let ui = self.ui();
        let x = ui.global::<Export>();
        let i = |v: i32| v.max(0) as usize;
        ExportChoices {
            encode: x.get_encode(),
            enhance: x.get_enhance(),
            container: i(x.get_container()),
            codec: i(x.get_codec()),
            quality: i(x.get_quality()),
            height: i(x.get_height()),
            hardware: x.get_hardware(),
            range: x.get_range(),
            name: x.get_name().to_string(),
            dir: self.export_dir.clone(),
        }
    }

    fn sync_export(&mut self) {
        let ui = self.ui();
        let x = ui.global::<Export>();
        let mut c = self.export_choices();
        // WebM can't hold the usual codec: the one it is made for instead.
        if c.encode && c.container() == Container::Webm && c.codec < 2 {
            x.set_codec(2);
            c.codec = 2;
        }
        x.set_ext(ss(c.container().ext()));
        x.set_sound_only(c.container().audio_only());
        x.set_folder(ss(tilde(&c.dir)));
        x.set_enhancements(ss(self.session.export_summary(c.enhance)));
        x.set_problem(ss(self.session.export_problem(&c).unwrap_or_default()));
        x.set_estimate(ss(self.session.estimate(&c)));
    }

    /// The system's picker: "open", "subtitle", or a folder ("video",
    /// "download", "export" for this one, "exports" for all from now on).
    fn pick(&mut self, what: &str) {
        if self.picker_open {
            return;
        }
        self.picker_open = true;
        let what = what.to_string();
        let start = match what.as_str() {
            "download" => {
                let s = &self.session.settings;
                s.save_dir(&s.download_dir)
            }
            "export" => self.export_dir.clone(),
            "exports" => {
                let s = &self.session.settings;
                s.save_dir(&s.export_dir)
            }
            "shaders" => {
                let s = &self.session.settings;
                s.save_dir(&s.shader_folder)
            }
            "presets" => {
                let s = &self.session.settings;
                s.save_dir(&s.preset_folder)
            }
            "scripts" => {
                let s = &self.session.settings;
                s.save_dir(&s.script_folder)
            }
            _ => self.files.dir.clone(),
        };
        std::thread::spawn(move || {
            let d = rfd::FileDialog::new().set_directory(start);
            let all: Vec<&str> = formats::VIDEO
                .iter()
                .chain(formats::AUDIO)
                .chain(formats::DISC)
                .copied()
                .collect();
            let picked = match what.as_str() {
                "open" => d
                    .set_title("Open a video")
                    .add_filter("Video and sound", &all)
                    .add_filter("Everything", &["*"])
                    .pick_file(),
                "disc" => d
                    .set_title("Open a disc image")
                    .add_filter("Disc images", formats::DISC)
                    .pick_file(),
                "subtitle" => d
                    .set_title("Open subtitles")
                    .add_filter("Subtitles", formats::SUBTITLE)
                    .add_filter("Everything", &["*"])
                    .pick_file(),
                _ => d.set_title("Choose a folder").pick_folder(),
            };
            with_app(move |a| {
                a.picker_open = false;
                if let Some(p) = picked {
                    a.picked(&what, p);
                }
            });
        });
    }

    fn picked(&mut self, what: &str, p: PathBuf) {
        match what {
            "open" | "disc" => self.open_external(&p),
            "subtitle" => self.session.add_subtitle_file(&p),
            "video" => self.add_video_dir(p),
            "export" => {
                self.export_dir = p;
                self.sync_export();
            }
            "exports" => {
                self.session.set_export_dir(Some(p));
                self.sync_prefs();
            }
            "scripts" => {
                self.session.set_script_folder(Some(p));
                self.sync_prefs();
                self.sync_enhance();
            }
            "presets" => {
                self.session.set_preset_folder(Some(p));
                self.sync_prefs();
                self.sync_enhance();
            }
            "shaders" => {
                self.session.set_shader_folder(Some(p));
                self.sync_prefs();
                self.sync_enhance();
            }
            _ => {
                self.session.settings.download_dir = Some(p);
                self.session.changed();
                self.sync_prefs();
                self.sync_address();
            }
        }
    }

    // ----------------------------------------------------------- settings

    fn set_flag(&mut self, id: &str, v: bool) {
        let s = &mut self.session.settings;
        match id {
            "show-all" => s.show_all_files = v,
            "single-click" => s.single_click = v,
            "hover-browser" => {
                // (The settings' side stays as it was.)
                s.hover_opens_settings.get_or_insert(s.hover_opens_browser);
                s.hover_opens_browser = v;
            }
            "hover-settings" => s.hover_opens_settings = Some(v),
            "full-volume" => s.full_volume_at_start = v,
            "close-at-end" => s.close_at_end = v,
            "close-only-outside" => s.close_only_outside = v,
            "native-wayland" => s.native_wayland = v,
            "single-instance" => s.single_instance = v,
            "hardware" => {
                s.hardware_decoding = v;
                self.session.player.set_hardware_decoding(v);
            }
            "fullscreen" => return self.set_fullscreen(v),
            _ => return log::warn!("no setting {id}"),
        }
        self.session.changed();
        self.sync_prefs();
        if id == "show-all" {
            self.refresh();
        }
    }

    pub(crate) fn sync_prefs(&mut self) {
        let ui = self.ui();
        let p = ui.global::<Prefs>();
        let s = &self.session.settings;
        p.set_show_all(s.show_all_files);
        ui.global::<Browser>().set_show_all(s.show_all_files);
        p.set_single_click(s.single_click);
        ui.global::<Browser>().set_single_click(s.single_click);
        p.set_hover_browser(s.hover_opens_browser);
        p.set_hover_settings(s.hover_opens_settings.unwrap_or(s.hover_opens_browser));
        ui.set_hover_left(s.hover_opens_browser);
        ui.set_hover_right(s.hover_opens_settings.unwrap_or(s.hover_opens_browser));
        p.set_full_volume(s.full_volume_at_start);
        p.set_close_at_end(s.close_at_end);
        ui.global::<Now>().set_close_at_end(s.close_at_end);
        p.set_close_only_outside(s.close_only_outside);
        p.set_hardware(s.hardware_decoding);
        let at = |all: Vec<(&str, String)>, code: &str| {
            all.iter().position(|l| l.0 == code).unwrap_or(0) as i32
        };
        p.set_audio_language(at(audio_languages(), &s.audio_language));
        p.set_subtitle_language(at(subtitle_languages(), &s.subtitle_language));
        p.set_replaygain(s.replaygain as i32);
        p.set_fullscreen(s.fullscreen);
        p.set_native_wayland(s.native_wayland);
        p.set_single_instance(s.single_instance);
        p.set_theme(ui.global::<Theme>().get_index());
        // (A share is not looked at just to show its name.)
        p.set_download_dir(ss(tilde(&match &s.download_dir {
            Some(d) if smb::is_remote(d) => d.clone(),
            _ => s.save_dir(&s.download_dir),
        })));
        p.set_shader_folder_set(s.shader_folder.is_some());
        p.set_shader_folder(ss(s
            .shader_folder
            .as_deref()
            .map_or_else(|| "Shaders made for mpv, not included".into(), tilde)));
        p.set_script_folder_set(s.script_folder.is_some());
        p.set_script_folder(ss(s.script_folder.as_deref().map_or_else(
            || "VapourSynth's filters in Python (.vpy), run shut in".into(),
            tilde,
        )));
        p.set_preset_folder_set(s.preset_folder.is_some());
        p.set_preset_folder(ss(s
            .preset_folder
            .as_deref()
            .map_or_else(|| "RetroArch's slang shaders, not included".into(), tilde)));
        p.set_exports_set(s.export_dir.is_some());
        p.set_export_dir(ss(match &s.export_dir {
            Some(d) if smb::is_remote(d) || d.is_dir() => tilde(d),
            Some(d) => format!("{} (not there now: beside the video)", tilde(d)),
            None => "Beside the video".into(),
        }));
        p.set_ytdlp(ss(&self.ytdlp));
        p.set_ytdlp_updates(!viddy_core::tools::from_system());
        let gpu = match self.session.gpu() {
            Some(Ok(g)) => format!("\nRIFE on: {g}"),
            Some(Err(why)) => format!("\nRIFE: {why}"),
            None => String::new(),
        };
        ui.global::<About>()
            .set_details(ss(format!("Settings: {}{gpu}", Settings::path().display())));
        self.sync_zoom_pref();
    }

    pub(crate) fn mark_dirty(&mut self) {
        self.session.changed();
    }

    pub(crate) fn set_fullscreen(&mut self, fs: bool) {
        let ui = self.ui();
        let w = ui.window();
        if fs {
            self.remember_window();
            w.set_fullscreen(true);
        } else {
            w.set_fullscreen(false);
            if self.session.settings.maximized {
                w.set_maximized(true);
                ui.set_window_maximized(true);
            } else {
                w.set_size(self.normal_size());
                if let Some((x, y)) = self.saved_place() {
                    w.set_position(slint::PhysicalPosition::new(x, y));
                }
            }
        }
        self.session.settings.fullscreen = fs;
        ui.set_fullscreen(fs);
        self.sync_prefs();
        self.session.changed();
    }

    /// What a key does; what comes of it is said for a moment.
    fn act(&mut self, what: &str, d: i32) {
        let s = &mut self.session;
        let has_video = s.player.state().has_video();
        if !s.player.state().open && !matches!(what, "volume" | "repeat" | "on-top") {
            return;
        }
        let said = match what {
            "volume" => {
                s.set_volume(s.settings.volume + d as f32 * 0.05);
                format!("Volume {:.0} %", s.settings.volume * 100.0)
            }
            "speed" if d == 0 => {
                s.set_speed(1.0);
                "Usual speed".into()
            }
            "speed" => s.step_speed(d),
            "chapter" => s.step_chapter(d),
            "subtitle" => s.step_subtitle(d),
            "subtitles-shown" => s.toggle_subtitles(),
            "subtitle-delay" => {
                s.step_sub_delay(d);
                format!("Subtitles {}", timing(s.sub_delay()))
            }
            "sound" => s.step_sound(),
            "sound-delay" => {
                s.step_audio_delay(d);
                format!("Sound {}", timing(s.audio_delay()))
            }
            "repeat" => s.toggle_repeat(),
            "place" => s.place(),
            "on-top" => self.toggle_on_top(),
            _ if !has_video => return,
            "deinterlace" => s.cycle_deinterlace(),
            "fill" => s.step_fill(d),
            "picture" => {
                if let Some((w, h)) = s.picture_size() {
                    crate::video::take_picture(w, h);
                    self.ui().window().request_redraw();
                }
                return;
            }
            _ => return,
        };
        self.toast(&said, false);
        self.ui().set_toast_above(true);
        self.sync_now();
        self.sync_subs();
        self.sync_look();
    }

    fn toggle_on_top(&mut self) -> String {
        if crate::desktop::on_wayland() {
            return "Wayland lets no window do this itself: use your desktop's window menu".into();
        }
        let ui = self.ui();
        let on = !ui.get_on_top();
        ui.set_on_top(on);
        let how = if on { "stays" } else { "no longer stays" };
        format!("The window {how} on top")
    }

    fn toggle_info(&mut self) {
        let ui = self.ui();
        let g = ui.global::<Info>();
        g.set_shown(!g.get_shown());
        self.asked = None;
        self.sync_info();
    }

    /// The information over the video, while it shows.
    fn sync_info(&mut self) {
        let ui = self.ui();
        let g = ui.global::<Info>();
        if !g.get_shown() {
            return;
        }
        if self.asked.is_none_or(|t| t.elapsed().as_millis() >= 500) {
            self.asked = Some(Instant::now());
            self.session.refresh_details();
        }
        let all = self.session.details();
        if all == self.shown.details {
            return;
        }
        // (The file and its video at the left, the rest at the right.)
        let column = |left: bool| {
            let some = all
                .iter()
                .filter(|s| matches!(s.title, "File" | "Video") == left);
            let some: Vec<InfoSection> = some
                .map(|s| InfoSection {
                    title: s.title.to_uppercase().into(),
                    rows: ModelRc::new(VecModel::from_iter(s.rows.iter().map(|r| InfoRow {
                        name: r.0.into(),
                        value: ss(&r.1),
                    }))),
                })
                .collect();
            ModelRc::new(VecModel::from(some))
        };
        g.set_left(column(true));
        g.set_right(column(false));
        self.shown.details = all;
    }

    pub(crate) fn toast(&mut self, text: &str, error: bool) {
        let ui = self.ui();
        ui.set_toast(ss(text));
        ui.set_toast_error(error);
        ui.set_toast_above(false);
        let long = if error { 7000 } else { 2200 };
        self.toast_until = Some(Instant::now() + Duration::from_millis(long));
    }

    pub fn shutdown(&mut self) {
        self.session.leave();
        self.session.stop_jobs();
    }

    /// Closing stops an export or a download: the first try only says so.
    fn may_close(&mut self) -> bool {
        if self.session.busy() && !self.close_asked {
            self.close_asked = true;
            self.toast(
                "Something is still being saved. Close again to stop it",
                true,
            );
            return false;
        }
        self.remember_window();
        true
    }

    /// Notes the window's size and place, when it has its normal ones.
    pub(crate) fn remember_window(&mut self) {
        let ui = self.ui();
        let w = ui.window();
        let scale = self.system_scale();
        let s = &mut self.session.settings;
        if !s.fullscreen && !w.is_fullscreen() && !w.is_minimized() {
            s.maximized = w.is_maximized();
            if !w.is_maximized() {
                let size = w.size().to_logical(scale);
                s.window_width = size.width.round() as u32;
                s.window_height = size.height.round() as u32;
                // Wayland does not tell where windows are (it reads 0, 0).
                let p = w.position();
                if p.x != 0 || p.y != 0 {
                    (s.window_x, s.window_y) = (Some(p.x), Some(p.y));
                }
            }
        }
    }

    // ---------------------------------------------------- what is playing

    fn tick(&mut self) {
        let now = Instant::now();
        self.window_tick(now);
        self.search_tick();
        let theme = self.ui().global::<Theme>().get_index();
        if self.icon_of != Some(theme) {
            let icon = self.ui().global::<Theme>().get_icon();
            let mut done = false;
            self.with_winit(|w| {
                appicon::put_on(w, &icon);
                done = true;
            });
            if done {
                self.icon_of = Some(theme);
            }
        }
        self.session.save_if_due();
        self.sync_info();
        if self.toast_until.is_some_and(|t| t <= now) {
            self.toast_until = None;
            self.ui().set_toast(ss(""));
        }
    }

    fn poll(&mut self) {
        let jobs = self.session.busy();
        let looking = self.session.address().busy;
        let sizing = self.session.estimating();
        for n in self.session.poll() {
            match n {
                Notice::Toast(t, e) => self.toast(&t, e),
                Notice::Close => {
                    let _ = slint::quit_event_loop();
                }
            }
        }
        self.sync_now();
        self.sync_subs();
        self.sync_look();
        if jobs {
            self.sync_jobs();
        }
        if looking {
            self.sync_address();
        }
        if sizing {
            self.ui()
                .global::<Export>()
                .set_estimate(ss(self.session.estimate_text()));
        }
        // (A shader that failed turns itself off, for one.)
        if self.session.revision() != self.shown.revision {
            self.sync_enhance();
        } else if matches!(self.ui().global::<Panels>().get_shown(), 2 | 6 | 7) {
            self.sync_status();
        }
        if self.session.gpu().is_some() != self.shown.gpu {
            self.shown.gpu = true;
            self.sync_prefs();
            self.sync_enhance();
        }
        let open = self.session.file().map(Path::to_path_buf);
        if open != self.shown.open {
            self.shown.open = open;
            self.relist();
        }
    }

    /// What a button did, said for a moment.
    fn say(&mut self, said: &str) {
        self.sync_now();
        self.toast(said, false)
    }

    fn sync_now(&mut self) {
        let ui = self.ui();
        let n = ui.global::<Now>();
        let s = self.session.player.state();
        n.set_open(s.open);
        n.set_has_video(s.has_video());
        n.set_has_frame(s.of("video").any(|t| t.selected) || (s.open && !s.loaded));
        n.set_state(match (s.open, s.paused || s.ended) {
            (false, _) => 0,
            (_, false) => 1,
            _ => 2,
        });
        n.set_buffering(s.open && (!s.loaded || s.buffering));
        n.set_title(ss(self.session.title()));
        n.set_info(ss(self.session.info()));
        n.set_worked_out(ss(self.session.worked_out()));
        let along = |t: f64| {
            if s.duration > 0.0 {
                (t / s.duration).clamp(0.0, 1.0) as f32
            } else {
                0.0
            }
        };
        n.set_position(along(s.position));
        n.set_duration(s.duration as f32);
        n.set_elapsed(ss(time::clock(s.position)));
        n.set_total(ss(if s.open && s.loaded && s.duration <= 0.0 {
            "live".into()
        } else {
            time::clock(s.duration)
        }));
        n.set_seekable(s.seekable && s.duration > 0.0);
        n.set_a(s.ab.0.map_or(-1.0, along));
        n.set_b(s.ab.1.map_or(-1.0, along));
        n.set_volume(self.session.settings.volume);
        n.set_muted(self.session.settings.muted);
        n.set_repeat(self.session.settings.repeat);
        n.set_repeat_part(self.session.settings.repeat_part);
        n.set_deinterlace(self.session.deinterlace() as i32);
        n.set_filled(self.session.view().fill >= 1.0);
        n.set_speed(self.session.speed() as f32);
        n.set_speed_text(ss(speed_label(self.session.speed())));
        n.set_pitch(self.session.pitch());
        n.set_pitch_text(ss(pitch_label(self.session.pitch())));
        self.sync_disc();
    }

    fn sync_look(&mut self) {
        let ui = self.ui();
        let l = ui.global::<Look>();
        let v = self.session.view();
        l.set_movable(v.movable());
        l.set_inside(v.inside());
        l.set_text(ss(v.label()));
        let t = self.session.three_d();
        l.set_on(t.on);
        l.set_projection(t.projection as i32);
        l.set_layout(t.layout as i32);
        let [first, second] = t.pictures();
        l.set_first_eye(ss(first));
        l.set_second_eye(ss(second));
        l.set_second(t.second);
        l.set_squeezed(t.squeezed);
    }

    fn sync_subs(&mut self) {
        let ui = self.ui();
        let g = ui.global::<Subs>();
        let s = &self.session;
        // (Looks at the disk: only while the panel is up, or as tracks come
        // and go.)
        let current = s.subtitle().map_or(-1, |i| i as i32);
        if ui.global::<Panels>().get_shown() == 1 || current != g.get_current() {
            let subs: Vec<String> = s.subtitles().into_iter().map(|x| x.0).collect();
            if subs != self.shown.subs {
                g.set_items(list(&subs));
                self.shown.subs = subs;
            }
        }
        g.set_current(current);
        let sounds = s.sounds();
        if sounds != self.shown.sounds {
            g.set_sounds(list(&sounds));
            self.shown.sounds = sounds;
        }
        g.set_sound(s.sound().map_or(-1, |i| i as i32));
        g.set_delay(ss(format!("{:.1} s", s.sub_delay())));
        g.set_sound_delay(ss(format!("{:.2} s", s.audio_delay())));
        g.set_size(ss(format!("{:.0} %", s.settings.subtitle_size * 100.0)));
    }

    fn enhance(&mut self, f: impl FnOnce(&mut enhance::Enhancements)) {
        self.session.enhance(f);
        self.sync_enhance();
        self.sync_now();
    }

    fn tell_refresh_rate(&mut self) {
        let mut hz = None;
        self.with_winit(|w| {
            hz = w
                .current_monitor()
                .and_then(|m| m.refresh_rate_millihertz())
        });
        let hz = hz.map_or(60.0, |h| h as f64 / 1000.0);
        self.session.player.set_refresh_rate(hz);
    }

    /// So does the picture while it is moved about.
    fn move_in_step(&mut self) {
        if !self.session.player.moving() {
            self.tell_refresh_rate();
        }
    }

    fn sync_enhance(&mut self) {
        self.shown.revision = self.session.revision();
        let ui = self.ui();
        let g = ui.global::<Enhance>();
        let e = self.session.settings.enhancements;
        g.set_enabled(e.enabled);
        g.set_eq_on(e.eq_on);
        g.set_effects_on(e.enabled && e.effects_on());
        g.set_motion_on(e.enabled && e.interpolation != Interpolation::Off);
        g.set_shaders_on(e.enabled && e.shaders_on());
        g.set_any_shader(e.shaders_on());
        let rest = enhance::Enhancements::default();
        let effects: Vec<Effect> = SLIDERS
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let v = e.get(s.0);
                Effect {
                    id: ss(s.0),
                    label: ss(s.1),
                    value: slider_at(i, v),
                    rest: slider_at(i, rest.get(s.0)),
                    text: ss(enhance::value_label(s.0, v)),
                    step: slider_step(i),
                    on: v != rest.get(s.0),
                    tab: s.4 as i32,
                    band: enhance::band(s.0).is_some(),
                }
            })
            .collect();
        if let Some(m) = renewed(g.get_effects(), effects) {
            g.set_effects(m);
        }
        let (family, version) = e.upscaler.place();
        let looks = enhance::Look::ALL.map(|l| e.look(l)).to_vec();
        if let Some(m) = renewed(g.get_looks_on(), looks) {
            g.set_looks_on(m);
        }
        let groups = self.session.shader_groups().map(|x| ShaderGroup {
            label: ss(x.label),
            on: x.on,
            detail: ss(x.detail),
        });
        if let Some(m) = renewed(g.get_shader_groups(), groups.to_vec()) {
            g.set_shader_groups(m);
        }
        g.set_lined(e.lined());
        g.set_crt(e.crt);
        let lines = LOOK_LINES.iter().position(|n| *n == e.look_lines);
        g.set_look_lines(lines.map_or(-1, |i| i as i32));
        g.set_curved(e.curved);
        let shaders: Vec<ShaderChoice> = self
            .session
            .shader_rows()
            .into_iter()
            .map(|s| ShaderChoice {
                name: ss(s.name),
                order: s.order as i32,
                enabled: s.enabled,
            })
            .collect();
        if let Some(m) = renewed(g.get_shaders(), shaders) {
            g.set_shaders(m);
        }
        g.set_shader_note(ss(self.session.shader_note()));
        g.set_shader_folder_set(self.session.settings.shader_folder.is_some());
        let presets: Vec<PresetRow> = self
            .session
            .preset_rows()
            .into_iter()
            .map(|(r, on)| PresetRow {
                name: ss(r.name),
                folder: r.folder,
                on,
            })
            .collect();
        if let Some(m) = renewed(g.get_presets(), presets) {
            g.set_presets(m);
        }
        let scripts = self.session.script_rows().into_iter();
        let scripts: Vec<PresetRow> = scripts
            .map(|(name, on)| PresetRow {
                name: ss(name),
                folder: false,
                on,
            })
            .collect();
        if let Some(m) = renewed(g.get_scripts(), scripts) {
            g.set_scripts(m);
        }
        g.set_script_note(ss(self.session.script_note()));
        g.set_script_folder_set(self.session.settings.script_folder.is_some());
        g.set_preset_note(ss(self.session.preset_note()));
        g.set_presets_at(ss(self.session.presets_at().trim_end_matches('/')));
        g.set_presets_search(ss(self.session.presets_search()));
        g.set_preset_folder_set(self.session.settings.preset_folder.is_some());
        g.set_upscaler(family as i32);
        g.set_upscaler_version(version as i32);
        g.set_upscaler_sized(e.upscaler.on());
        g.set_upscale_height(self.session.upscale_height_index() as i32);
        g.set_interpolation(e.interpolation as i32);
        g.set_factor(e.factor as i32);
        g.set_full(e.rife_full);
        g.set_height(self.session.interpolation_height_index() as i32);
        g.set_ivtc(e.ivtc);
        g.set_rotation((e.rotate / 90) as i32);
        g.set_flip_h(e.flip_h);
        g.set_flip_v(e.flip_v);
        g.set_aspect(e.aspect as i32);
        g.set_auto_crop(e.auto_crop);
        g.set_tone_curve(e.tone_curve as i32);
        g.set_peak_detect(e.peak_detect);
        self.sync_status();
    }

    /// The part of it that changes with the video, and by itself.
    fn sync_status(&self) {
        use slint::Model;
        let ui = self.ui();
        let g = ui.global::<Enhance>();
        let choices = |c: Vec<viddy_player::session::Choice>| {
            ModelRc::new(VecModel::from(
                c.into_iter()
                    .map(|c| Choice {
                        label: ss(c.label),
                        detail: ss(c.detail),
                        enabled: c.enabled,
                        versions: ModelRc::new(VecModel::from(
                            c.versions.into_iter().map(ss).collect::<Vec<_>>(),
                        )),
                    })
                    .collect::<Vec<_>>(),
            ))
        };
        let same = |old: ModelRc<Choice>, new: &[viddy_player::session::Choice]| {
            old.row_count() == new.len()
                && old
                    .iter()
                    .zip(new)
                    .all(|(a, b)| a.detail == b.detail.as_str() && a.enabled == b.enabled)
        };
        let upscalers = self.session.upscalers();
        if !same(g.get_upscalers(), &upscalers) {
            g.set_upscalers(choices(upscalers));
        }
        let interpolations = self.session.interpolations();
        if !same(g.get_interpolations(), &interpolations) {
            g.set_interpolations(choices(interpolations));
        }
        g.set_motion_status(ss(self.session.motion_status()));
        g.set_upscale_status(ss(self.session.upscale_status()));
        g.set_crop_note(ss(self.session.bars_note()));
        g.set_hdr_note(ss(self.session.hdr_note()));
    }

    fn sync_jobs(&mut self) {
        let rows: Vec<JobRow> = self
            .session
            .jobs()
            .iter()
            .map(|j| JobRow {
                id: j.id,
                title: ss(&j.title),
                text: ss(&j.text),
                fraction: j.fraction,
                state: match j.state {
                    JobState::Running => 0,
                    JobState::Done => 1,
                    JobState::Failed => 2,
                },
            })
            .collect();
        use slint::Model;
        let g = self.ui().global::<Jobs>().get_rows();
        if g.row_count() == rows.len() && !rows.is_empty() {
            for (i, r) in rows.into_iter().enumerate() {
                g.set_row_data(i, r);
            }
        } else {
            self.ui()
                .global::<Jobs>()
                .set_rows(ModelRc::new(VecModel::from(rows)));
        }
    }
}

/// The formats picked in the address dialog.
fn picks(d: &Address) -> (Option<usize>, Option<usize>) {
    (
        usize::try_from(d.get_video()).ok(),
        usize::try_from(d.get_sound()).ok(),
    )
}

fn open_page(url: &str) {
    if let Err(e) = std::process::Command::new("xdg-open").arg(url).spawn() {
        log::warn!("could not open {url}: {e}");
    }
}

/// "0.30 s later".
fn timing(delay: f64) -> String {
    match delay {
        d if d.abs() < 0.001 => "in time".into(),
        d if d > 0.0 => format!("{d:.2} s later"),
        d => format!("{:.2} s earlier", -d),
    }
}

/// Pointer moves and presses, before any element sees them, and what Slint
/// does not tell of: the window moving, files dropped on it.
fn watch_window(ui: &MainWindow) {
    use slint::winit_030::winit::event::{ElementState, MouseButton, WindowEvent};
    use slint::winit_030::winit::keyboard::{Key, KeyCode, ModifiersState, PhysicalKey};
    use slint::winit_030::{EventResult, WinitWindowAccessor};
    let weak = ui.as_weak();
    let mut cursor = (0.0f32, 0.0f32);
    let mut modifiers = ModifiersState::empty();
    ui.window().on_winit_window_event(move |w, e| {
        // (Slint's scale: the system's times the zoom.)
        let s = w.scale_factor();
        let Some(ui) = weak.upgrade() else {
            return EventResult::Propagate;
        };
        if matches!(
            e,
            WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
                | WindowEvent::Touch(_)
                | WindowEvent::Resized(_)
                | WindowEvent::Focused(_)
        ) {
            crate::video::note_input();
        }
        match e {
            WindowEvent::CursorMoved { position, .. } => {
                cursor = (position.x as f32 / s, position.y as f32 / s);
                CURSOR.with(|c| c.set(cursor));
                ui.invoke_pointer_moved(cursor.0, cursor.1);
            }
            WindowEvent::CursorLeft { .. } => ui.invoke_pointer_left(),
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button,
                ..
            } => {
                // A mouse: lists no longer scroll by dragging.
                ui.global::<Theme>().set_finger(false);
                ui.invoke_pointer_pressed(cursor.0, cursor.1);
                // Its side buttons: Back and Forward in the file browser.
                if ui.get_left_pos() > 0.0 {
                    let b = ui.global::<Browser>();
                    match button {
                        MouseButton::Back => b.invoke_back(),
                        MouseButton::Forward => b.invoke_forward(),
                        _ => {}
                    }
                }
            }
            WindowEvent::MouseWheel { .. } => {
                ui.global::<Theme>().set_finger(false);
            }
            WindowEvent::Touch(t) => {
                // While fingers are in use, lists scroll by dragging. Set
                // before Slint sees the touch.
                ui.global::<Theme>().set_finger(true);
                if t.phase == slint::winit_030::winit::event::TouchPhase::Started {
                    ui.invoke_pointer_pressed(t.location.x as f32 / s, t.location.y as f32 / s);
                }
            }
            WindowEvent::Moved(_) | WindowEvent::Resized(_) => window::window_changed(),
            WindowEvent::ScaleFactorChanged { .. } => {
                // The system's scale changed (another screen, or its
                // settings): the zoom goes on top once Slint has taken it.
                let weak = weak.clone();
                slint::Timer::single_shot(Duration::ZERO, move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.invoke_rescaled();
                    }
                });
            }
            WindowEvent::ModifiersChanged(m) => modifiers = m.state(),
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && modifiers.control_key()
                    && !modifiers.alt_key() =>
            {
                // Zoom: Ctrl+plus, Ctrl+minus, Ctrl+0 (here, so they work
                // whatever has the keyboard focus).
                let d = match (&event.logical_key, event.physical_key) {
                    (_, PhysicalKey::Code(KeyCode::NumpadAdd)) => Some(1),
                    (_, PhysicalKey::Code(KeyCode::NumpadSubtract)) => Some(-1),
                    (_, PhysicalKey::Code(KeyCode::Numpad0)) => Some(0),
                    (Key::Character(c), _) => match c.as_str() {
                        "+" | "=" => Some(1),
                        "-" | "_" => Some(-1),
                        "0" => Some(0),
                        _ => None,
                    },
                    _ => None,
                };
                // (Where a plus needs Shift, Ctrl with the same key alone zooms.)
                if let Some(d @ (1 | -1)) = d.filter(|_| modifiers.shift_key()) {
                    ui.invoke_act("sound-delay".into(), d);
                    return EventResult::PreventDefault;
                }
                if let Some(d) = d {
                    ui.invoke_zoom_by(d);
                    return EventResult::PreventDefault;
                }
            }
            WindowEvent::DroppedFile(path) => {
                let path = path.clone();
                run_with_app(move |a| a.open_external(&smb::from_outside(&path)));
            }
            _ => {}
        }
        EventResult::Propagate
    });
}
