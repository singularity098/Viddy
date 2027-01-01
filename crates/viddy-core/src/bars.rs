//! Looks for the black bars around a video's picture, with FFmpeg's
//! cropdetect, at several places in it.

use crate::export::Source;
use crate::{process, tools};
use std::time::Duration;

/// A driver or a far server may take a while; one that hangs is not waited for.
const TRY: Duration = Duration::from_secs(40);

/// The sides to cut, in percent of the frame as the file holds it (before it
/// is turned): left, right, top, bottom. None where nothing could be seen; all
/// zero where there are no bars.
pub fn find(source: &Source, duration: f64, size: (u32, u32)) -> Option<[f32; 4]> {
    let ffmpeg = tools::get().ffmpeg?;
    // (A dark scene looks like more bars than there are: what any place shows
    // as picture is picture.)
    let places: &[f64] = if duration > 10.0 {
        &[0.1, 0.3, 0.5, 0.7, 0.9]
    } else {
        &[0.0]
    };
    let mut seen: Option<[u32; 4]> = None;
    for at in places {
        let mut c = ffmpeg.command();
        c.args(["-hide_banner", "-nostdin", "-noautorotate"]);
        c.args(["-ss", &format!("{:.2}", duration.max(0.0) * at)]);
        c.args(source.input_options());
        c.arg("-i").arg(&source.url);
        c.args(["-an", "-sn", "-dn", "-frames:v", "24"]);
        c.args(["-vf", "cropdetect=limit=24/255:round=2:skip=0:reset=0"]);
        c.args(["-f", "null", "-"]);
        let out = match process::said(c, TRY) {
            Ok(out) => out,
            Err(e) => {
                log::info!("no black bars looked for: {e}");
                continue;
            }
        };
        let Some([x0, y0, x1, y1]) = picture(&out) else {
            continue;
        };
        seen = Some(match seen {
            None => [x0, y0, x1, y1],
            Some(s) => [s[0].min(x0), s[1].min(y0), s[2].max(x1), s[3].max(y1)],
        });
    }
    seen.map(|s| sides(s, size))
}

/// What cropdetect last said is picture: left, top, right, bottom. None for an
/// all black one (it then says less than nothing).
pub(crate) fn picture(log: &str) -> Option<[u32; 4]> {
    let crop = log.rsplit("crop=").next()?.split_whitespace().next()?;
    let mut n = crop.split(':').map(|n| n.parse::<i64>().ok());
    let mut next = || n.next().flatten().filter(|v| *v >= 0);
    let (w, h, x, y) = (next()?, next()?, next()?, next()?);
    (w > 0 && h > 0).then_some([x as u32, y as u32, (x + w) as u32, (y + h) as u32])
}

pub(crate) fn sides([x0, y0, x1, y1]: [u32; 4], (w, h): (u32, u32)) -> [f32; 4] {
    let percent = |px: u32, of: u32| {
        let p = px as f32 * 100.0 / of.max(1) as f32;
        // (A line or two is an edge's smear, not a bar.)
        if p < 1.0 {
            0.0
        } else {
            p.min(45.0)
        }
    };
    [
        percent(x0, w),
        percent(w.saturating_sub(x1), w),
        percent(y0, h),
        percent(h.saturating_sub(y1), h),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_cropdetect() {
        let log = "[Parsed_cropdetect_0] x1:0 crop=1920:800:0:140\n[x] crop=1920:816:0:132\n";
        assert_eq!(picture(log), Some([0, 132, 1920, 948]));
        assert_eq!(picture("crop=-1904:-1072:1912:1076 "), None);
        assert_eq!(picture("nothing"), None);
        let s = sides([0, 132, 1920, 948], (1920, 1080));
        assert_eq!((s[0], s[1]), (0.0, 0.0));
        assert!((s[2] - 12.22).abs() < 0.01 && (s[3] - 12.22).abs() < 0.01);
    }

    #[test]
    fn finds_bars_in_a_video() {
        let Some(ffmpeg) = tools::get().ffmpeg else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("boxed.mkv");
        let ok = ffmpeg
            .command()
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .arg("testsrc2=s=320x160:r=10:d=12,pad=320:240:0:40")
            .args(["-c:v", "ffv1"])
            .arg(&file)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let s = find(&Source::file(&file), 12.0, (320, 240)).unwrap();
        assert_eq!((s[0], s[1]), (0.0, 0.0));
        assert!(
            (s[2] - 16.7).abs() < 1.0 && (s[3] - 16.7).abs() < 1.0,
            "{s:?}"
        );
    }
}
