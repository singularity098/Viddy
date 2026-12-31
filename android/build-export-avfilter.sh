#!/usr/bin/env bash
# Builds the libavfilter that exports with motion take on Android. The FFmpeg
# that exports there (youtubedl-android's) was made without frei0r, which loads
# native/motion's library; so this is its libavfilter once more, with that, and
# with all of FFmpeg's own filters. Of those that need other libraries it has
# only rubberband (for another speed or pitch), as exports use no others.
# Everything else stays the package's own, so this has to be of the very same
# FFmpeg: checked here. Exports without motion don't use it.
#
#   android/build-export-avfilter.sh FFMPEG.aar ABI TO
#
# Needs ANDROID_NDK_HOME. Does nothing where TO is newer than this and the
# package.
set -euo pipefail

AAR="$1" ABI="$2" TO="$3"
FFMPEG_TAG=n7.1.1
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
unzip -q "$WORK/aar/jni/$ABI/libffmpeg.zip.so" 'usr/lib/*' -d "$WORK/theirs"
THEIRS="$WORK/theirs/usr/lib"
grep -aq "FFmpeg version ${FFMPEG_TAG#n}" "$THEIRS/libavutil.so" ||
  { echo "the package for exports has another FFmpeg than $FFMPEG_TAG: change it here" >&2; exit 1; }

git -c advice.detachedHead=false clone -q --depth 1 -b "$FFMPEG_TAG" \
  https://github.com/FFmpeg/FFmpeg "$WORK/ffmpeg"
header() { # url checksum file
  mkdir -p "$(dirname "$WORK/include/$3")"
  curl -fsSL --retry 4 --retry-all-errors -o "$WORK/include/$3" "$1"
  echo "$2  $WORK/include/$3" | sha256sum -c -
}
header https://raw.githubusercontent.com/dyne/frei0r/v2.3.3/include/frei0r.h \
  91374769efb3f539ca493c992d4f9f9b8ecb71c5d48f26818a3d7b3219ae275e frei0r.h
header https://raw.githubusercontent.com/breakfastquay/rubberband/v4.0.0/rubberband/rubberband-c.h \
  ccdb6fbad995ae924219ea89598b2dafbcea2e4fb4bb5e211b3dde589f7b9453 rubberband/rubberband-c.h
# (Against the package's own rubberband, which finds what it needs there.)
mkdir "$WORK/lib"
cp -L "$THEIRS/librubberband.so" "$WORK/lib/"
cat > "$WORK/lib/rubberband.pc" << END
Name: rubberband
Description: the one in the package
Version: 4.0.0
Libs: -L$WORK/lib -lrubberband
Cflags: -I$WORK/include
END
(
  cd "$WORK/ffmpeg"
  # Its libraries are named with their versions, as on Linux.
  sed -i "s/SHFLAGS='-shared -Wl,-soname,\$(SLIBNAME)'/SHFLAGS='-shared -Wl,-soname,\$(SLIBNAME_WITH_MAJOR)'/" configure
  PKG_CONFIG_LIBDIR="$WORK/lib" ./configure --target-os=android --enable-cross-compile \
    --arch="$ARCH" --cc="$LLVM/$ARCH-linux-android26-clang" \
    --cxx="$LLVM/$ARCH-linux-android26-clang++" --nm="$LLVM/llvm-nm" --ar="$LLVM/llvm-ar" \
    --ranlib="$LLVM/llvm-ranlib" --strip="$LLVM/llvm-strip" --pkg-config=pkg-config \
    --extra-cflags="-I$WORK/include" \
    --extra-ldflags="-L$WORK/lib -Wl,-z,max-page-size=16384 -Wl,--allow-shlib-undefined" \
    --disable-autodetect --disable-programs --disable-doc --disable-x86asm \
    --disable-avcodec --disable-avformat --disable-avdevice \
    --enable-gpl --enable-version3 --enable-shared --disable-static \
    --enable-frei0r --enable-librubberband > /dev/null
  # (Those an export with motion can have, and what FFmpeg adds by itself.)
  for f in bwdif hqdn3d scale fps tpad frei0r setpts select crop pad deband unsharp eq noise setsar \
    minterpolate rubberband format null trim aformat anull aresample atrim hflip vflip \
    transpose rotate; do
    grep -qi "#define CONFIG_${f}_FILTER 1" config_components.h ||
      { echo "FFmpeg leaves out its filter $f" >&2; exit 1; }
  done
  # (What rubberband needs of C++ is in the package's library.)
  sed -i 's/ -lstdc++//g' ffbuild/config.mak
  make -s -j"$(nproc)" libavfilter/libavfilter.so > /dev/null
)
OURS="$WORK/ffmpeg/libavfilter/libavfilter.so"
"$LLVM/llvm-strip" --strip-unneeded "$OURS"

# It goes by the same name; all that the package's has is in ours; and what ours
# asks for is in the package's other libraries (the rest is the system's).
names() { "$LLVM/llvm-nm" -D "$2" "$1" | awk '{ sub(/@@/, "@", $NF); print $NF }' | sort -u; }
soname() { "$LLVM/llvm-readelf" -d "$1" | sed -n 's/.*SONAME.*\[\(.*\)\]/\1/p'; }
needed() { "$LLVM/llvm-readelf" -d "$1" | sed -n 's/.*NEEDED.*\[\(.*\)\]/\1/p' | sort -u; }
gone="$(comm -23 <(names "$THEIRS/libavfilter.so" --defined-only) <(names "$OURS" --defined-only))"
lacks="$(comm -23 <(names "$OURS" --undefined-only | grep -E '^(av|sws|swr|pp|post|ff|rubber)' | sort -u) \
  <(for l in avutil swscale swresample postproc rubberband; do
    names "$THEIRS/lib$l.so" --defined-only
  done | sort -u))"
more="$(comm -23 <(needed "$OURS") <(needed "$THEIRS/libavfilter.so") | grep -vx 'lib\(dl\|m\|c\).so' || true)"
if [ "$(soname "$OURS")" != "$(soname "$THEIRS/libavfilter.so")" ] || [ -n "$gone$lacks$more" ]; then
  printf 'libavfilter does not fit the package for exports.\nName: %s\nGone: %s\nNot in the others: %s\nNeeds: %s\n' \
    "$(soname "$OURS")" "$gone" "$lacks" "$more" >&2
  exit 1
fi
mkdir -p "$(dirname "$TO")"
cp "$OURS" "$TO"
ls -l "$TO"
