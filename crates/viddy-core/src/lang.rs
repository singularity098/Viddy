//! Languages, as the tracks and names of videos tell them: "en", "eng",
//! "en-GB", "English".

use std::path::Path;

/// For the defaults in the settings: what is kept, the other codes, the name.
pub const LANGUAGES: &[(&str, &[&str], &str)] = &[
    ("ar", &["ara"], "Arabic"),
    ("bg", &["bul"], "Bulgarian"),
    ("ca", &["cat"], "Catalan"),
    ("zh", &["zho", "chi", "cmn", "yue"], "Chinese"),
    ("hr", &["hrv", "scr"], "Croatian"),
    ("cs", &["ces", "cze"], "Czech"),
    ("da", &["dan"], "Danish"),
    ("nl", &["nld", "dut"], "Dutch"),
    ("en", &["eng"], "English"),
    ("et", &["est"], "Estonian"),
    ("fi", &["fin"], "Finnish"),
    ("fr", &["fra", "fre"], "French"),
    ("de", &["deu", "ger"], "German"),
    ("el", &["ell", "gre"], "Greek"),
    ("he", &["heb", "iw"], "Hebrew"),
    ("hi", &["hin"], "Hindi"),
    ("hu", &["hun"], "Hungarian"),
    ("is", &["isl", "ice"], "Icelandic"),
    ("id", &["ind"], "Indonesian"),
    ("it", &["ita"], "Italian"),
    ("ja", &["jpn", "jp"], "Japanese"),
    ("ko", &["kor"], "Korean"),
    ("lv", &["lav"], "Latvian"),
    ("lt", &["lit"], "Lithuanian"),
    ("ms", &["msa", "may"], "Malay"),
    ("no", &["nor", "nb", "nob", "nn", "nno"], "Norwegian"),
    ("fa", &["fas", "per"], "Persian"),
    ("pl", &["pol"], "Polish"),
    ("pt", &["por", "pb", "pob"], "Portuguese"),
    ("ro", &["ron", "rum"], "Romanian"),
    ("ru", &["rus"], "Russian"),
    ("sr", &["srp", "scc"], "Serbian"),
    ("sk", &["slk", "slo"], "Slovak"),
    ("sl", &["slv"], "Slovenian"),
    ("es", &["spa"], "Spanish"),
    ("sv", &["swe"], "Swedish"),
    ("ta", &["tam"], "Tamil"),
    ("te", &["tel"], "Telugu"),
    ("th", &["tha"], "Thai"),
    ("tr", &["tur"], "Turkish"),
    ("uk", &["ukr"], "Ukrainian"),
    ("vi", &["vie"], "Vietnamese"),
];

/// For the subtitles: none, whatever the video would show.
pub const NONE: &str = "none";

fn find(code: &str) -> Option<&'static (&'static str, &'static [&'static str], &'static str)> {
    LANGUAGES.iter().find(|l| l.0 == code)
}

/// Whether a track's `tag` ("eng", "en-GB", "English") is in the language
/// kept as `want`.
pub fn is(want: &str, tag: &str) -> bool {
    let tag = tag.trim().to_lowercase();
    let first = tag.split(['-', '_']).next().unwrap_or("");
    if first.is_empty() || want.is_empty() {
        return false;
    }
    match find(want) {
        Some((code, others, name)) => {
            first == *code || others.contains(&first) || first == name.to_lowercase()
        }
        None => first == want,
    }
}

/// Every code of a language, the way mpv takes a list ("" for no language).
pub fn codes(want: &str) -> String {
    match find(want) {
        Some((code, others, _)) => [&[*code], *others].concat().join(","),
        None if want == NONE => String::new(),
        None => want.into(),
    }
}

/// Whether the name of a subtitle file says it is in this language:
/// "Film.en.srt", "2_English.srt", but not "En route.srt": only what follows
/// the video's own name counts.
pub fn file_is(want: &str, file: &Path, video: &Path) -> bool {
    let stem = |p: &Path| {
        p.file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    let (name, video) = (stem(file), stem(video));
    let rest = name.strip_prefix(&video).unwrap_or(&name);
    rest.split(|c: char| !c.is_alphanumeric())
        .any(|part| is(want, part))
}

/// What to choose from: ("", first), for the subtitles also none, then
/// every language.
pub fn choices(first: &'static str, none: Option<&'static str>) -> Vec<(&'static str, String)> {
    let mut out = vec![("", first.to_string())];
    out.extend(none.map(|n| (NONE, n.to_string())));
    out.extend(LANGUAGES.iter().map(|l| (l.0, l.2.to_string())));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags() {
        assert!(is("en", "eng") && is("en", "en-GB") && is("en", "English") && is("de", "ger"));
        assert!(is("pt", "pt_BR") && !is("en", "") && !is("", "en") && !is("en", "es"));
        assert_eq!(codes("de"), "de,deu,ger");
        assert_eq!((codes(""), codes(NONE)), (String::new(), String::new()));
    }

    #[test]
    fn files() {
        let yes = |f: &str, l: &str| file_is(l, Path::new(f), Path::new("/v/It.mkv"));
        assert!(yes("/v/It.en.srt", "en") && yes("/v/Subs/2_English.srt", "en"));
        assert!(!yes("/v/It.srt", "it") && yes("/v/It.it.forced.srt", "it"));
    }

    #[test]
    fn the_list_is_sound() {
        let c = choices("First", Some("None"));
        assert_eq!((c[0].0, c[1].0, c.len()), ("", NONE, LANGUAGES.len() + 2));
        assert!(LANGUAGES.windows(2).all(|w| w[0].2 < w[1].2));
    }
}
