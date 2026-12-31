#!/usr/bin/env bash
# Puts the Linux package together: dist/NAME/ and dist/NAME.tar.gz, from
# target/release/viddy and build/native/linux (packaging/build-native.sh).
#
#   packaging/package-linux.sh Viddy-<version>-linux-x86_64
set -euo pipefail
name="${1:?the name of the package}"
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
to="dist/$name"
if [ -e "$to" ]; then
  echo "$to exists already: move it away first" >&2
  exit 1
fi
mkdir -p "$to"
cp target/release/viddy "$to/"
strip "$to/viddy"
cp -r build/native/linux/{lib,bin,models} "$to/"
cp README.md LICENSE licenses/GPL-3.0.txt assets/viddy-icon.svg \
  packaging/linux/{viddy.desktop,viddy-video.xml,install.sh} "$to/"
# The icons, laid out as an icon theme: the app's, and one for each type of file.
theme="$to/icons/hicolor"
mkdir -p "$theme/scalable/apps" "$theme/scalable/mimetypes"
cp assets/viddy-icon.svg "$theme/scalable/apps/viddy.svg"
for f in assets/icons/file-icons/svg/*.svg; do
  cp "$f" "$theme/scalable/mimetypes/viddy-$(basename "$f")"
done
for d in assets/icons/app-icon/png/*/; do
  size="$(basename "$d")"
  mkdir -p "$theme/${size}x$size/apps"
  cp "$d"*.png "$theme/${size}x$size/apps/viddy.png"
done
for d in assets/icons/file-icons/png/*/; do
  size="$(basename "$d")"
  mkdir -p "$theme/${size}x$size/mimetypes"
  for f in "$d"*.png; do
    ext="$(basename "$f" .png)"
    cp "$f" "$theme/${size}x$size/mimetypes/viddy-${ext%%-*}.png"
  done
done
chmod +x "$to/viddy" "$to/install.sh" "$to"/bin/*
tar -C dist -czf "dist/$name.tar.gz" "$name"
ls -l "dist/$name.tar.gz"
