//! The file browser: the folder shown, its history, filter and search.

use crate::app::{ss, App};
use crate::{Browser, Crumb, FileItem, VideoDir};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use viddy_core::browse::{self, Entry};
use viddy_core::disc;
use viddy_core::formats::Kind;
use viddy_core::process::Cancel;
use viddy_core::time;

const SEARCH_LIMIT: usize = 2000;

#[derive(Default)]
pub(crate) struct Files {
    pub(crate) dir: PathBuf,
    entries: Vec<Entry>,
    /// Indices into `entries` that pass the filter, as listed.
    shown: Vec<usize>,
    filter: String,
    history: Vec<PathBuf>,
    at: usize,
    search: String,
    /// When the search starts: shortly after typing stops.
    due: Option<Instant>,
    looking: Option<(Cancel, Receiver<Entry>)>,
    in_results: bool,
    /// The folder searched: the video folder `dir` is in, else `dir`.
    top: PathBuf,
}

/// Where the user's own folder is.
pub(crate) fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// A path with the home folder as "~".
pub(crate) fn tilde(p: &Path) -> String {
    match home().and_then(|h| p.strip_prefix(h).ok().map(PathBuf::from)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => p.display().to_string(),
    }
}

/// A folder as it is named on its button.
fn folder_name(d: &Path) -> String {
    d.file_name()
        .map_or("/".into(), |n| n.to_string_lossy().into_owned())
}

impl App {
    /// Shows a folder. False when it can't be read.
    pub(crate) fn navigate(&mut self, dir: &Path, push: bool) -> bool {
        let entries = match browse::list(dir, self.session.settings.show_all_files) {
            Ok(e) => e,
            Err(e) => {
                self.set_status(&format!("{}: {e}", tilde(dir)), true);
                return false;
            }
        };
        self.end_search();
        let f = &mut self.files;
        let from = std::mem::replace(&mut f.dir, dir.to_path_buf());
        if push && f.history.get(f.at).map(PathBuf::as_path) != Some(dir) {
            f.history.truncate(f.at + 1);
            f.history.push(dir.to_path_buf());
            f.at = f.history.len() - 1;
        }
        f.entries = entries;
        f.filter.clear();
        f.search.clear();
        self.relist();
        // Coming up out of a folder: select the folder we left.
        let sel = self
            .files
            .shown
            .iter()
            .position(|&i| from.starts_with(&self.files.entries[i].path));
        let ui = self.ui();
        let b = ui.global::<Browser>();
        b.set_filter(ss(""));
        b.set_search(ss(""));
        b.set_selected(sel.map_or(-1, |i| i as i32));
        b.set_folder_serial(b.get_folder_serial() + 1);
        self.sync_dirs();
        true
    }

    pub(crate) fn refresh(&mut self) {
        let dir = self.files.dir.clone();
        if let Ok(e) = browse::list(&dir, self.session.settings.show_all_files) {
            if !self.files.in_results {
                self.files.entries = e;
            }
        }
        self.relist();
    }

    pub(crate) fn go_up(&mut self) {
        if let Some(p) = self.files.dir.parent().map(Path::to_path_buf) {
            self.navigate(&p, true);
        }
    }

    pub(crate) fn go_history(&mut self, d: i32) {
        let to = self.files.at as i32 + d;
        if let Some(p) = usize::try_from(to)
            .ok()
            .and_then(|i| self.files.history.get(i).cloned())
        {
            if self.navigate(&p, false) {
                self.files.at = to as usize;
                self.relist();
            }
        }
    }

    pub(crate) fn go(&mut self, typed: &str) {
        let p = browse::typed_path(typed, home().as_deref());
        if p.is_file() {
            self.open_external(&p);
        } else {
            self.navigate(&p, true);
        }
    }

    pub(crate) fn set_filter(&mut self, t: &str) {
        self.files.filter = t.to_string();
        self.relist();
        let first = if t.is_empty() || self.files.shown.is_empty() {
            -1
        } else {
            0
        };
        self.ui().global::<Browser>().set_selected(first);
    }

    pub(crate) fn activate(&mut self, i: i32) {
        let Some(e) = self
            .files
            .shown
            .get(i.max(0) as usize)
            .map(|&i| self.files.entries[i].clone())
        else {
            return;
        };
        if e.kind == Kind::Folder && !disc::is_folder(&e.path) {
            self.navigate(&e.path, true);
        } else {
            self.play_any(&e.path);
            let ui = self.ui();
            if ui.get_left_pos() > 0.0 {
                ui.invoke_close_left();
            }
        }
    }

    /// Opens the folder of a file, with the file selected.
    pub(crate) fn reveal(&mut self, file: &Path) {
        let Some(dir) = file.parent() else { return };
        if dir != self.files.dir || self.files.in_results {
            self.navigate(dir, true);
        }
        if let Some(i) = self
            .files
            .shown
            .iter()
            .position(|&i| self.files.entries[i].path == file)
        {
            let ui = self.ui();
            let b = ui.global::<Browser>();
            b.set_selected(i as i32);
            b.set_folder_serial(b.get_folder_serial() + 1);
        }
    }

    // ------------------------------------------------------------ search

    pub(crate) fn set_search(&mut self, t: &str) {
        self.files.search = t.trim().to_string();
        if self.files.search.is_empty() {
            self.end_search();
            self.refresh();
        } else {
            self.files.due = Some(Instant::now() + Duration::from_millis(250));
        }
    }

    fn end_search(&mut self) {
        self.files.due = None;
        self.files.in_results = false;
        if let Some((c, _)) = self.files.looking.take() {
            c.cancel();
        }
    }

    /// Starts a search that is due, and takes in what one has found.
    pub(crate) fn search_tick(&mut self) {
        if self.files.due.is_some_and(|t| t <= Instant::now()) {
            self.end_search();
            self.files.in_results = true;
            self.files.entries.clear();
            let (tx, rx) = channel();
            let cancel = Cancel::default();
            self.files.looking = Some((cancel.clone(), rx));
            let top = browse::root_of(&self.files.dir, &self.session.settings.video_dirs)
                .unwrap_or(&self.files.dir)
                .to_path_buf();
            self.files.top = top.clone();
            let words = self.files.search.clone();
            std::thread::spawn(move || {
                browse::search(&top, &words, SEARCH_LIMIT, &cancel, |e| {
                    let _ = tx.send(e);
                });
            });
            self.relist();
        }
        let Some((_, rx)) = &self.files.looking else {
            return;
        };
        let mut new = false;
        let over = loop {
            match rx.try_recv() {
                Ok(e) => {
                    self.files.entries.push(e);
                    new = true;
                }
                Err(e) => break e == std::sync::mpsc::TryRecvError::Disconnected,
            }
        };
        if over {
            self.files.looking = None;
        }
        if new || over {
            self.relist();
        }
    }

    // ----------------------------------------------------------- showing

    pub(crate) fn relist(&mut self) {
        let f = &mut self.files;
        let words: Vec<String> = f.filter.split_whitespace().map(str::to_lowercase).collect();
        f.shown = (0..f.entries.len())
            .filter(|&i| {
                let n = f.entries[i].name.to_lowercase();
                words.iter().all(|w| n.contains(w))
            })
            .collect();
        let playing = self.session.file().map(Path::to_path_buf);
        let f = &self.files;
        let items: Vec<FileItem> = f
            .shown
            .iter()
            .map(|&i| {
                let e = &f.entries[i];
                let (stem, ext) = match e.name.rfind('.') {
                    Some(dot) if dot > 0 && e.kind != Kind::Folder => e.name.split_at(dot),
                    _ => (e.name.as_str(), ""),
                };
                let detail = if f.in_results {
                    e.path
                        .parent()
                        .and_then(|p| p.strip_prefix(&f.top).ok())
                        .map(|p| p.display().to_string())
                        .unwrap_or_default()
                } else if e.kind == Kind::Folder {
                    String::new()
                } else {
                    time::size(e.size)
                };
                FileItem {
                    stem: ss(stem),
                    ext: ss(ext),
                    kind: match e.kind {
                        Kind::Folder => 0,
                        Kind::Video => 1,
                        Kind::Audio => 2,
                        Kind::Subtitle => 3,
                        Kind::Other => 4,
                    },
                    detail: ss(detail),
                    playing: playing.as_deref() == Some(&e.path),
                }
            })
            .collect();
        let dirs = items.iter().filter(|i| i.kind == 0).count();
        let files = items.len() - dirs;
        let mut parts = Vec::new();
        let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
        if dirs > 0 {
            parts.push(count(dirs, "folder"));
        }
        if files > 0 {
            parts.push(count(files, "file"));
        }
        let mut status = parts.join(" · ");
        if f.in_results {
            status = if f.looking.is_some() {
                format!("Searching… {status}")
            } else {
                match browse::root_of(&f.dir, &self.session.settings.video_dirs) {
                    Some(top) => format!("{status} found in {}", folder_name(top)),
                    None => format!("{status} found below this folder"),
                }
            };
            if f.entries.len() >= SEARCH_LIMIT {
                status += &format!(" (the first {SEARCH_LIMIT})");
            }
        }
        let ui = self.ui();
        let b = ui.global::<Browser>();
        b.set_items(ModelRc::new(VecModel::from(items)));
        b.set_in_results(f.in_results);
        b.set_searching(f.looking.is_some());
        b.set_path(ss(tilde(&f.dir)));
        b.set_title(ss(f
            .dir
            .file_name()
            .map_or("/".into(), |n| n.to_string_lossy())));
        let crumbs: Vec<Crumb> = browse::crumbs(&f.dir, home().as_deref())
            .into_iter()
            .enumerate()
            .map(|(i, c)| Crumb {
                // (The root is a "/" of its own.)
                sep: i > 1 || (i == 1 && f.dir.starts_with(home().unwrap_or_default())),
                label: ss(&c.label),
                path: ss(c.path.to_string_lossy()),
            })
            .collect();
        b.set_crumbs(ModelRc::new(VecModel::from(crumbs)));
        b.set_can_back(f.at > 0);
        b.set_can_forward(f.at + 1 < f.history.len());
        b.set_can_up(f.dir.parent().is_some());
        self.set_status(&status, false);
    }

    pub(crate) fn set_status(&self, text: &str, error: bool) {
        let ui = self.ui();
        let b = ui.global::<Browser>();
        b.set_status(ss(text));
        b.set_status_error(error);
    }

    /// The video folders, in the browser and the settings.
    pub(crate) fn sync_dirs(&self) {
        let s = &self.session.settings;
        let here = &self.files.dir;
        // The deepest of them that the folder shown is in.
        let current = s
            .video_dirs
            .iter()
            .enumerate()
            .filter(|(_, d)| here.starts_with(d))
            .max_by_key(|(_, d)| d.components().count())
            .map(|(i, _)| i);
        let dirs: Vec<VideoDir> = s
            .video_dirs
            .iter()
            .enumerate()
            .map(|(i, d)| VideoDir {
                label: ss(folder_name(d)),
                path: ss(tilde(d)),
                home: i == s.home,
                current: Some(i) == current,
            })
            .collect();
        let dirs = ModelRc::new(VecModel::from(dirs));
        let ui = self.ui();
        ui.global::<Browser>().set_dirs(dirs.clone());
        let place = browse::root_of(here, &s.video_dirs).map(folder_name);
        ui.global::<Browser>()
            .set_search_place(ss(place.unwrap_or_default()));
        let p = ui.global::<crate::Prefs>();
        p.set_video_dirs(dirs);
        p.set_browser_dir(ss(tilde(here)));
    }

    pub(crate) fn add_video_dir(&mut self, d: PathBuf) {
        if !d.is_dir() {
            self.toast(&format!("{} is not a folder", tilde(&d)), true);
            return;
        }
        let dirs = &mut self.session.settings.video_dirs;
        if !dirs.contains(&d) {
            dirs.push(d);
            self.session.changed();
        }
        self.sync_dirs();
    }

    pub(crate) fn remove_video_dir(&mut self, i: i32) {
        self.session.remove_video_dir(i.max(0) as usize);
        self.sync_dirs();
    }

    pub(crate) fn move_video_dir(&mut self, i: i32, d: i32) {
        self.session.move_video_dir(i.max(0) as usize, d);
        self.sync_dirs();
    }
}
