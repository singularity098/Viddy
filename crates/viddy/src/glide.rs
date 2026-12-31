//! The position between the times the player tells it, so that its marker
//! moves at every frame of the display. (Android's is `Glide.kt`: the same.)

/// Runs on at the video's speed, and what it is off by goes little by
/// little; only a seek makes it jump. In seconds.
#[derive(Debug, Default)]
pub(crate) struct Glide {
    at: f64,
    told: f64,
    /// Played since then.
    since: f64,
    /// When the last frame was.
    last: f64,
}

impl Glide {
    /// Where it is in the frame at `now`, while it plays at `speed`.
    pub(crate) fn frame(&mut self, now: f64, position: f64, speed: f64) -> f64 {
        let dt = (now - self.last).clamp(0.0, 0.25);
        self.last = now;
        let far = 0.25 * speed.max(1.0);
        if position != self.told {
            self.told = position;
            self.since = 0.0;
        } else {
            // (Not on and on, should the video be stuck.)
            self.since = (self.since + dt * speed).min(far);
        }
        self.at += dt * speed;
        let off = self.told + self.since - self.at;
        self.at += if off.abs() > far {
            off
        } else {
            off * (1.0 - (-dt / 0.3).exp())
        };
        self.at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Told ten times a second, rounded down, it still moves evenly at 120.
    #[test]
    fn even() {
        for speed in [0.25, 1.0, 2.0] {
            let mut g = Glide::default();
            let mut before = 0.0;
            for i in 0..1200 {
                let t = i as f64 / 120.0;
                let told = (t * speed * 10.0 + 1e-9).floor() / 10.0;
                let at = g.frame(t, told, speed);
                if i > 240 {
                    let step = (at - before) * 120.0 / speed;
                    assert!((0.6..1.4).contains(&step), "{speed}: {step} at {t}");
                    assert!((at - t * speed).abs() < 0.12, "{speed}: {at} at {t}");
                }
                before = at;
            }
        }
    }

    #[test]
    fn seeks_and_stalls() {
        let mut g = Glide::default();
        g.frame(0.0, 5.0, 1.0);
        assert_eq!(g.frame(0.01, 90.0, 1.0), 90.0);
        for i in 0..500 {
            g.frame(0.02 + i as f64 / 100.0, 90.0, 1.0);
        }
        assert!((90.0..90.5).contains(&g.at), "{}", g.at);
    }
}
