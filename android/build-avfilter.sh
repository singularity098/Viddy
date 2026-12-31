#!/usr/bin/env bash
# Builds the one library of mpv's FFmpeg that its Android package has without
# anything in it: libavfilter, with the two filters that make one picture of
# two (a 360° camera's file holds the sphere in halves), those that repair the
# picture (bwdif, fieldmatch, decimate, deblock, hqdn3d, deshake), those of the
# sound's effects (`sound_filters` in crates/viddy-core/src/enhance.rs), and
# those that the motion takes (`interpolation_filters` in crates/viddy-core/src/enhance.rs), of
# which frei0r loads native/motion's library. Everything else stays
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
# (All of frei0r it is built with.)
FREI0R=https://raw.githubusercontent.com/dyne/frei0r/v2.3.3/include/frei0r.h
FREI0R_SHA=91374769efb3f539ca493c992d4f9f9b8ecb71c5d48f26818a3d7b3219ae275e
mkdir "$WORK/include"
curl -fsSL --retry 4 --retry-all-errors -o "$WORK/include/frei0r.h" "$FREI0R"
echo "$FREI0R_SHA  $WORK/include/frei0r.h" | sha256sum -c -
FILTERS=hstack,vstack,bwdif,hqdn3d,format,scale,fps,tpad,frei0r,setpts,select
FILTERS+=,fieldmatch,decimate,deblock,deshake
FILTERS+=,aformat,aresample,afftdn,equalizer,pan,stereotools,acompressor,alimiter
# (deshake compares blocks of the picture with a part of libavutil that the
# package's is built without, where it only answers that it can't: ours takes
# its own copy.)
cat > "$WORK/ffmpeg/libavfilter/viddy_pixelutils.c" <<'END'
#include "libavutil/pixelutils.c"
END
echo 'OBJS += viddy_pixelutils.o' >> "$WORK/ffmpeg/libavfilter/Makefile"
# (Its NEON code; on x86 it is built without any.)
if [ "$ARCH" = aarch64 ]; then
  echo '#include "libavutil/aarch64/pixelutils_neon.S"' > "$WORK/ffmpeg/libavfilter/viddy_pixelutils_neon.S"
  echo 'OBJS += viddy_pixelutils_neon.o' >> "$WORK/ffmpeg/libavfilter/Makefile"
fi
(
  cd "$WORK/ffmpeg"
  ./configure --target-os=android --enable-cross-compile --arch="$ARCH" \
    --cc="$LLVM/$ARCH-linux-android26-clang" --nm="$LLVM/llvm-nm" --ar="$LLVM/llvm-ar" \
    --ranlib="$LLVM/llvm-ranlib" --strip="$LLVM/llvm-strip" \
    --extra-ldflags="-Wl,-z,max-page-size=16384" \
    --disable-all --disable-autodetect --disable-x86asm --enable-gpl --enable-version3 \
    --extra-cflags="-I$WORK/include" --enable-shared --disable-static \
    --enable-avfilter --enable-swscale --enable-swresample --enable-frei0r --enable-filter="$FILTERS" > /dev/null
  for f in ${FILTERS//,/ }; do
    grep -qi "#define CONFIG_${f}_FILTER 1" config_components.h ||
      { echo "FFmpeg leaves out its filter $f" >&2; exit 1; }
  done
  make -s -j"$(nproc)" libavfilter/libavfilter.so > /dev/null
)
OURS="$WORK/ffmpeg/libavfilter/libavfilter.so"
if "$LLVM/llvm-nm" -D --undefined-only "$OURS" | grep -q av_pixelutils; then
  echo "libavfilter would ask the package's libavutil to compare blocks: it can't" >&2
  exit 1
fi
"$LLVM/llvm-strip" --strip-unneeded "$OURS"

# All that the package's has is in ours, and what ours asks for in the
# package's libavutil, libswscale and libswresample (the rest is the system's).
names() { "$LLVM/llvm-nm" -D "$2" "$1" | awk '{ sub(/@@/, "@", $NF); print $NF }' | sort -u; }
gone="$(comm -23 <(names "$THEIRS/libavfilter.so" --defined-only) <(names "$OURS" --defined-only))"
lacks="$(comm -23 <(names "$OURS" --undefined-only | grep -E '^(av|sws|swr|ff)' | sort -u) \
  <(for l in avutil swscale swresample; do names "$THEIRS/lib$l.so" --defined-only; done | sort -u))"
if [ -n "$gone$lacks" ]; then
  printf 'libavfilter does not fit the package.\nGone: %s\nNot in the others: %s\n' "$gone" "$lacks" >&2
  exit 1
fi
mkdir -p "$(dirname "$TO")"
cp "$OURS" "$TO"
ls -l "$TO"
