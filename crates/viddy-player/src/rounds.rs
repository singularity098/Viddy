//! A/B repeat without a pause. mpv's own goes back to A by decoding from
//! the last whole picture before it, which takes a moment each time (long
//! before A, a long one). Here mpv is given a timeline of the part from A to
//! B over and over instead, and decodes ahead of what it shows, so the next
//! round is ready when this one ends.
//!
//! Only files are played like this, and only where a container tells its
//! whole pictures' places; all else is repeated by mpv.

use crate::{mpv, Player, Track};
use std::time::Duration;

/// How long the timeline is, about: after it, it starts anew.
const LENGTH: f64 = 1800.0;
const MOST_ROUNDS: f64 = 1000.0;

/// The memory for pictures decoded ahead.
const AHEAD: &str = if cfg!(target_os = "android") {
    "256MiB"
} else {
    "1GiB"
};

/// Containers without an index: seeking in them is a guess, which the
/// timeline (unlike a seek by the player) does not mend. It would start with
/// pictures missing.
const GUESSED: [&str; 10] = [
    "mpegts",
    "mpeg",
    "mpegvideo",
    "h264",
    "hevc",
    "vvc",
    "obu",
    "m4v",
    "dv",
    "hls",
];

/// The part repeated, and the round shown.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Rounds {
    a: f64,
    len: f64,
    /// Where the round shown starts on the timeline.
    round: f64,
}

impl Rounds {
    /// Where in the file a place on the timeline is.
    pub(crate) fn place(&mut self, t: f64) -> f64 {
        self.round = (t / self.len + 1e-4).floor().max(0.0) * self.len;
        self.a + (t - self.round).max(0.0)
    }

    /// Where on the timeline a place in the file is, if it is in this part.
    pub(crate) fn of(&self, at: f64) -> Option<f64> {
        let t = at - self.a;
        (t > -0.001 && t < self.len).then(|| self.round + t.max(0.0))
    }
}

/// The timeline as an address for mpv: every part the same stretch of
/// `file`, then of each file with subtitles, alongside.
fn timeline(file: &str, starts_at: f64, subs: &[String], a: f64, len: f64) -> String {
    let count = (LENGTH / len).ceil().clamp(2.0, MOST_ROUNDS) as usize;
    let part = |f: &str, from: f64| format!("%{}%{f},{from:.6},{len:.6};", f.len());
    let mut out = format!("edl://{}", part(file, starts_at + a).repeat(count));
    for s in subs {
        out += "!new_stream;";
        out += &part(s, a).repeat(count);
    }
    out
}

/// The tracks as they were known, with what is chosen now (on the timeline
/// mpv does not know their names).
pub(crate) fn same_tracks(known: &[Track], now: Vec<Track>) -> Vec<Track> {
    let mut out = known.to_vec();
    if !now.is_empty() {
        for t in &mut out {
            t.selected = now
                .iter()
                .any(|n| n.kind == t.kind && n.id == t.id && n.selected);
        }
    }
    out
}

fn is_file(s: &str) -> bool {
    !s.contains("://")
}

impl Player {
    fn sub_files(&self) -> Vec<String> {
        let mut t: Vec<_> = self.state.of("sub").collect();
        t.sort_by_key(|t| t.id);
        t.iter().filter_map(|t| t.external.clone()).collect()
    }

    fn can_round(&self) -> bool {
        !self.no_rounds
            && !GUESSED.contains(&self.format.as_str())
            && self.source.audio.is_none()
            && self.join.is_none()
            && is_file(&self.source.url)
            && self.sub_files().iter().all(|s| is_file(s))
            && self.state.loaded
            && self.state.seekable
            && self.state.duration > 0.0
    }

    /// Whether what mpv has open is what it was last told to open.
    pub(crate) fn is_playing(&self) -> bool {
        let api = self.core.api;
        unsafe {
            let p = (api.get_property_string)(self.core.handle, c"path".as_ptr());
            if p.is_null() {
                return true;
            }
            let same = mpv::text(p) == self.playing;
            (api.free)(p as *mut _);
            same
        }
    }

    /// Has mpv go round by itself where this can't.
    pub(crate) fn arm_ab(&mut self) {
        let (a, b) = match (self.a, self.b) {
            (Some(a), Some(b)) if !self.can_round() && self.rounds.is_none() => (a, b),
            _ => {
                self.set("ab-loop-a", "no");
                self.set("ab-loop-b", "no");
                return;
            }
        };
        self.set("ab-loop-a", &format!("{a:.4}"));
        self.set("ab-loop-b", &format!("{b:.4}"));
    }

    /// The part from A to B over and over from now on, first from `at`.
    pub(crate) fn enter_rounds(&mut self, at: f64) -> bool {
        let (Some(a), Some(b)) = (self.a, self.b) else {
            return false;
        };
        let len = b.min(self.state.duration) - a;
        if self.rounds.is_some() || self.swapping || !self.can_round() || len < 0.05 {
            return false;
        }
        let r = Rounds { a, len, round: 0.0 };
        let start = r.of(at).unwrap_or(0.0);
        let url = timeline(&self.source.url, self.starts_at, &self.sub_files(), a, len);
        self.rounds = Some(r);
        self.set("vd-queue-enable", "yes");
        self.set("vd-queue-max-secs", "2");
        self.set("vd-queue-max-samples", "300");
        self.set("vd-queue-max-bytes", AHEAD);
        self.set("loop-file", "inf");
        self.swap(url, start);
        self.state.position = a + start;
        self.state.ended = false;
        true
    }

    /// The file itself again.
    pub(crate) fn leave_rounds(&mut self, at: f64) {
        self.end_rounds();
        let subs = self.sub_files();
        for s in &subs {
            self.command(&["change-list", "sub-files", "append", s]);
        }
        self.swap(self.source.url.clone(), at);
        self.state.position = at;
    }

    fn end_rounds(&mut self) {
        self.rounds = None;
        self.seek_then = None;
        self.set("vd-queue-enable", "no");
        self.set("loop-file", if self.repeat { "inf" } else { "no" });
    }

    /// (As something else is opened, or nothing.)
    pub(crate) fn forget_rounds(&mut self) {
        if self.rounds.is_some() {
            self.end_rounds();
        }
        self.swapping = false;
        self.seek_then = None;
        self.no_rounds = false;
        self.starts_at = 0.0;
        self.format.clear();
        (self.a, self.b) = (None, None);
        self.state.ab = (None, None);
        self.arm_ab();
        self.apply();
    }

    fn same_choice(&self) {
        for (kind, name) in [("video", "vid"), ("audio", "aid"), ("sub", "sid")] {
            let id = self.state.of(kind).find(|t| t.selected).map(|t| t.id);
            self.set(name, &id.map_or("no".into(), |i| i.to_string()));
        }
    }

    fn swap(&mut self, url: String, start: f64) {
        self.swapping = true;
        self.apply();
        self.same_choice();
        if self.rounds.is_some() {
            self.command(&["change-list", "sub-files", "clr", ""]);
        }
        self.set("start", &format!("{start:.6}"));
        self.command(&["loadfile", &url, "replace"]);
        self.playing = url;
    }

    /// The other one is there.
    pub(crate) fn swapped(&mut self) {
        self.swapping = false;
        // (Subtitles from a file are let go of with the file they were with.)
        self.same_choice();
        self.arm_ab();
        if let Some(to) = self.seek_then.take() {
            self.seek(to);
        }
    }

    /// mpv does not take the timeline: it goes round by itself then.
    pub(crate) fn give_up_rounds(&mut self) {
        log::warn!("no timeline for {}: {}", self.source.url, self.last_error);
        self.no_rounds = true;
        self.last_error.clear();
        let at = self.seek_then.unwrap_or(self.state.position);
        self.leave_rounds(at);
    }

    /// While the file itself plays: past B, into the rounds.
    pub(crate) fn passed(&mut self, before: f64, now: f64) {
        let Some(b) = self.b else { return };
        // (A place told of from before a jump says nothing.)
        let jumped = self
            .sought
            .is_some_and(|t| t.elapsed() < Duration::from_millis(300));
        if before < b && now >= b - 0.0005 && now < b + 0.5 && !jumped {
            if let Some(a) = self.a {
                self.enter_rounds(a);
            }
        }
    }

    /// The same at the end of the file, with B there.
    pub(crate) fn around_at_end(&mut self) -> bool {
        match (self.a, self.b) {
            (Some(a), Some(b)) if b > self.state.duration - 0.5 => self.enter_rounds(a),
            _ => false,
        }
    }

    /// Subtitles added while going round come onto the timeline as well.
    pub(crate) fn add_to_rounds(&mut self, path: &str, title: &str, lang: &str) {
        let id = self.state.of("sub").map(|t| t.id).max().unwrap_or(0) + 1;
        for t in self.state.tracks.iter_mut().filter(|t| t.kind == "sub") {
            t.selected = false;
        }
        self.state.tracks.push(Track {
            id,
            kind: "sub".into(),
            title: title.into(),
            lang: lang.into(),
            selected: true,
            external: Some(path.into()),
            ..Track::default()
        });
        let at = self.state.position;
        if self.rounds.take().is_none() || !self.enter_rounds(at) {
            self.leave_rounds(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        let mut r = Rounds {
            a: 10.0,
            len: 2.0,
            round: 0.0,
        };
        assert_eq!(r.place(0.5), 10.5);
        assert_eq!(r.place(5.0), 11.0);
        assert_eq!(r.of(11.5), Some(5.5));
        // (Not B for the start of the next round.)
        assert_eq!(r.place(5.999_999_9), 10.0);
        assert_eq!((r.of(9.0), r.of(12.0)), (None, None));
    }

    #[test]
    fn timelines() {
        let t = timeline("/a,b;c.ts", 1.4, &["/s.srt".into()], 3.0, 900.0);
        let film = "%9%/a,b;c.ts,4.400000,900.000000;";
        let subs = "%6%/s.srt,3.000000,900.000000;";
        assert_eq!(t, format!("edl://{film}{film}!new_stream;{subs}{subs}"));
        assert!(timeline("/a", 0.0, &[], 0.0, 0.05).len() < 100_000);
    }
}
