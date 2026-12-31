#!/usr/bin/env python3
"""Makes the launcher icon of every theme, in its colours.

    python3 android/icons.py

Azure's (the default) is assets/viddy-icon.svg's own, drawn by hand as
ic_launcher_{background,foreground}.xml; the others are that with the colours
of crates/viddy/ui/theme.slint's themes, as crates/viddy/src/appicon.rs does
it for the desktop. Run it again after changing a theme's colours; a new theme
also needs an alias in AndroidManifest.xml and a line in AppIcon.kt.
"""
import re
from pathlib import Path

here = Path(__file__).resolve().parent
res = here / "app/src/main/res"
looks = here / "app/src/main/java/io/github/singularity098/viddy/ui/Theme.kt"

fore = (res / "drawable/ic_launcher_foreground.xml").read_text()
back = (res / "drawable/ic_launcher_background.xml").read_text()
whole = (res / "mipmap-anydpi-v26/ic_launcher.xml").read_text()


def tile(paint, base, much):
    rgb = [int(paint[i : i + 2], 16) for i in (0, 2, 4)]
    return "#" + "".join(f"{round(p * much + b * (1 - much)):02x}" for p, b in zip(rgb, base))


found = re.findall(r'Look\("([^"]+)", Color\(0xFF(\w{6})\), Color\(0xFF(\w{6})\), Color\(0xFF(\w{6})\)', looks.read_text())
for name, a, b, c in found:
    if name == "Azure":
        continue
    a, b, c = a.lower(), b.lower(), c.lower()
    id = "ic_launcher_" + name.lower().replace(" ", "_")
    text = fore.replace("#3340ff", "#" + a).replace("#2b8cff", "#" + b).replace("#5dffe0", "#" + c)
    (res / f"drawable/{id}_foreground.xml").write_text(text)
    text = back.replace("#131b2c", tile(b, (0x10, 0x10, 0x15), 0.1)).replace("#05070d", tile(b, (4, 4, 6), 0.03))
    (res / f"drawable/{id}_background.xml").write_text(text)
    text = whole.replace("ic_launcher_background", f"{id}_background").replace("ic_launcher_foreground", f"{id}_foreground")
    (res / f"mipmap-anydpi-v26/{id}.xml").write_text(text)
    print(id)
