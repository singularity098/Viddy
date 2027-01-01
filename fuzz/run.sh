#!/usr/bin/env bash
# Fuzzes Viddy, only when asked to:
#
#   fuzz/run.sh                  everything, a minute for each
#   fuzz/run.sh -t 600           ten minutes for each
#   fuzz/run.sh media probe      only these ("media": broken files into the player)
#   fuzz/run.sh --list
#
# The parser targets (fuzz_targets/) need the nightly toolchain and cargo-fuzz:
#   rustup toolchain install nightly && cargo install cargo-fuzz --locked
# "media" needs libmpv, ffmpeg and ffprobe, as the tests do. It takes those of
# build/native/linux (packaging/build-native.sh) or VIDDY_BUNDLE, if there.
#
# What fails is kept: a parser's input in fuzz/artifacts/<target>/ (run it
# again with `cargo +nightly fuzz run <target> <file>`), a media file in
# fuzz/artifacts/media/ (again with `fuzz/run.sh --file <file>`).
set -euo pipefail
cd "$(dirname "$0")/.."

seconds=60
targets=()
file=
list() {
  sed -n 's|^path = "fuzz_targets/\(.*\)\.rs"$|\1|p' fuzz/Cargo.toml
  echo media
}
while [ $# -gt 0 ]; do
  case "$1" in
    -t) seconds="$2"; shift 2 ;;
    --file) file="$(realpath "$2")"; targets=(media); shift 2 ;;
    --list) list; exit ;;
    -h | --help) sed -n '2,/^set -/{/^set -/d;s/^# \{0,1\}//;p}' "$0"; exit ;;
    *) list | grep -qx "$1" || { echo "no target $1 (see --list)" >&2; exit 2; }
       targets+=("$1"); shift ;;
  esac
done
[ ${#targets[@]} -gt 0 ] || mapfile -t targets < <(list)

# The package's mpv, FFmpeg and filters, if they are built: what most people run.
if [ -z "${VIDDY_BUNDLE:-}" ] && [ -f build/native/linux/lib/libmpv.so.2 ]; then
  export VIDDY_BUNDLE="$PWD/build/native/linux"
fi

failed=()
for t in "${targets[@]}"; do
  echo "=== $t"
  if [ "$t" = media ]; then
    SVT_LOG=1 VIDDY_FUZZ_SECONDS="$seconds" VIDDY_FUZZ_FILE="$file" \
      VIDDY_FUZZ_OUT="$PWD/fuzz/artifacts/media" \
      cargo test --release -p viddy-player --test broken -- --ignored --nocapture ||
      failed+=("$t")
    continue
  fi
  mkdir -p "fuzz/corpus/$t"
  # (A single input that takes 10 s is a hang: a person would be waiting.)
  cargo +nightly fuzz run "$t" "fuzz/corpus/$t" "fuzz/seeds/$t" -- \
    -max_total_time="$seconds" -timeout=10 -max_len=65536 -rss_limit_mb=2048 ||
    failed+=("$t")
done

if [ ${#failed[@]} -gt 0 ]; then
  echo "FAILED: ${failed[*]} (see fuzz/artifacts)" >&2
  exit 1
fi
echo "All passed."
