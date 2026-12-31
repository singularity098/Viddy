#!/usr/bin/env bash
# Builds the one library of mpv's FFmpeg that its Android package has without
# anything in it: libavfilter, with the two filters that make one picture of
# two (a 360° camera's file holds the sphere in halves). Everything else stays
# the package's own, so this has to be of the very same FFmpeg: checked here.
#
#   android/build-avfilter.sh MPV.aar ABI TO
#
# Needs ANDROID_NDK_HOME. Does nothing where TO is newer than this and the
# package.
set -euo pipefail

AAR="$1" ABI="$2" TO="$3"
FFMPEG_TAG=n9.0.2
: "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME to the Android NDK}"
if [ "$TO" -nt "$0" ] && [ "$TO" -nt "$AAR" ]; then exit 0; fi

case "$ABI" in
  arm64-v8a) ARCH=aarch64 ;;
  x86_64) ARCH=x86_64 ;;
  *) echo "no libavfilter for $ABI" >&2 && exit 1 ;;
esac
LLVM="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

unzip -q "$AAR" "jni/$ABI/*" -d "$WORK/aar"
THEIRS="$WORK/aar/jni/$ABI"
grep -aq "FFmpeg version $FFMPEG_TAG" "$THEIRS/libavutil.so" ||
  { echo "mpv's package has another FFmpeg than $FFMPEG_TAG: change it here" >&2; exit 1; }

git -c advice.detachedHead=false clone -q --depth 1 -b "$FFMPEG_TAG" \
  https://github.com/FFmpeg/FFmpeg "$WORK/ffmpeg"
(
  cd "$WORK/ffmpeg"
  ./configure --target-os=android --enable-cross-compile --arch="$ARCH" \
    --cc="$LLVM/$ARCH-linux-android26-clang" --nm="$LLVM/llvm-nm" --ar="$LLVM/llvm-ar" \
    --ranlib="$LLVM/llvm-ranlib" --strip="$LLVM/llvm-strip" \
    --extra-ldflags="-Wl,-z,max-page-size=16384" \
    --disable-all --disable-autodetect --disable-x86asm --enable-gpl --enable-version3 \
    --enable-shared --disable-static --enable-avfilter --enable-filter=hstack,vstack > /dev/null
  make -s -j"$(nproc)" libavfilter/libavfilter.so > /dev/null
)
OURS="$WORK/ffmpeg/libavfilter/libavfilter.so"
"$LLVM/llvm-strip" --strip-unneeded "$OURS"

# All that the package's has is in ours, and what ours asks for in the
# package's libavutil (the rest is the system's).
names() { "$LLVM/llvm-nm" -D "$2" "$1" | awk '{ sub(/@@/, "@", $NF); print $NF }' | sort -u; }
gone="$(comm -23 <(names "$THEIRS/libavfilter.so" --defined-only) <(names "$OURS" --defined-only))"
lacks="$(comm -23 <(names "$OURS" --undefined-only | grep -E '^av' | sort -u) \
  <(names "$THEIRS/libavutil.so" --defined-only))"
if [ -n "$gone$lacks" ]; then
  printf 'libavfilter does not fit the package.\nGone: %s\nNot in libavutil: %s\n' "$gone" "$lacks" >&2
  exit 1
fi
mkdir -p "$(dirname "$TO")"
cp "$OURS" "$TO"
ls -l "$TO"
