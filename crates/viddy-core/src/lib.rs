//! Viddy without a face: everything that is neither drawing nor playing.
//! The desktop app, the Android app and (later) a VR one sit on top of this
//! crate and `viddy-player`, and hold no logic of their own beyond showing it.

pub mod bars;
pub mod browse;
pub mod camera;
#[cfg(not(target_os = "android"))]
pub mod disc;
pub mod enhance;
pub mod estimate;
pub mod export;
pub mod files;
pub mod formats;
#[cfg(fuzzing)]
pub mod fuzzing;
pub mod lang;
pub mod online;
pub mod own_shaders;
pub mod presets;
pub mod probe;
pub mod process;
pub mod settings;
pub mod smb;
pub mod sniff;
pub mod subs;
pub mod time;
pub mod tools;
pub mod ttml;
pub mod vapoursynth;
pub mod view;

/// "Version 0.1.0 · Build 12 · Dev", as About shows it: CI's build number
/// and channel, or a local build.
pub fn version_line() -> String {
    let version = env!("CARGO_PKG_VERSION");
    match (option_env!("APP_BUILD"), option_env!("APP_CHANNEL")) {
        (Some(b), Some("dev")) if !b.is_empty() => {
            format!("Version {version} · Build {b} · Dev")
        }
        (Some(b), _) if !b.is_empty() => format!("Version {version} · Build {b}"),
        _ => format!("Version {version} · Local build"),
    }
}
