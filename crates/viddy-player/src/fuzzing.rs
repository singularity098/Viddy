//! What the fuzz targets call (`fuzz/`): mpv's answers, which carry what a
//! file says of itself (names of tracks and chapters, its numbers).

/// Any bytes at all must neither panic nor take long.
pub fn mpv_says(data: &[u8]) {
    let all = String::from_utf8_lossy(data);
    let _ = (
        crate::tracks(&all),
        crate::chapters(&all),
        crate::titles(&all),
    );
    let (a, b) = all.split_once('\n').unwrap_or((&all, ""));
    let _ = (crate::short_codec(a), crate::new_enough(a));
    crate::details::fuzz(a, b, data.len() as f64 - 8.0);
}
