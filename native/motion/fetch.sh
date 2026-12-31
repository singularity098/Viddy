#!/usr/bin/env bash
# Fetches what the motion filter is made of: MVTools' source, and VapourSynth's
# headers (nothing else of it is used).   native/motion/fetch.sh FOLDER
set -euo pipefail
to="$1"
MVTOOLS_COMMIT=ed90ee9f58eba00f7b08c93958aa93424dd433ba   # v29
VAPOURSYNTH_COMMIT=5534fe0e6c095da8d67b5ec6c7448f334d00bccf # R83
get() { # url commit folder
  [ -f "$3/.git/viddy-ready" ] && [ "$(cat "$3/.git/viddy-ready")" = "$2" ] && return
  git init -q "$3"
  git -C "$3" fetch -q --depth 1 "$1" "$2"
  git -C "$3" checkout -q -f FETCH_HEAD
  echo "$2" > "$3/.git/viddy-ready"
}
mkdir -p "$to"
get https://github.com/dubhater/vapoursynth-mvtools "$MVTOOLS_COMMIT" "$to/mvtools"
get https://github.com/vapoursynth/vapoursynth "$VAPOURSYNTH_COMMIT" "$to/vapoursynth"
