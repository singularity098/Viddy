#!/usr/bin/env bash
# Builds the motion filter (native/motion) for the APK.
#
#   android/build-motion.sh ABI TO
#
# Needs ANDROID_NDK_HOME, CMake and Ninja.
set -euo pipefail

ABI="$1" TO="$2"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
: "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME to the Android NDK}"
# (Kept, so another build is quick.)
WORK="$ROOT/android/build/motion"
mkdir -p "$WORK"
"$ROOT/native/motion/fetch.sh" "$WORK/src"
cmake -S "$ROOT/native/motion" -B "$WORK/$ABI" -G Ninja -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_TOOLCHAIN_FILE="$ANDROID_NDK_HOME/build/cmake/android.toolchain.cmake" \
  -DANDROID_ABI="$ABI" -DANDROID_PLATFORM=26 -DANDROID_STL=c++_static \
  -DMVTOOLS_SRC="$WORK/src/mvtools/src" \
  -DVAPOURSYNTH_INCLUDE="$WORK/src/vapoursynth/include" > /dev/null
ninja -C "$WORK/$ABI" viddy_motion
mkdir -p "$(dirname "$TO")"
"$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-strip" --strip-unneeded \
  -o "$TO" "$WORK/$ABI/libviddy_motion.so"
ls -l "$TO"
