//! Videos on pages yt-dlp does not know: the page (and the pages framed in
//! it) is read for addresses of media, as a person would with the browser's
//! network panel.

use crate::online::{Format, Media};
use anyhow::{Context, Result};
use std::collections::HashSet;
use std::time::Duration;

const AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";
const MEDIA: &[&str] = &[
    "m3u8", "mpd", "mp4", "webm", "mkv", "mov", "m4v", "flv", "ogv", "mp3", "m4a", "ogg", "opus",
];

pub(crate) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .user_agent(AGENT)
        .build()
        .into()
}

/// No page has more videos than this to choose from, or more frames worth
/// looking into. (Each of the former may be asked about.)
const MOST_LINKS: usize = 100;
const MOST_FRAMES: usize = 32;

/// A page's text (its first `max` bytes), and where it was in the end.
pub fn get_text(url: &str, headers: &[(String, String)], max: u64) -> Result<(String, String)> {
    let mut r = agent().get(url);
    for (k, v) in headers {
        r = r.header(k, v);
    }
    let mut res = r
        .call()
        .with_context(|| format!("could not open {}", host(url)))?;
    use ureq::ResponseExt;
    let at = res.get_uri().to_string();
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(res.body_mut().as_reader(), max),
        &mut bytes,
    )?;
    Ok((at, String::from_utf8_lossy(&bytes).into_owned()))
}

pub fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |x| x.1);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// The extension of an address's path, in lower case.
pub(crate) fn url_ext(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let name = path.rsplit('/').next().unwrap_or("");
    name.rsplit_once('.')
        .map(|x| x.1.to_lowercase())
        .unwrap_or_default()
}

/// The address itself is a video, not a page.
pub fn is_direct(url: &str) -> bool {
    MEDIA.contains(&url_ext(url).as_str()) || !url.starts_with("http")
}

/// `link` as found on the page `base`, as a whole address.
pub fn join(base: &str, link: &str) -> Option<String> {
    if link.contains("://") {
        return link.starts_with("http").then(|| link.to_string());
    }
    let (scheme, rest) = base.split_once("://")?;
    if let Some(l) = link.strip_prefix("//") {
        return Some(format!("{scheme}://{l}"));
    }
    let host = host(base);
    if link.starts_with('/') {
        return Some(format!("{scheme}://{host}{link}"));
    }
    let path = rest[host.len()..].split(['?', '#']).next().unwrap_or("");
    let mut parts: Vec<&str> = path.split('/').collect();
    parts.pop();
    let (link, query) = match link.find(['?', '#']) {
        Some(i) => link.split_at(i),
        None => (link, ""),
    };
    for p in link.split('/') {
        match p {
            "." => {}
            ".." => {
                if parts.len() > 1 {
                    parts.pop();
                }
            }
            p => parts.push(p),
        }
    }
    let path = parts.join("/");
    let slash = if path.starts_with('/') { "" } else { "/" };
    Some(format!("{scheme}://{host}{slash}{path}{query}"))
}

/// The media addresses in a page's text (HTML, scripts, JSON).
pub(crate) fn media_links(base: &str, text: &str) -> Vec<String> {
    let text = text
        .replace("\\/", "/")
        .replace("\\u0026", "&")
        .replace("\\u002F", "/")
        .replace("&amp;", "&");
    // What a `src="…"` names, looked up once, not for each word of the page.
    let sources: HashSet<&str> = text
        .match_indices("src=\"")
        .filter_map(|(i, m)| Some(text[i + m.len()..].split_once('"')?.0))
        .collect();
    let mut out: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for t in text.split(|c: char| c.is_whitespace() || "\"'`<>()\\,;{}|".contains(c)) {
        if out.len() == MOST_LINKS {
            break;
        }
        if t.len() < 5 || t.len() > 4000 || !MEDIA.contains(&url_ext(t).as_str()) {
            continue;
        }
        // An address, not some word with a dot in it.
        if !t.contains('/') && !sources.contains(t) {
            continue;
        }
        if let Some(u) = join(base, t) {
            if seen.insert(u.clone()) {
                out.push(u);
            }
        }
    }
    out
}

/// The value of `name="…"` in each `<tag …>`.
pub(crate) fn attributes(text: &str, tag: &str, name: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let open = format!("<{tag}");
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = lower[at..].find(&open) {
        let start = at + i;
        let end = lower[start..].find('>').map_or(lower.len(), |e| start + e);
        if let Some(v) = attribute(&text[start..end], name) {
            out.push(v);
        }
        at = end;
    }
    out
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let key = format!("{name}=");
    let mut at = 0;
    loop {
        let i = at + lower[at..].find(&key)?;
        at = i + key.len();
        // Not the end of another name ("data-src").
        if lower[..i].ends_with(|c: char| c.is_whitespace() || "\"'".contains(c)) {
            let rest = &tag[at..];
            let v = match rest.chars().next()? {
                q @ ('"' | '\'') => rest[1..].split(q).next()?,
                _ => rest.split(char::is_whitespace).next()?,
            };
            return Some(v.replace("&amp;", "&"));
        }
    }
}

pub(crate) fn title(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let from = lower.find("<title")?;
    let from = from + lower[from..].find('>')? + 1;
    let to = from + lower[from..].find("</title")?;
    let t = text[from..to]
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    (!t.is_empty()).then_some(t)
}

/// Reads the page and up to eight framed in it.
pub fn scan(url: &str) -> Result<Media> {
    let mut queue = std::collections::VecDeque::from([(url.to_string(), url.to_string(), 0)]);
    let mut media = Media {
        page: url.to_string(),
        via: "the page itself".into(),
        ..Media::default()
    };
    let mut pages = 0;
    while let Some((at, referer, depth)) = queue.pop_front() {
        pages += 1;
        if pages > 9 {
            break;
        }
        let headers = headers(&referer);
        let (at, text) = match get_text(&at, &headers, 8 << 20) {
            Ok(x) => x,
            Err(e) if pages == 1 => return Err(e),
            Err(_) => continue,
        };
        if media.title.is_empty() {
            media.title = title(&text).unwrap_or_default();
        }
        for link in media_links(&at, &text) {
            if media.formats.len() >= MOST_LINKS {
                break;
            }
            media.formats.extend(formats(&link, &at));
        }
        if depth < 2 {
            for f in attributes(&text, "iframe", "src") {
                if let Some(u) = join(&at, &f) {
                    if queue.len() < MOST_FRAMES && !queue.iter().any(|q| q.0 == u) {
                        queue.push_back((u, at.clone(), depth + 1));
                    }
                }
            }
        }
    }
    anyhow::ensure!(!media.formats.is_empty(), "no video was found on the page");
    if media.title.is_empty() {
        media.title = host(url).to_string();
    }
    Ok(media)
}

/// An address of a video, taken as it is.
pub fn direct(url: &str) -> Media {
    let name = url.split(['?', '#']).next().unwrap_or(url);
    let name = name.rsplit('/').find(|p| !p.is_empty()).unwrap_or(url);
    let mut formats = formats(url, "");
    if formats.is_empty() {
        formats.push(plain(url, "", "The video"));
    }
    Media {
        title: crate::browse::percent_decode(name),
        page: url.to_string(),
        via: "its own address".into(),
        formats,
        ..Media::default()
    }
}

fn headers(referer: &str) -> Vec<(String, String)> {
    let mut h = vec![("User-Agent".to_string(), AGENT.to_string())];
    if !referer.is_empty() {
        h.push(("Referer".into(), referer.into()));
    }
    h
}

fn plain(url: &str, referer: &str, label: &str) -> Format {
    let ext = url_ext(url);
    let sound = matches!(ext.as_str(), "mp3" | "m4a" | "ogg" | "opus");
    Format {
        id: url.to_string(),
        label: label.to_string(),
        ext,
        video: !sound,
        audio: true,
        url: url.to_string(),
        headers: headers(referer),
        ..Format::default()
    }
}

/// What an address offers: an HLS stream has several sizes.
fn formats(url: &str, referer: &str) -> Vec<Format> {
    let name = url.split(['?', '#']).next().unwrap_or(url);
    let name = name.rsplit('/').next().unwrap_or(name);
    let mut out = vec![plain(url, referer, name)];
    if url_ext(url) == "m3u8" {
        out[0].label = format!("Adaptive stream · {name}");
        if let Ok((at, text)) = get_text(url, &headers(referer), 1 << 20) {
            out.extend(variants(&at, &text, referer));
        }
    }
    out
}

pub(crate) fn variants(base: &str, text: &str, referer: &str) -> Vec<Format> {
    let mut out = Vec::new();
    let mut lines = text.lines().map(str::trim);
    while let Some(l) = lines.next() {
        let Some(info) = l.strip_prefix("#EXT-X-STREAM-INF:") else {
            continue;
        };
        let Some(link) = lines.find(|l| !l.is_empty() && !l.starts_with('#')) else {
            break;
        };
        // Its sound is elsewhere: only the whole stream has both.
        if info.contains("AUDIO=") {
            continue;
        }
        let value = |name: &str| {
            info.split(',')
                .find_map(|p| p.trim().strip_prefix(name)?.strip_prefix('='))
        };
        let height = value("RESOLUTION")
            .and_then(|r| r.split_once('x'))
            .and_then(|(_, h)| h.parse().ok())
            .unwrap_or(0);
        let rate = value("BANDWIDTH")
            .and_then(|b| b.parse::<f64>().ok())
            .unwrap_or(0.0);
        if let Some(u) = join(base, link) {
            let mut f = plain(&u, referer, "");
            f.height = height;
            f.kbps = rate / 1000.0;
            f.label = match height {
                0 => format!("{:.1} Mbps", rate / 1e6),
                h => format!("{h}p · {:.1} Mbps", rate / 1e6),
            };
            out.push(f);
        }
    }
    out.sort_by_key(|f| std::cmp::Reverse((f.height, f.kbps as u64)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins() {
        let b = "https://a.com/x/y.html?q=1";
        assert_eq!(join(b, "v.mp4").unwrap(), "https://a.com/x/v.mp4");
        assert_eq!(
            join(b, "../v.mp4?t=/a").unwrap(),
            "https://a.com/v.mp4?t=/a"
        );
        assert_eq!(join(b, "/v.mp4").unwrap(), "https://a.com/v.mp4");
        assert_eq!(join(b, "//c.net/v").unwrap(), "https://c.net/v");
        assert_eq!(join("https://a.com", "v").unwrap(), "https://a.com/v");
        assert_eq!(join(b, "blob://x"), None);
    }

    #[test]
    fn finds_media_in_pages() {
        let page = r#"<title>My &amp; clip</title>
            <video src="clip.webm"></video>
            <script>var s={"file":"https:\/\/cdn.x\/v\/master.m3u8?a=1\u0026b=2","t":"see foo.mp4"}</script>
            <iframe data-src="no" src="/embed/1?x=1&amp;y=2"></iframe>"#;
        assert_eq!(
            media_links("https://a.com/p/", page),
            [
                "https://a.com/p/clip.webm",
                "https://cdn.x/v/master.m3u8?a=1&b=2"
            ]
        );
        assert_eq!(title(page).unwrap(), "My & clip");
        assert_eq!(attributes(page, "iframe", "src"), ["/embed/1?x=1&y=2"]);
    }

    #[test]
    fn a_page_of_endless_links_is_soon_read() {
        let page: String = (0..200_000)
            .map(|i| format!("a{i}.mp4 /v/{i}.mp4 "))
            .collect();
        let started = std::time::Instant::now();
        assert_eq!(media_links("https://a.com/p", &page).len(), MOST_LINKS);
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
        // Nor is each word looked for all over the page.
        let page: String = (0..200_000).map(|i| format!("a{i}.mp4 ")).collect();
        let started = std::time::Instant::now();
        assert!(media_links("https://a.com/p", &page).is_empty());
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }

    #[test]
    fn hls_sizes() {
        let v = variants(
            "https://a.com/h/master.m3u8",
            "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360\nlow.m3u8\n\
             #EXT-X-STREAM-INF:BANDWIDTH=5000000,RESOLUTION=1920x1080\nhi.m3u8\n",
            "",
        );
        assert_eq!(v[0].label, "1080p · 5.0 Mbps");
        assert_eq!(v[1].url, "https://a.com/h/low.m3u8");
    }

    #[test]
    fn reads_a_page_over_http() {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming().flatten().take(2) {
                let mut s = s;
                let mut b = [0; 2048];
                let n = s.read(&mut b).unwrap();
                let body = if String::from_utf8_lossy(&b[..n]).starts_with("GET /frame") {
                    "<video><source src='/v/film.mp4'></video>"
                } else {
                    "<title>T</title><iframe src='/frame'></iframe>"
                };
                write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let m = scan(&format!("http://127.0.0.1:{port}/page")).unwrap();
        assert_eq!(m.title, "T");
        assert_eq!(
            m.formats[0].url,
            format!("http://127.0.0.1:{port}/v/film.mp4")
        );
    }
}
