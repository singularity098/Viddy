//! The file browser: the folder shown, its history, filter and search.

use crate::app::{ss, with_app, App};
use crate::{Browser, Crumb, FileItem, Suggestion, VideoDir};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use viddy_core::browse::{self, Entry};
use viddy_core::disc;
use viddy_core::formats::Kind;
use viddy_core::process::Cancel;
use viddy_core::{smb, time};

const SEARCH_LIMIT: usize = 2000;

#[derive(Default)]
pub(crate) struct Files {
    pub(crate) dir: PathBuf,
    /// Ctrl+F is on its way home: what is typed meanwhile is kept.
    finding: bool,
    /// The file last opened from the search results: the browser goes to its
    /// folder once the search is cleared.
    found_open: Option<PathBuf>,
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
    /// Counts what was asked of network shares: only the last is waited for.
    asked: u32,
    /// The same for what is suggested to finish a typed path.
    suggested: u32,
}

/// How a folder is come to.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    /// A new one in the history.
    On,
    /// To this one in the history.
    Through(usize),
    /// It is the one shown, read anew.
    Again,
}

/// What was found at a path on a network share.
pub(crate) enum There {
    Folder(Vec<Entry>),
    /// A file, or a disc copied into a folder.
    File,
}

/// Where the user's own folder is.
pub(crate) fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// A path with the home folder as "~", on a network share as its address.
pub(crate) fn tilde(p: &Path) -> String {
    if let Some(u) = smb::url_of(p) {
        return u;
    }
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
    /// Finds out what is at a path on a network share, which is mounted for
    /// it: in the background, as a server may take its time. Then `then`
    /// gets the path to read it by, unless something else was asked for in
    /// the meantime.
    pub(crate) fn reach(
        &mut self,
        path: &Path,
        then: impl FnOnce(&mut App, PathBuf, There) + Send + 'static,
    ) {
        self.files.asked += 1;
        let (asked, path) = (self.files.asked, path.to_path_buf());
        self.set_status(&format!("Opening {}…", tilde(&path)), false);
        let all = self.session.settings.show_all_files;
        std::thread::spawn(move || {
            let r = smb::local(&path).and_then(|at| {
                let there = if at.metadata()?.is_file() || disc::is_folder(&at) {
                    There::File
                } else {
                    There::Folder(browse::list(&at, all)?)
                };
                Ok((at, there))
            });
            with_app(move |a| {
                if a.files.asked != asked {
                    return;
                }
                match r {
                    Ok((at, there)) => {
                        smb::opened(&at);
                        a.relist();
                        then(a, at, there);
                    }
                    Err(e) => {
                        a.somewhere();
                        let why = format!("{e:#}");
                        a.set_status(&why, true);
                        // (Settings, say, may be in front of the browser.)
                        a.toast(&why, true);
                    }
                }
            });
        });
    }

    /// Should nothing be shown yet (the first folder is on a share that
    /// can't be reached), a folder of this computer.
    fn somewhere(&mut self) {
        if self.files.dir.as_os_str().is_empty() {
            let d = self.session.settings.local_dir();
            self.navigate(&d);
        }
    }

    /// Shows a folder.
    pub(crate) fn navigate(&mut self, dir: &Path) {
        self.go_to(dir, Way::On);
    }

    /// Ctrl+F: the home folder, ready for a search of it.
    pub(crate) fn find(&mut self) {
        self.files.found_open = None;
        self.ui().global::<Browser>().set_search(ss(""));
        self.set_search("");
        let home = self.session.settings.home_dir();
        self.navigate(&home);
        // (A share has yet to answer.)
        self.files.finding = smb::is_remote(&home);
    }

    fn go_to(&mut self, dir: &Path, way: Way) {
        self.files.finding = false;
        if smb::is_remote(dir) {
            self.reach(dir, move |a, at, there| match there {
                There::Folder(entries) => a.show_folder(&at, entries, way),
                There::File => a.open_external(&at),
            });
            return;
        }
        match browse::list(dir, self.session.settings.show_all_files) {
            Ok(e) => self.show_folder(dir, e, way),
            // (One that is shown stays as it was.)
            Err(_) if way == Way::Again => self.relist(),
            Err(e) => self.set_status(&format!("{}: {e}", tilde(dir)), true),
        }
    }

    fn show_folder(&mut self, dir: &Path, entries: Vec<Entry>, way: Way) {
        // (What is asked of a share still is no longer wanted.)
        self.files.asked += 1;
        if way == Way::Again {
            if !self.files.in_results && self.files.dir == dir {
                self.files.entries = entries;
            }
            self.relist();
            return;
        }
        self.end_search();
        self.files.found_open = None;
        let f = &mut self.files;
        let from = std::mem::replace(&mut f.dir, dir.to_path_buf());
        match way {
            Way::Through(i) => f.at = i,
            _ if f.history.get(f.at).map(PathBuf::as_path) != Some(dir) => {
                f.history.truncate(f.at + 1);
                f.history.push(dir.to_path_buf());
                f.at = f.history.len() - 1;
            }
            _ => {}
        }
        f.entries = entries;
        f.filter.clear();
        let typed = std::mem::take(&mut f.search);
        let typed = if std::mem::take(&mut f.finding) {
            typed
        } else {
            String::new()
        };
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
        if typed.is_empty() {
            b.set_search(ss(""));
        }
        b.set_selected(sel.map_or(-1, |i| i as i32));
        b.set_folder_serial(b.get_folder_serial() + 1);
        self.sync_dirs();
        if !typed.is_empty() {
            self.set_search(&typed);
        }
    }

    pub(crate) fn refresh(&mut self) {
        let dir = self.files.dir.clone();
        self.go_to(&dir, Way::Again);
    }

    /// The folder above, none for a disk's top or a share's.
    fn above(&self) -> Option<&Path> {
        let url = smb::url_of(&self.files.dir).and_then(|u| smb::Url::parse(&u));
        match url {
            Some(u) if u.is_top() => None,
            _ => self.files.dir.parent(),
        }
    }

    pub(crate) fn go_up(&mut self) {
        if let Some(p) = self.above().map(Path::to_path_buf) {
            self.navigate(&p);
        }
    }

    pub(crate) fn go_history(&mut self, d: i32) {
        let to = self.files.at as i32 + d;
        let Ok(to) = usize::try_from(to) else { return };
        if let Some(p) = self.files.history.get(to).cloned() {
            self.go_to(&p, Way::Through(to));
        }
    }

    pub(crate) fn go(&mut self, typed: &str) {
        let p = browse::typed_path(typed, home().as_deref());
        if !smb::is_remote(&p) && p.is_file() {
            self.open_external(&p);
        } else {
            self.navigate(&p);
        }
    }

    /// Offers how the path being typed can be finished.
    pub(crate) fn suggest(&mut self, typed: &str) {
        self.files.suggested += 1;
        let (asked, typed) = (self.files.suggested, typed.to_string());
        let all = self.session.settings.show_all_files;
        // (A share can take a while to answer.)
        std::thread::spawn(move || {
            let found = browse::completions(&typed, home().as_deref(), all, 8);
            with_app(move |a| {
                if a.files.suggested == asked {
                    let found: Vec<_> = found
                        .iter()
                        .map(|s| Suggestion {
                            text: ss(s),
                            folder: s.ends_with('/'),
                        })
                        .collect();
                    let found = ModelRc::new(VecModel::from(found));
                    a.ui().global::<Browser>().set_suggestions(found);
                }
            });
        });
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
        // (On a share, whether it is a disc shows once it is reached.)
        if e.kind == Kind::Folder && (smb::is_remote(&e.path) || !disc::is_folder(&e.path)) {
            self.navigate(&e.path);
        } else {
            if self.files.in_results {
                self.files.found_open = Some(e.path.clone());
            }
            self.play_any(&e.path);
            let ui = self.ui();
            if ui.get_left_pos() > 0.0 {
                ui.invoke_close_left();
            }
        }
    }

    /// Opens the folder of a file, with the file selected.
    pub(crate) fn reveal(&mut self, file: &Path) {
        if file.parent() != Some(&self.files.dir) || self.files.in_results {
            self.show_file(file);
        } else {
            self.select(file);
        }
    }

    /// Lists the folder of `file`, anew if need be, and selects it.
    fn show_file(&mut self, file: &Path) {
        let Some(dir) = file.parent() else { return };
        if smb::is_remote(dir) {
            let file = file.to_path_buf();
            self.reach(dir, move |a, at, there| {
                if let There::Folder(entries) = there {
                    a.show_folder(&at, entries, Way::On);
                    a.select(&file);
                }
            });
            return;
        }
        self.navigate(dir);
        self.select(file);
    }

    fn select(&mut self, file: &Path) {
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
            match self.files.found_open.take() {
                Some(file) => self.show_file(&file),
                None => self.refresh(),
            }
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
        let status = if f.in_results && f.entries.len() >= SEARCH_LIMIT {
            format!("The first {SEARCH_LIMIT} found")
        } else {
            String::new()
        };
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
        let remote = smb::is_remote(&f.dir);
        let crumbs: Vec<Crumb> = browse::crumbs(&f.dir, home().as_deref())
            .into_iter()
            .enumerate()
            .map(|(i, c)| Crumb {
                // (The root is a "/" of its own.)
                sep: i > 1 || (i == 1 && (remote || f.dir.starts_with(home().unwrap_or_default()))),
                label: ss(&c.label),
                path: ss(c.path.to_string_lossy()),
            })
            .collect();
        b.set_crumbs(ModelRc::new(VecModel::from(crumbs)));
        b.set_can_back(f.at > 0);
        b.set_can_forward(f.at + 1 < f.history.len());
        b.set_can_up(self.above().is_some());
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
        let current = browse::place_in(here, &s.video_dirs);
        let dirs: Vec<VideoDir> = s
            .video_dirs
            .iter()
            .enumerate()
            .map(|(i, d)| VideoDir {
                label: ss(folder_name(d)),
                path: ss(tilde(d)),
                home: i == s.home,
                remote: smb::is_remote(d),
                current: Some(i) == current,
                ..Default::default()
            })
            .collect();
        self.pills.borrow_mut().set(dirs.clone());
        let dirs = ModelRc::new(VecModel::from(dirs));
        let ui = self.ui();
        let place = browse::root_of(here, &s.video_dirs).map(folder_name);
        ui.global::<Browser>()
            .set_search_place(ss(place.unwrap_or_default()));
        let p = ui.global::<crate::Prefs>();
        p.set_video_dirs(dirs);
        p.set_browser_dir(ss(tilde(here)));
    }

    pub(crate) fn add_video_dir(&mut self, d: PathBuf) {
        if smb::is_remote(&d) {
            // Kept as its address: where it is mounted changes.
            self.reach(&d, |a, at, there| match there {
                There::Folder(_) => {
                    a.keep_video_dir(smb::url_of(&at).map_or(at, PathBuf::from));
                }
                There::File => a.toast(&format!("{} is not a folder", tilde(&at)), true),
            });
        } else if d.is_dir() {
            self.keep_video_dir(d);
        } else {
            self.toast(&format!("{} is not a folder", tilde(&d)), true);
        }
    }

    fn keep_video_dir(&mut self, d: PathBuf) {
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
