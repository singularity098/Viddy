#!/usr/bin/env bash
# Checks that every library the unpacked package needs is either in it or
# one every Linux desktop has: anything else would keep Viddy from starting
# on some systems.   packaging/check-package.sh dist/Viddy-…
set -euo pipefail
dir="${1:?the unpacked package}"
system='^(ld-linux.*|libc|libm|libmvec|libdl|libpthread|librt|libgcc_s|libstdc\+\+|libresolv|libz|libGL|libEGL|libGLX|libGLdispatch|libOpenGL|libX11|libxcb|libXau|libXdmcp|libfontconfig|libfreetype|libexpat|libuuid|libvulkan|libpng16|libbrotli.*)\.so'
bad=0
while read -r file; do
  while read -r need; do
    [ -n "$need" ] || continue
    [[ "$need" =~ $system ]] && continue
    [ -e "$dir/lib/$need" ] || [ -e "$dir/lib/fallback/$need" ] && continue
    echo "::error::$(basename "$file") needs $need, which may be missing on users' systems"
    bad=1
  done < <(readelf -d "$file" 2> /dev/null | sed -n 's/.*Shared library: \[\(.*\)\]/\1/p')
done < <(find "$dir" \( -path "$dir/viddy" -o -path "$dir/lib/*" -o -path "$dir/bin/*" \) -type f)
[ "$bad" = 0 ] && echo "Every library is there."
VIDDY_BUNDLE="$dir" "$dir/viddy" --version
# (The light package has no programs of its own.)
if [ -d "$dir/bin" ]; then
  "$dir/bin/yt-dlp" --version
  LD_LIBRARY_PATH="$dir/lib" "$dir/bin/ffmpeg" -hide_banner -version | head -1
fi
exit "$bad"
