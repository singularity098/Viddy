//! TTML (.ttml, .dfxp) into SRT: FFmpeg writes these subtitles, but can't
//! read them. The words, their times, italics and bold are kept; colours and
//! places on the picture are not.

use anyhow::{Context, Result};
use roxmltree::{Document, Node};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Larger files than this are something else.
pub const MOST: u64 = 32 << 20;
// So are documents shaped like none of subtitles is. The XML library goes one
// call deeper for each element in another, until it crashes, and looks at each
// attribute and namespace again for every further one.
const DEEPEST: usize = 128;
const ATTRIBUTES: usize = 128;
const NAMESPACES: usize = 128;
/// CDATA sections with nothing but text between them: each is joined to all
/// before it, by copying them.
const PIECES: usize = 128;
/// How many styles are looked up for one element: they may name each other.
const STYLES: u32 = 64;

pub fn is_ttml(path: &Path) -> bool {
    matches!(crate::formats::ext(path).as_str(), "ttml" | "dfxp")
}

/// Where the SRT made from `source` (a file or an address) is put.
pub fn converted(source: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut h);
    crate::settings::cache_dir()
        .join("subtitles")
        .join(format!("{:016x}.srt", h.finish()))
}

/// Converts a file, and says where the SRT is.
pub fn convert_file(path: &Path) -> Result<PathBuf> {
    let size = crate::files::metadata(path)?.len;
    anyhow::ensure!(size <= MOST, "too large for subtitles");
    write(&path.to_string_lossy(), &decode(&crate::files::read(path)?))
}

/// Fetches and converts what is at an address.
pub fn convert_url(url: &str, headers: &[(String, String)]) -> Result<PathBuf> {
    let (_, text) = crate::sniff::get_text(url, headers, MOST)?;
    write(url, &text)
}

fn write(source: &str, ttml: &str) -> Result<PathBuf> {
    let srt = to_srt(ttml)?;
    let to = converted(source);
    std::fs::create_dir_all(to.parent().context("no folder")?)?;
    std::fs::write(&to, srt)?;
    Ok(to)
}

/// UTF-8, or UTF-16 with its mark at the start.
pub(crate) fn decode(b: &[u8]) -> String {
    let wide = |of: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = b[2..].as_chunks::<2>().0.iter().map(|c| of(*c)).collect();
        String::from_utf16_lossy(&units)
    };
    match b {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        _ => String::from_utf8_lossy(b).into_owned(),
    }
}

/// How the document counts time.
struct Clock {
    fps: f64,
    ticks: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Span {
    start: f64,
    end: Option<f64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Look {
    italic: bool,
    bold: bool,
}

/// By name, whatever the namespace: documents use several.
fn attr<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}

pub fn to_srt(ttml: &str) -> Result<String> {
    let text = ttml.trim_start_matches('\u{feff}').trim_start();
    anyhow::ensure!(plausible(text), "not readable as TTML");
    let doc = Document::parse(text).context("not readable as TTML")?;
    let root = doc.root_element();
    anyhow::ensure!(root.tag_name().name() == "tt", "not TTML");

    let number = |name| attr(root, name).and_then(|v| v.trim().parse::<f64>().ok());
    let rate = number("frameRate").filter(|r| *r > 0.0);
    let times = attr(root, "frameRateMultiplier")
        .and_then(|m| {
            let mut m = m.split([' ', ':']).map(|n| n.parse::<f64>().ok());
            Some(m.next()?? / m.next()??)
        })
        .filter(|m| m.is_finite() && *m > 0.0);
    let clock = Clock {
        fps: rate.unwrap_or(30.0) * times.unwrap_or(1.0),
        ticks: number("tickRate")
            .filter(|t| *t > 0.0)
            .or(rate)
            .unwrap_or(1.0),
    };

    let styles: HashMap<&str, Node> = root
        .descendants()
        .filter(|n| n.tag_name().name() == "style")
        .filter_map(|n| Some((attr(n, "id")?, n)))
        .collect();
    let mut cues: Vec<(Span, String)> = Vec::new();
    if let Some(body) = root.children().find(|n| n.tag_name().name() == "body") {
        let all = Span {
            start: 0.0,
            end: None,
        };
        walk(body, all, Look::default(), &clock, &styles, &mut cues);
    }
    for (_, text) in &mut cues {
        *text = tidy(text);
    }
    cues.retain(|(s, t)| !t.is_empty() && s.end.is_none_or(|e| e > s.start));
    anyhow::ensure!(!cues.is_empty(), "no subtitles in it");
    cues.sort_by(|a, b| a.0.start.total_cmp(&b.0.start));

    let mut out = String::new();
    // Lines shown together are one subtitle: the first one stays above.
    let mut joined: Vec<(Span, String)> = Vec::new();
    for (span, text) in cues {
        match joined.last_mut() {
            Some((s, t)) if *s == span => {
                t.push('\n');
                t.push_str(&text);
            }
            _ => joined.push((span, text)),
        }
    }
    // When the next one starts, after each: found from the last one backwards.
    let mut next = vec![f64::MAX; joined.len()];
    for i in (1..joined.len()).rev() {
        let (before, after) = (joined[i - 1].0.start, joined[i].0.start);
        next[i - 1] = if after > before { after } else { next[i] };
    }
    for (i, (span, text)) in joined.iter().enumerate() {
        // Without an end: until the next one, but not for long.
        let end = span.end.unwrap_or_else(|| next[i].min(span.start + 5.0));
        out += &format!(
            "{}\n{} --> {}\n{text}\n\n",
            i + 1,
            stamp(span.start),
            stamp(end)
        );
    }
    Ok(out)
}

/// Whether the XML is no deeper, and its elements no fuller, than the limits
/// above. Only what is well formed has to be counted rightly: the parser stops
/// at the first thing that is not.
fn plausible(xml: &str) -> bool {
    let (mut depth, mut namespaces, mut pieces) = (0usize, 0, 0);
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        // (In these a "<" opens nothing.)
        let closed_by = [("!--", "-->"), ("![CDATA[", "]]>"), ("?", "?>")]
            .into_iter()
            .find(|(open, _)| rest.starts_with(open));
        // (Anything but text ends a run of them.)
        pieces = if rest.starts_with("![CDATA[") {
            pieces + 1
        } else {
            0
        };
        if pieces > PIECES {
            return false;
        }
        if let Some((open, close)) = closed_by {
            rest = &rest[open.len()..];
            rest = rest.find(close).map_or("", |i| &rest[i + close.len()..]);
            continue;
        }
        if rest.starts_with('/') {
            depth = depth.saturating_sub(1);
            continue;
        }
        let (mut quote, mut last, mut attributes, mut end) = (None, b' ', 0, rest.len());
        for (i, c) in rest.bytes().enumerate() {
            match quote {
                Some(q) if c == q => quote = None,
                Some(_) => {}
                None if c == b'"' || c == b'\'' => quote = Some(c),
                None if c == b'>' => {
                    end = i;
                    break;
                }
                None if c == b'=' => attributes += 1,
                None => {
                    let named = rest.as_bytes()[i..].starts_with(b"xmlns");
                    namespaces += (named && last.is_ascii_whitespace()) as usize;
                }
            }
            last = c;
        }
        if !rest[..end].ends_with('/') {
            depth += 1;
        }
        if depth > DEEPEST || attributes > ATTRIBUTES || namespaces > NAMESPACES {
            return false;
        }
        rest = &rest[end..];
    }
    true
}

/// Goes through `n`, whose parent shows during `within`, and collects what is
/// said. Text of one paragraph with the same times is one subtitle.
fn walk(
    n: Node,
    within: Span,
    look: Look,
    clock: &Clock,
    styles: &HashMap<&str, Node>,
    cues: &mut Vec<(Span, String)>,
) {
    let span = times(n, within, clock);
    let look = style(n, look, styles, &mut { STYLES });
    if n.tag_name().name() == "p" {
        let mut parts = Vec::new();
        words(n, span, look, clock, styles, &mut parts);
        // (In the order they first come in.)
        let mut own: Vec<(Span, String)> = Vec::new();
        let mut places = HashMap::new();
        for (s, t) in parts {
            let times = (s.start.to_bits(), s.end.map(f64::to_bits));
            let at = *places.entry(times).or_insert(own.len());
            match own.get_mut(at) {
                Some(o) => o.1.push_str(&t),
                None => own.push((s, t)),
            }
        }
        cues.append(&mut own);
        return;
    }
    for c in n.children().filter(Node::is_element) {
        walk(c, span, look, clock, styles, cues);
    }
}

fn words(
    n: Node,
    span: Span,
    look: Look,
    clock: &Clock,
    styles: &HashMap<&str, Node>,
    out: &mut Vec<(Span, String)>,
) {
    for c in n.children() {
        if let Some(t) = c.text().filter(|_| c.is_text()) {
            // Line ends in the file are only spaces; <br/> are the real ones.
            let t = t.replace(['\n', '\r', '\t'], " ");
            let mut s = t.clone();
            if !t.trim().is_empty() {
                if look.bold {
                    s = format!("<b>{s}</b>");
                }
                if look.italic {
                    s = format!("<i>{s}</i>");
                }
            }
            out.push((span, s));
        } else if c.tag_name().name() == "br" {
            out.push((span, "\n".into()));
        } else if c.tag_name().name() == "span" {
            let look = style(c, look, styles, &mut { STYLES });
            words(c, times(c, span, clock), look, clock, styles, out);
        }
    }
}

/// When `n` shows: its times count from its parent's start, and it goes with
/// its parent.
fn times(n: Node, within: Span, clock: &Clock) -> Span {
    let at = |name| attr(n, name).and_then(|v| seconds(v, clock));
    let start = within.start + at("begin").unwrap_or(0.0);
    let ends = [
        at("end").map(|e| within.start + e),
        at("dur").map(|d| start + d),
        within.end,
    ];
    Span {
        start,
        end: ends.into_iter().flatten().reduce(f64::min),
    }
}

/// Its look: from the styles it names, then its own.
fn style(n: Node, mut look: Look, styles: &HashMap<&str, Node>, left: &mut u32) -> Look {
    for id in attr(n, "style").unwrap_or("").split_whitespace() {
        if *left == 0 {
            break;
        }
        *left -= 1;
        if let Some(s) = styles.get(id) {
            look = style(*s, look, styles, left);
        }
    }
    if let Some(s) = attr(n, "fontStyle") {
        look.italic = matches!(s, "italic" | "oblique");
    }
    if let Some(w) = attr(n, "fontWeight") {
        look.bold = w == "bold";
    }
    look
}

/// "00:01:02.5", "00:01:02:12" (frames), "62.5s", "1500ms", "900f", "500t".
fn seconds(s: &str, clock: &Clock) -> Option<f64> {
    let s = s.trim();
    let v = if s.contains(':') {
        let p: Option<Vec<f64>> = s.split(':').map(|p| p.parse().ok()).collect();
        match p?[..] {
            [m, s] => m * 60.0 + s,
            [h, m, s] => h * 3600.0 + m * 60.0 + s,
            [h, m, s, f] => h * 3600.0 + m * 60.0 + s + f / clock.fps,
            _ => return None,
        }
    } else {
        let unit = s.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
        let v: f64 = s[..s.len() - unit.len()].parse().ok()?;
        match unit {
            "h" => v * 3600.0,
            "m" => v * 60.0,
            "s" | "" => v,
            "ms" => v / 1000.0,
            "f" => v / clock.fps,
            "t" => v / clock.ticks,
            _ => return None,
        }
    };
    (v.is_finite() && v >= 0.0).then_some(v)
}

/// One space between words, none around lines, no empty lines (they would
/// end the subtitle).
fn tidy(s: &str) -> String {
    let lines = s.split('\n');
    let lines = lines.map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "));
    lines
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn stamp(t: f64) -> String {
    let ms = (t * 1000.0).round() as u64;
    let (s, ms) = (ms / 1000, ms % 1000);
    format!("{:02}:{:02}:{:02},{ms:03}", s / 3600, s / 60 % 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tt(attrs: &str, body: &str) -> Result<String> {
        to_srt(&format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <tt xmlns="http://www.w3.org/ns/ttml" xmlns:tts="http://www.w3.org/ns/ttml#styling"
                xmlns:ttp="http://www.w3.org/ns/ttml#parameter" {attrs}>
            <head><styling><style xml:id="it" tts:fontStyle="italic"/></styling></head>
            <body>{body}</body></tt>"#
        ))
    }

    #[test]
    fn words_lines_and_looks() {
        let got = tt(
            "",
            r#"<div>
              <p begin="00:00:01.000" end="00:00:02.500">Tom &amp;
                 Ann<br/>and <span style="it">you</span></p>
              <p begin="3s" dur="1500ms"><span tts:fontWeight="bold">Loud</span></p>
              <p begin="6s" end="7s"> <br/> </p>
            </div>"#,
        );
        assert_eq!(
            got.unwrap(),
            "1\n00:00:01,000 --> 00:00:02,500\nTom & Ann\nand <i>you</i>\n\n\
             2\n00:00:03,000 --> 00:00:04,500\n<b>Loud</b>\n\n"
        );
    }

    #[test]
    fn every_way_to_tell_time() {
        let c = Clock {
            fps: 25.0,
            ticks: 10_000_000.0,
        };
        for (s, want) in [
            ("01:00:01.5", Some(3601.5)),
            ("00:00:01:05", Some(1.2)),
            ("2m", Some(120.0)),
            ("50f", Some(2.0)),
            ("15000000t", Some(1.5)),
            ("1.25", Some(1.25)),
            ("soon", None),
            ("-1s", None),
            ("", None),
        ] {
            assert_eq!(seconds(s, &c), want, "{s}");
        }
        let got = tt(
            r#"ttp:frameRate="30" ttp:frameRateMultiplier="1000 1001""#,
            r#"<div><p begin="30f" end="60f">x</p></div>"#,
        );
        assert!(got.unwrap().contains("00:00:01,001 --> 00:00:02,002"));
    }

    #[test]
    fn times_within_times() {
        // The part starts at 10 s and ends all in it; spans have their own.
        let got = tt(
            "",
            r#"<div begin="10s" end="20s">
              <p begin="1s" end="30s">a</p>
              <p><span begin="2s" end="3s">b</span> <span begin="3s" end="4s">c</span></p>
              <p begin="5s" end="6s">up</p><p begin="5s" end="6s">down</p>
              <p begin="7s">open</p><p begin="8s" end="9s">z</p></div>"#,
        )
        .unwrap();
        for want in [
            "00:00:11,000 --> 00:00:20,000\na\n",
            "00:00:12,000 --> 00:00:13,000\nb\n",
            "00:00:13,000 --> 00:00:14,000\nc\n",
            "00:00:15,000 --> 00:00:16,000\nup\ndown\n",
            "00:00:17,000 --> 00:00:20,000\nopen\n",
        ] {
            assert!(got.contains(want), "{want}\nin\n{got}");
        }
        let got = tt("", r#"<div><p begin="1s">a</p><p begin="3s">b</p></div>"#).unwrap();
        assert!(got.contains("00:00:01,000 --> 00:00:03,000\na"));
        assert!(got.contains("00:00:03,000 --> 00:00:08,000\nb"));
    }

    #[test]
    fn what_it_is_not() {
        assert!(to_srt("WEBVTT").is_err());
        assert!(to_srt("<html/>").is_err());
        assert!(tt("", "<div/>").is_err());
        // (Styles that name each other.)
        let loops = r#"<tt><head><style id="a" style="b"/><style id="b" style="a"/></head>
            <body><p begin="0s" end="1s" style="a">x</p></body></tt>"#;
        assert!(to_srt(loops).unwrap().contains('x'));
    }

    #[test]
    fn what_would_crash_or_hang() {
        let deep = |n| {
            let (open, close) = ("<span>".repeat(n), "</span>".repeat(n));
            tt("", &format!(r#"<p begin="1s" end="2s">{open}x{close}</p>"#))
        };
        assert!(deep(100).unwrap().contains('x'));
        assert!(deep(100_000).is_err());
        // What only looks like elements counts for nothing.
        let not_deep = format!(
            r#"<!--{o}--><p begin="1s" end="2s" x="/>">{e}<![CDATA[{o}]]>y</p>"#,
            o = "<p>".repeat(200),
            e = "<br/>".repeat(200),
        );
        assert!(tt("", &not_deep).is_ok());
        let many: String = (0..100_000).map(|i| format!(" a{i}='1'")).collect();
        assert!(tt("", &format!("<p{many}/>")).is_err());
        let many: String = (0..1000).map(|i| format!(" xmlns:a{i}='u'")).collect();
        assert!(tt("", &format!("<p{many}/>")).is_err());
        let pieces = "<![CDATA[a]]>".repeat(300_000);
        assert!(tt("", &format!(r#"<p begin="1s" end="2s">{pieces}</p>"#)).is_err());
        // Styles that name each other over and over.
        let loops = format!(
            r#"<tt><head><style id="a" style="{}"/></head>
            <body><p begin="0s" end="1s" style="a">x</p></body></tt>"#,
            "a ".repeat(40)
        );
        assert!(to_srt(&loops).unwrap().contains('x'));
        // Very many words, each with its own time.
        let words: String = (0..200_000)
            .map(|i| format!(r#"<span begin="{i}s" end="{}s">x</span>"#, i + 1))
            .collect();
        assert!(tt("", &format!("<p>{words}</p>")).is_ok());
    }

    #[test]
    fn utf_16() {
        let mut b = vec![0xff, 0xfe];
        b.extend("<tt/>".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(decode(&b), "<tt/>");
        assert_eq!(decode("<é>".as_bytes()), "<é>");
    }
}
