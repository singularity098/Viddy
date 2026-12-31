#!/usr/bin/env bash
# Builds Viddy's APK: the Rust engine with cargo-ndk, its Kotlin bindings
# with UniFFI, then the Compose app with Gradle (which fetches mpv, FFmpeg
# and yt-dlp as Android libraries).
#
#   android/build-apk.sh [debug|release]
#
# Needs ANDROID_HOME (SDK with platform 35 and build-tools), ANDROID_NDK_HOME,
# the Rust target aarch64-linux-android, cargo-ndk, Gradle 8, and
# CMake and Ninja for the motion filter.
# The APK lands in android/app/build/outputs/apk/<type>/, named
# Viddy-<version>-android-arm64.apk (Viddy-<version>-android-arm64-debug.apk for debug builds).
set -euo pipefail

TYPE="${1:-release}"
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(dirname "$HERE")"
# (VIDDY_ABI=x86_64 makes one for an emulator.)
ABI="${VIDDY_ABI:-arm64-v8a}"
export VIDDY_ABI="$ABI"
: "${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"
: "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME to the Android NDK}"
export ANDROID_NDK_ROOT="$ANDROID_NDK_HOME"

PROFILE=(--release)
[ "$TYPE" = debug ] && PROFILE=()
OUT="$HERE/build/jni"
GEN="$HERE/app/build/generated/uniffi"
rm -rf "${OUT:?}" "${GEN:?}"
(
  cd "$ROOT"
  # Unstripped: UniFFI reads the bindings' description from the library's
  # symbols. The copy in the APK is stripped below.
  CARGO_PROFILE_RELEASE_STRIP=false cargo ndk -t "$ABI" -P 26 -o "$OUT" \
    build "${PROFILE[@]}" --locked -p viddy-android
  # The Kotlin bindings (io.github.singularity098.viddy.core).
  cargo run --locked -q -p uniffi-bindgen -- generate \
    --library "$OUT/$ABI/libviddy_android.so" \
    --language kotlin --out-dir "$GEN" --no-format
)
ls -l "$GEN"/io/github/singularity098/viddy/core/
# Only Viddy's library: cargo-ndk also copies dylibs some dependencies build
# for themselves.
LIBS="$HERE/app/src/main/jniLibs/$ABI"
rm -rf "${LIBS:?}"
mkdir -p "$LIBS"
cp "$OUT/$ABI/libviddy_android.so" "$LIBS/"
LLVM="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64"
"$LLVM/bin/llvm-strip" --strip-all "$LIBS/libviddy_android.so"
ls -l "$LIBS"

# The yt-dlp of today, in place of the older one in youtubedl-android: sites
# change often. Without a connection the one from the last build does.
YTDLP="$HERE/app/build/generated/ytdlp"
NEW="$HERE/build/ytdlp"
mkdir -p "$YTDLP/raw" "$NEW"
URL=https://github.com/yt-dlp/yt-dlp/releases/latest/download
if curl -fsSL --retry 4 --retry-all-errors -o "$NEW/yt-dlp" "$URL/yt-dlp" &&
  curl -fsSL --retry 4 --retry-all-errors -o "$NEW/SUMS" "$URL/SHA2-256SUMS"; then
  (cd "$NEW" && grep '  yt-dlp$' SUMS | sha256sum -c -)
  python3 -I -c 'import re, sys, zipfile
print(re.search(r"__version__ = .([\d.]+)", zipfile.ZipFile(sys.argv[1]).read("yt_dlp/version.py").decode())[1])' \
    "$NEW/yt-dlp" > "$YTDLP/raw/ytdlp_version.txt"
  cp "$NEW/yt-dlp" "$YTDLP/raw/ytdlp"
fi
# (A package that is published has to have it.)
[ "$TYPE" = debug ] || [ -s "$YTDLP/raw/ytdlp_version.txt" ]

cd "$HERE"
TASK="assemble$(tr '[:lower:]' '[:upper:]' <<< "${TYPE:0:1}")${TYPE:1}"
# Once more if the first try fails: Maven repositories have bad moments.
"${GRADLE:-gradle}" --no-daemon "$TASK" || "${GRADLE:-gradle}" --no-daemon "$TASK"
ls -l "app/build/outputs/apk/$TYPE"
