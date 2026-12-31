//! Viddy's icon in the colours of the theme: in the window, for the window
//! manager, and in the menu where Viddy is installed for this user.

use slint::winit_030::winit::window::{Icon, Window};
use slint::{Color, Image};
use std::path::Path;

const ICON: &str = include_str!("../../../assets/viddy-icon.svg");
/// The theme the icon was drawn for.
const ITS_OWN: &str = "Azure";

/// The icon with a theme's paint in it, and its tile tinted to match.
pub fn svg(theme: &str, paint: [Color; 3]) -> String {
    if theme == ITS_OWN {
        return ICON.into();
    }
    let hex = |c: Color| format!("#{:02x}{:02x}{:02x}", c.red(), c.green(), c.blue());
    let tile = |dark: (u8, u8, u8), much: f32| {
        let (r, g, b) = dark;
        hex(paint[1].mix(&Color::from_rgb_u8(r, g, b), much))
    };
    ICON.replace("#3340ff", &hex(paint[0]))
        .replace("#2b8cff", &hex(paint[1]))
        .replace("#5dffe0", &hex(paint[2]))
        .replace("#131b2c", &tile((0x10, 0x10, 0x15), 0.1))
        .replace("#05070d", &tile((0x04, 0x04, 0x06), 0.03))
}

pub fn image(svg: &str) -> Image {
    Image::load_from_svg_data(svg.as_bytes()).unwrap_or_else(|e| {
        log::warn!("the icon could not be drawn: {e:?}");
        Image::default()
    })
}

/// (Slint only gives the window manager an icon that is a file.)
pub fn put_on(window: &Window, image: &Image) {
    let Some(p) = image.to_rgba8() else { return };
    // Half the size it is drawn at: as large as anything shows it.
    let (w, h) = (p.width() as usize, p.height() as usize);
    let from = p.as_bytes();
    let mut small = Vec::with_capacity(w * h);
    for y in 0..h / 2 {
        for x in 0..w / 2 {
            for c in 0..4 {
                let at = |dx, dy| from[((y * 2 + dy) * w + x * 2 + dx) * 4 + c] as u32;
                small.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4) as u8);
            }
        }
    }
    match Icon::from_rgba(small, w as u32 / 2, h as u32 / 2) {
        Ok(i) => window.set_window_icon(Some(i)),
        Err(e) => log::warn!("the window's icon: {e}"),
    }
}

/// The entry in the user's menu shows the same icon. (One for everybody is
/// left as it is.)
pub fn put_in_menu(theme: &str, svg: &str) {
    if std::env::var_os("VIDDY_HOME").is_some() {
        return;
    }
    let Some(entry) = crate::desktop::data_home().map(|d| d.join("applications/viddy.desktop"))
    else {
        return;
    };
    let file = viddy_core::settings::data_dir().join(format!(
        "icon-{}.svg",
        theme.to_lowercase().replace(' ', "-")
    ));
    if let Err(e) = menu(&entry, &file, (theme != ITS_OWN).then_some(svg)) {
        log::warn!("the icon in the menu stays as it is: {e}");
    }
}

fn menu(entry: &Path, file: &Path, svg: Option<&str>) -> std::io::Result<()> {
    let Ok(old) = std::fs::read_to_string(entry) else {
        return Ok(());
    };
    let to = match svg {
        Some(_) => format!("Icon={}", file.display()),
        None => "Icon=viddy".into(),
    };
    let dir = file.parent().unwrap_or(Path::new("")).display().to_string();
    let ours = |l: &str| {
        l.strip_prefix("Icon=")
            .is_some_and(|i| i == "viddy" || i.starts_with(&dir))
    };
    let new: String = old
        .lines()
        .map(|l| if ours(l) { to.as_str() } else { l })
        .flat_map(|l| [l, "\n"])
        .collect();
    if let Some(svg) = svg.filter(|_| new.contains(&to)) {
        if std::fs::read_to_string(file).ok().as_deref() != Some(svg) {
            std::fs::create_dir_all(file.parent().unwrap_or(Path::new("/")))?;
            std::fs::write(file, svg)?;
        }
    }
    if new != old {
        std::fs::write(entry, new)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREEN: Color = Color::from_rgb_u8(0, 255, 0);

    #[test]
    fn takes_the_colours() {
        assert_eq!(svg("Azure", [GREEN; 3]), ICON);
        let s = svg("Moss", [GREEN; 3]);
        for old in ["#3340ff", "#2b8cff", "#5dffe0", "#131b2c", "#05070d"] {
            assert!(ICON.contains(old) && !s.contains(old), "{old}");
        }
        assert!(s.contains("#00ff00") && s.contains("#0e2813"), "{s}");
        assert_eq!(image(&s).size().width, 512);
    }

    #[test]
    fn changes_only_its_own_line_in_the_menu() {
        let d = tempfile::tempdir().unwrap();
        let entry = d.path().join("viddy.desktop");
        let file = d.path().join("data/icon-moss.svg");
        menu(&entry, &file, Some("<svg/>")).unwrap();
        assert!(!entry.exists() && !file.exists());
        std::fs::write(&entry, "Exec=viddy\nIcon=viddy\nName=Viddy\n").unwrap();
        menu(&entry, &file, Some("<svg/>")).unwrap();
        let t = std::fs::read_to_string(&entry).unwrap();
        assert_eq!(
            t,
            format!("Exec=viddy\nIcon={}\nName=Viddy\n", file.display())
        );
        assert!(file.exists());
        menu(&entry, &file, None).unwrap();
        let t = std::fs::read_to_string(&entry).unwrap();
        assert_eq!(t, "Exec=viddy\nIcon=viddy\nName=Viddy\n");
        // Somebody else's choice.
        std::fs::write(&entry, "Icon=mine\n").unwrap();
        menu(&entry, &file, Some("<svg/>")).unwrap();
        assert_eq!(std::fs::read_to_string(&entry).unwrap(), "Icon=mine\n");
    }
}
