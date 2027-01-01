#!/bin/sh
# Installs Viddy for the current user (into ~/.local), or for everyone when
# run as root with PREFIX=/usr/local. Run it from the unpacked package:
#
#   ./install.sh               or   sudo PREFIX=/usr/local ./install.sh
#   ./install.sh --uninstall   takes it away again (settings stay)
#
# Viddy also runs without this, straight from its folder: this adds the menu
# entry, the `viddy` command, and the file types with their icons.
set -e
here=$(cd "$(dirname "$0")" && pwd)
prefix="${PREFIX:-$HOME/.local}"
if [ -n "$PREFIX" ]; then share="$PREFIX/share"; else share="${XDG_DATA_HOME:-$HOME/.local/share}"; fi
app="$prefix/lib/viddy"

refresh() {
  command -v update-mime-database >/dev/null && update-mime-database "$share/mime" || true
  command -v update-desktop-database >/dev/null && update-desktop-database "$share/applications" 2>/dev/null || true
  # KDE's list of programs and what they open.
  for k in kbuildsycoca6 kbuildsycoca5; do
    command -v "$k" >/dev/null && "$k" >/dev/null 2>&1 || true
  done
  command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t -f "$share/icons/hicolor" 2>/dev/null || true
}

# What an earlier install put there, and nothing else.
clear_app() {
  if [ -f "$app/viddy" ]; then
    rm -rf "${app:?}/lib" "${app:?}/bin" "${app:?}/models"
    rm -f "$app/viddy" "$app/LICENSE" "$app/GPL-3.0.txt" "$app/LGPL-3.0.txt" "$app/README.md"
    rmdir "$app" 2>/dev/null || true
  fi
}

if [ "$1" = --uninstall ]; then
  clear_app
  [ -L "$prefix/bin/viddy" ] && rm -f "$prefix/bin/viddy"
  rm -f "$share/applications/viddy.desktop" "$share/mime/packages/viddy-video.xml"
  rm -f "$share"/icons/hicolor/*/apps/viddy.svg "$share"/icons/hicolor/*/apps/viddy.png \
    "$share"/icons/hicolor/*/mimetypes/viddy-*.svg "$share"/icons/hicolor/*/mimetypes/viddy-*.png
  refresh
  echo "Viddy is gone from $prefix"
  exit 0
fi
if [ "$here" = "$app" ]; then
  echo "This is the installed copy: run install.sh from an unpacked package." >&2
  exit 1
fi

clear_app
mkdir -p "$app" "$prefix/bin" "$share/mime/packages" "$share/applications" "$share/icons"
cp -r "$here/viddy" "$here/lib" "$here/models" "$here/LICENSE" "$here/GPL-3.0.txt" "$here/LGPL-3.0.txt" "$here/README.md" "$app/"
# (The light package has no programs of its own.)
if [ -d "$here/bin" ]; then cp -r "$here/bin" "$app/"; fi
ln -sf "$app/viddy" "$prefix/bin/viddy"
cp "$here/viddy-video.xml" "$share/mime/packages/"
cp -r "$here/icons/." "$share/icons/"
# (With its whole path: ~/.local/bin is not in every menu's PATH.)
sed "s|^Exec=viddy|Exec=\"$app/viddy\"|" "$here/viddy.desktop" > "$share/applications/viddy.desktop"
refresh
if [ ! -d "$here/bin" ]; then
  missing=""
  # (ldconfig is not in every user's PATH.)
  PATH="$PATH:/usr/sbin:/sbin" ldconfig -p 2>/dev/null | grep -q 'libmpv\.so\.2' || missing="$missing mpv"
  for p in ffmpeg yt-dlp; do
    command -v "$p" >/dev/null || missing="$missing $p"
  done
  command -v qjs >/dev/null || command -v deno >/dev/null || missing="$missing quickjs-ng"
  if [ -n "$missing" ]; then
    echo "This is the light Viddy, which uses your system's programs. Still to be installed:$missing"
    if command -v pacman >/dev/null; then echo "  sudo pacman -S --needed$missing"; fi
  fi
fi
echo "Installed into $prefix. Start it from the menu, or with: $prefix/bin/viddy"
