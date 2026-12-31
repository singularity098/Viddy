//! Times as people read them.

/// `0:07`, `12:34`, `1:02:03`.
pub fn clock(seconds: f64) -> String {
    let s = if seconds.is_finite() {
        seconds.max(0.0) as u64
    } else {
        0
    };
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// `1.4 GB`.
pub fn size(bytes: u64) -> String {
    let mut v = bytes as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if v < 1000.0 {
            return match unit {
                "B" | "KB" => format!("{v:.0} {unit}"),
                _ => format!("{v:.1} {unit}"),
            };
        }
        v /= 1000.0;
    }
    format!("{v:.1} TB")
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_well() {
        assert_eq!(super::clock(7.9), "0:07");
        assert_eq!(super::clock(754.0), "12:34");
        assert_eq!(super::clock(3723.0), "1:02:03");
        assert_eq!(super::clock(f64::NAN), "0:00");
        assert_eq!(super::size(1_400_000_000), "1.4 GB");
        assert_eq!(super::size(900), "900 B");
    }
}
