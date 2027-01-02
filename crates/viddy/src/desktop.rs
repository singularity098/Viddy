//! Fitting in on the desktop: which window system to use, the desktop entry
//! that lets a Wayland compositor show Viddy's icon.

use std::path::{Path, PathBuf};

/// The id the window gives the window manager (Wayland app id, X11
/// WM_CLASS); desktop entries and taskbars match it to `viddy.desktop`.
pub const APP_ID: &str = "viddy";

static ON_WAYLAND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The window is one of Wayland's own, which can do less.
pub fn on_wayland() -> bool {
    ON_WAYLAND.load(std::sync::atomic::Ordering::Relaxed)
}

/// Picks the winit backend: through XWayland on a Wayland desktop, unless
/// native Wayland is asked for (in Settings, or `VIDDY_WAYLAND=1`).
pub fn select_backend(native_wayland: bool) {
    let native_wayland = match std::env::var("VIDDY_WAYLAND").as_deref() {
        Ok("1") | Ok("true") => true,
        Ok("0") | Ok("false") => false,
        _ => native_wayland,
    };
    let mut selector = slint::BackendSelector::new()
        .backend_name("winit".into())
        // Not OpenGL ES, Slint's own choice: mpv has no compute shaders
        // there, which some of the shaders people have are made of.
        .require_opengl()
        .with_winit_window_attributes_hook(window_attributes);
    {
        let on_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
        let has_x11 = std::env::var_os("DISPLAY").is_some();
        if on_wayland && has_x11 && !native_wayland {
            use slint::winit_030::winit::platform::x11::EventLoopBuilderExtX11;
            let mut b = slint::winit_030::winit::event_loop::EventLoop::<
                slint::winit_030::SlintEvent,
            >::with_user_event();
            b.with_x11();
            selector = selector.with_winit_event_loop_builder(b);
            log::info!("using XWayland (file drops and the window icon work there)");
        } else if on_wayland {
            ON_WAYLAND.store(true, std::sync::atomic::Ordering::Relaxed);
            install_desktop_entry();
        }
    }
    if let Err(e) = selector.select() {
        log::warn!("could not set up the window system as asked: {e}");
    }
}

fn window_attributes(
    a: slint::winit_030::winit::window::WindowAttributes,
) -> slint::winit_030::winit::window::WindowAttributes {
    {
        use slint::winit_030::winit::platform::{wayland, x11};
        let a = wayland::WindowAttributesExtWayland::with_name(a, APP_ID, APP_ID);
        x11::WindowAttributesExtX11::with_name(a, APP_ID, "Viddy")
    }
}

pub fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
}

/// The program to start Viddy with.
fn this_program() -> Option<PathBuf> {
    // An AppImage is run through $APPIMAGE; the binary itself would be gone
    // once it exits.
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
}

/// A program as a desktop entry's `Exec` has it.
fn quoted(program: &Path) -> String {
    let mut out = String::from("\"");
    for c in program.to_string_lossy().chars() {
        match c {
            // (Once for the quotes, and once more for the entry's strings.)
            '\\' => out.push_str("\\\\\\\\"),
            '"' | '`' | '$' => {
                out.push_str("\\\\");
                out.push(c);
            }
            '%' => out.push_str("%%"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The user's own menu entry may name a program that is gone (an unpacked
/// package since deleted or moved), or only `viddy`, which file managers
/// look for in fewer places than a terminal does: files would not open from
/// there. It then gets the program that runs now. (One for everybody is
/// left as it is.)
pub fn mend_desktop_entry() {
    if std::env::var_os("VIDDY_HOME").is_some() {
        return;
    }
    let (Some(data), Some(exe)) = (data_home(), this_program()) else {
        return;
    };
    let entry = data.join("applications/viddy.desktop");
    let Ok(old) = std::fs::read_to_string(&entry) else {
        return;
    };
    let Some(new) = mended(&old, &exe) else {
        return;
    };
    match std::fs::write(&entry, new) {
        Ok(()) => log::info!("{} starts {} now", entry.display(), exe.display()),
        Err(e) => log::warn!("could not mend {}: {e}", entry.display()),
    }
}

/// The entry with `exe` in place of a program that can't be found; `None`
/// where there is nothing to mend.
fn mended(entry: &str, exe: &Path) -> Option<String> {
    let line = entry.lines().find(|l| l.starts_with("Exec="))?;
    let command = &line["Exec=".len()..];
    let (program, rest) = match command.strip_prefix('"') {
        Some(c) => c.split_once('"')?,
        None => command.split_at(command.find(' ').unwrap_or(command.len())),
    };
    // (With anything escaped in it, or another program before Viddy, it is
    // not for us to judge.)
    let path = Path::new(program);
    if program.contains(['\\', '%']) || path.file_name()? != "viddy" {
        return None;
    }
    let lost = program == "viddy" || (path.is_absolute() && !path.is_file());
    let new = format!("Exec={}{rest}", quoted(exe));
    (lost && new != line).then(|| entry.replacen(line, &new, 1))
}

/// On Wayland a window has no icon of its own: the compositor shows the one
/// of the desktop entry matching its app id. When no `viddy.desktop` is
/// installed (an AppImage, or `cargo run`), one is written to the user's
/// applications folder, with the icon beside it in the icon theme.
fn install_desktop_entry() {
    let Some(data_home) = data_home() else {
        return;
    };
    let data_dirs =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    let installed = std::iter::once(data_home.clone())
        .chain(
            data_dirs
                .split(':')
                .filter(|d| !d.is_empty())
                .map(PathBuf::from),
        )
        .any(|d| d.join("applications/viddy.desktop").is_file());
    if installed {
        return;
    }
    let Some(exe) = this_program() else { return };
    let icon_dir = data_home.join("icons/hicolor/scalable/apps");
    let apps = data_home.join("applications");
    let entry = include_str!("../../../packaging/linux/viddy.desktop")
        .replace("Exec=viddy %U", &format!("Exec={} %U", quoted(&exe)));
    let result = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(&icon_dir)?;
        std::fs::write(
            icon_dir.join("viddy.svg"),
            include_bytes!("../../../assets/viddy-icon.svg"),
        )?;
        std::fs::create_dir_all(&apps)?;
        std::fs::write(apps.join("viddy.desktop"), entry)
    })();
    match result {
        Ok(()) => log::info!("installed {}", apps.join("viddy.desktop").display()),
        Err(e) => log::warn!("could not install a desktop entry: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mends_only_what_is_lost() {
        let d = tempfile::tempdir().unwrap();
        let there = d.path().join("viddy");
        std::fs::write(&there, "").unwrap();
        let new = Path::new("/new place/viddy");
        let entry = |exec: &str| format!("[Desktop Entry]\nExec={exec}\nIcon=viddy\n");
        let good = entry("\"/new place/viddy\" %U");
        for lost in ["viddy %U", "/gone/viddy %U", "\"/gone for good/viddy\" %U"] {
            assert_eq!(mended(&entry(lost), new).as_ref(), Some(&good), "{lost}");
        }
        assert_eq!(
            mended(&entry("viddy --fullscreen %U"), new),
            Some(entry("\"/new place/viddy\" --fullscreen %U"))
        );
        // One that works, and what somebody made of it.
        for fine in [
            format!("\"{}\" %U", there.display()),
            format!("{} %U", there.display()),
            "env VIDDY_WAYLAND=1 viddy %U".into(),
            "/gone/wrapper.sh %U".into(),
        ] {
            assert_eq!(mended(&entry(&fine), new), None, "{fine}");
        }
        assert_eq!(mended("Icon=viddy\n", new), None);
    }

    #[test]
    fn quotes_programs() {
        assert_eq!(quoted(Path::new("/a b/viddy")), "\"/a b/viddy\"");
        assert_eq!(quoted(Path::new("/5%$/viddy")), "\"/5%%\\\\$/viddy\"");
    }
}
