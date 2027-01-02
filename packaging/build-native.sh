#!/usr/bin/env bash
# Builds and gathers the native libraries and tools the Linux package carries,
# so it does not depend on what the system has installed:
#
#   packaging/build-native.sh [OUT]          (default build/native/linux)
#
#   lib/            libmpv, FFmpeg's libraries, libass and what it needs
#   lib/fallback/   libraries most desktops have (VA-API, PulseAudio...),
#                   used only where the system lacks them; `order` lists them
#   lib/viddy_rife.so, models/rife   the RIFE motion interpolation filter
#   lib/viddy_esrgan.so, models/esrgan   the Real-ESRGAN upscaling filter
#   lib/viddy_vapoursynth.so   the filter that runs VapourSynth scripts, shut in
#   lib/libviddy_motion.so   the motion filter for the processor (MVTools)
#   bin/            ffmpeg, ffprobe, yt-dlp, and qjs (QuickJS, which yt-dlp
#                   needs for YouTube)
#
# OUT must not exist yet: nothing is ever deleted here. What is built on the
# way is kept in build/native-work, so another run is quick.
#
# FFmpeg is BtbN's build (GPL, shared), pinned below with its checksum.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(dirname "$HERE")"
OUT="${1:-$ROOT/build/native/linux}"
WORK="${WORK:-$ROOT/build/native-work}"
if [ -e "$OUT" ]; then
  echo "$OUT exists already: move it away first, or name another folder" >&2
  exit 1
fi
mkdir -p "$WORK"
WORK="$(cd "$WORK" && pwd)"

# (BtbN keeps the last build of each month for two years, others two weeks.)
FFMPEG_TAG=autobuild-2026-11-30-12-45
FFMPEG_NAME=ffmpeg-n8.1.3-1018-g945159fc5b-linux64-gpl-shared-8.1
FFMPEG_SHA=e74164b65c9ea1487ace76af2c1ff7b3b1476bd4d62bd584b0fd986e0a8f3222
MPV_TAG=v0.42.0
PLACEBO_TAG=v7.387.0
RIFE_COMMIT=a7532fc3f9f8f008cd6eecd6f2ffe2a9698e0cf7
# (For Real-ESRGAN; RIFE comes with an older one it was written for.)
NCNN_COMMIT=7e36d25cb153092ba87a60530455c7376fedf452 # 20261020
ESRGAN_URL=https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0
ESRGAN_FILM_SHA=8dc7edb9ac80ccdc30c3a5dca6616509367f05fbc184ad95b731f05bece96292
ESRGAN_DRAWN_SHA=b8a8376811077954d82ca3fcf476f1ac3da3e8a68a4f4d71363008000a18b75d
QUICKJS_TAG=v0.19.0
NVCODEC_TAG=n13.1.15.0
# (The release as VideoLAN made it, kept by Ubuntu.)
BLURAY_NAME=libbluray-1.3.4
BLURAY_URL=http://archive.ubuntu.com/ubuntu/pool/universe/libb/libbluray/libbluray_1.3.4.orig.tar.bz2
BLURAY_SHA=478ffd68a0f5dde8ef6ca989b7f035b5a0a22c599142e5cd3ff7b03bbebe5f2b

fetch() { # url file
  curl -fsSL --retry 4 --retry-all-errors -o "$2.part" "$1" && mv "$2.part" "$2"
}
clone() { # url ref dir
  [ -f "$3/.git/viddy-ready" ] && return
  git init -q "$3"
  git -C "$3" fetch -q --depth 1 "$1" "$2"
  git -C "$3" checkout -q -f FETCH_HEAD
  git -C "$3" remote add origin "$1" 2> /dev/null || true
  git -C "$3" submodule update -q --init --recursive --depth 1
  touch "$3/.git/viddy-ready"
}

# ------------------------------------------------------------------ FFmpeg
FF="$WORK/$FFMPEG_NAME"
if [ ! -f "$FF/ready" ]; then
  fetch "https://github.com/BtbN/FFmpeg-Builds/releases/download/$FFMPEG_TAG/$FFMPEG_NAME.tar.xz" "$WORK/ffmpeg.tar.xz"
  echo "$FFMPEG_SHA  $WORK/ffmpeg.tar.xz" | sha256sum -c -
  tar -xJf "$WORK/ffmpeg.tar.xz" -C "$WORK"
  sed -i "s|^prefix=.*|prefix=$FF|" "$FF"/lib/pkgconfig/*.pc
  touch "$FF/ready"
fi

# --------------------------------------------------- libplacebo, then libmpv
export PKG_CONFIG_PATH="$FF/lib/pkgconfig:$WORK/prefix/lib/pkgconfig"
build_mpv() {
  clone https://github.com/haasn/libplacebo "$PLACEBO_TAG" "$WORK/libplacebo"
  if [ ! -f "$WORK/prefix/lib/pkgconfig/libplacebo.pc" ]; then
    meson setup "$WORK/libplacebo/build" "$WORK/libplacebo" --prefix "$WORK/prefix" --libdir lib \
      --buildtype release -Ddefault_library=static -Dvulkan=disabled -Dopengl=enabled \
      -Dglslang=disabled -Dshaderc=disabled -Dlcms=disabled -Dlibdovi=disabled \
      -Dunwind=disabled -Dxxhash=disabled -Ddemos=false -Dtests=false
    ninja -C "$WORK/libplacebo/build" install
  fi
  clone https://github.com/FFmpeg/nv-codec-headers "$NVCODEC_TAG" "$WORK/nv-codec-headers"
  make -s -C "$WORK/nv-codec-headers" PREFIX="$WORK/prefix" install
  # Blu-ray, without what only reads the names in its menus' metadata (libxml2,
  # which would bring 30 MB along) and without its Java part, so without the
  # menus that are Java programs.
  if [ ! -f "$WORK/prefix/lib/pkgconfig/libbluray.pc" ]; then
    fetch "$BLURAY_URL" "$WORK/libbluray.tar.bz2"
    echo "$BLURAY_SHA  $WORK/libbluray.tar.bz2" | sha256sum -c -
    tar -xjf "$WORK/libbluray.tar.bz2" -C "$WORK"
    (cd "$WORK/$BLURAY_NAME" && ./configure --prefix="$WORK/prefix" --libdir="$WORK/prefix/lib" \
      --enable-static --disable-shared --with-pic --disable-bdjava-jar --without-libxml2 \
      --without-freetype --without-fontconfig --disable-examples --disable-doxygen-doc)
    make -s -C "$WORK/$BLURAY_NAME" install
  fi
  clone https://github.com/mpv-player/mpv "$MPV_TAG" "$WORK/mpv"
  # VA-API on a DRM node only needs libva-drm, not mpv's whole DRM output
  # (which needs libraries older distributions do not have).
  sed -i "s/require(libva.found() and features\['drm'\])/require(libva.found())/" "$WORK/mpv/meson.build"
  if [ ! -f "$WORK/prefix/lib/libmpv.so.2" ]; then
    meson setup "$WORK/mpv/build" "$WORK/mpv" --prefix "$WORK/prefix" --libdir lib \
      --buildtype release -Dauto_features=disabled \
      -Dlibmpv=true -Dcplayer=false -Dlua=disabled -Dgpl=true -Dbuild-date=false \
      -Dgl=enabled -Dplain-gl=enabled -Degl=enabled -Ddrm=auto \
      -Dvaapi=enabled -Dvaapi-drm=enabled -Dcuda-hwaccel=enabled -Dcuda-interop=enabled \
      -Ddvdnav=enabled -Dlibbluray=enabled \
      -Dalsa=enabled -Dpulse=enabled -Diconv=enabled -Dzlib=enabled \
      -Dc_link_args="-Wl,--exclude-libs,ALL"
    ninja -C "$WORK/mpv/build" install
  fi
}

# -------------------------------------------------------------------- RIFE and Real-ESRGAN
build_rife() {
  clone https://github.com/nihui/rife-ncnn-vulkan "$RIFE_COMMIT" "$WORK/rife"
  # Its paths are cut off at 256 bytes.
  sed -i 's/path\[256\]/path[4096]/' "$WORK/rife/src/rife.cpp"
  # (From there: its shader step writes files where it is run.)
  mkdir -p "$WORK/rife-build"
  (cd "$WORK/rife-build" && cmake -S "$ROOT/native/rife" -B . -G Ninja -DCMAKE_BUILD_TYPE=Release \
    -DRIFE_SRC="$WORK/rife/src" -DCMAKE_POLICY_VERSION_MINIMUM=3.5)
  ninja -C "$WORK/rife-build" viddy_rife
}
build_esrgan() {
  clone https://github.com/Tencent/ncnn "$NCNN_COMMIT" "$WORK/ncnn"
  cmake -S "$ROOT/native/esrgan" -B "$WORK/esrgan-build" -G Ninja -DCMAKE_BUILD_TYPE=Release \
    -DNCNN_SRC="$WORK/ncnn"
  ninja -C "$WORK/esrgan-build" viddy_esrgan
  # It has to run on every x86-64, also one without AVX.
  local avx
  avx="$(objdump -d "$WORK/esrgan-build/viddy_esrgan.so" | grep -c '%[yz]mm' || true)"
  if [ "$avx" != 0 ]; then
    echo "viddy_esrgan.so has $avx AVX instructions: it would crash on processors without them" >&2
    exit 1
  fi
}
build_motion() {
  "$ROOT/native/motion/fetch.sh" "$WORK/motion"
  cmake -S "$ROOT/native/motion" -B "$WORK/motion-build" -G Ninja -DCMAKE_BUILD_TYPE=Release \
    -DMVTOOLS_SRC="$WORK/motion/mvtools/src" \
    -DVAPOURSYNTH_INCLUDE="$WORK/motion/vapoursynth/include"
  ninja -C "$WORK/motion-build" viddy_motion
}
build_vapoursynth() {
  cmake -S "$ROOT/native/vapoursynth" -B "$WORK/vapoursynth-build" -G Ninja -DCMAKE_BUILD_TYPE=Release
  ninja -C "$WORK/vapoursynth-build" viddy_vapoursynth
}
get_esrgan() { # name file checksum
  mkdir -p "$WORK/esrgan"
  [ -f "$WORK/esrgan/$1.pth" ] || fetch "$ESRGAN_URL/$2" "$WORK/esrgan/$1.pth"
  echo "$3  $WORK/esrgan/$1.pth" | sha256sum -c -
  python3 -I "$ROOT/native/esrgan/convert.py" "$WORK/esrgan/$1.pth" "$WORK/esrgan/$1"
}

# ------------------------------------------------------------------- tools
get_tools() {
  [ -f "$WORK/yt-dlp" ] ||
    fetch https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux "$WORK/yt-dlp"
  clone https://github.com/quickjs-ng/quickjs "$QUICKJS_TAG" "$WORK/quickjs"
  cmake -S "$WORK/quickjs" -B "$WORK/quickjs-build" -G Ninja -DCMAKE_BUILD_TYPE=Release
  ninja -C "$WORK/quickjs-build" qjs_exe
}

echo "== libmpv"; build_mpv
echo "== RIFE"; build_rife
echo "== Real-ESRGAN"; build_esrgan
get_esrgan film realesr-general-x4v3.pth "$ESRGAN_FILM_SHA"
get_esrgan drawn realesr-animevideov3.pth "$ESRGAN_DRAWN_SHA"
echo "== motion"; build_motion
echo "== VapourSynth"; build_vapoursynth
echo "== tools"; get_tools

# ------------------------------------------------------------------ gather
mkdir -p "$OUT"/{lib/fallback,bin,models}
OUT="$(cd "$OUT" && pwd)"
cp -L "$WORK/prefix/lib/libmpv.so.2" "$OUT/lib/"
for l in avcodec avdevice avfilter avformat avutil swresample swscale; do
  # Under its soname (libavcodec.so.62), the shortest versioned name.
  so="$(ls "$FF"/lib/lib$l.so.* | awk '{ print length, $0 }' | sort -n | head -1 | cut -d' ' -f2-)"
  cp -L "$so" "$OUT/lib/"
done
cp "$WORK/rife-build/viddy_rife.so" "$WORK/esrgan-build/viddy_esrgan.so" \
  "$WORK/motion-build/libviddy_motion.so" \
  "$WORK/vapoursynth-build/viddy_vapoursynth.so" "$OUT/lib/"
cp -r "$WORK/rife/models/rife-v4.6" "$OUT/models/rife"
cp "$WORK/rife/LICENSE" "$OUT/models/rife/LICENSE"
mkdir "$OUT/models/esrgan"
cp "$WORK"/esrgan/{film,drawn}.{param,bin} "$ROOT/native/esrgan/LICENSE" "$OUT/models/esrgan/"
cp "$FF"/bin/{ffmpeg,ffprobe} "$OUT/bin/"
cp "$WORK/yt-dlp" "$OUT/bin/yt-dlp"
cp "$WORK/quickjs-build/qjs" "$OUT/bin/qjs"
chmod +x "$OUT"/bin/*

# What libmpv needs besides: part of every desktop (left to the system),
# better the system's own (fallback), or ours.
system='^(ld-linux.*|libc|libm|libmvec|libdl|libpthread|librt|libgcc_s|libstdc\+\+|libresolv|libz|libGL|libEGL|libGLX|libGLdispatch|libOpenGL|libX11|libxcb|libXau|libXdmcp|libfontconfig|libfreetype|libexpat|libuuid|libvulkan|libpng16|libbrotli.*)\.so'
fallback='^(libva|libva-drm|libdrm|libasound|libpulse|libpulsecommon.*|libdbus-1|libsystemd|libsndfile|libasyncns|libapparmor|libgcrypt|libgpg-error|liblz4|liblzma|libzstd|libcap|libFLAC|libogg|libvorbis|libvorbisenc|libopus|libmpg123|libmp3lame|libbsd|libmd|libX11-xcb)[.-]'
: > "$OUT/lib/fallback/order"
gather() { # library
  local name path
  LD_LIBRARY_PATH="$OUT/lib" ldd "$1" | awk '$2 == "=>" && $3 ~ /^\// { print $1, $3 }' |
    while read -r name path; do
      [[ "$name" =~ $system ]] && continue
      if [[ "$name" =~ $fallback ]]; then
        [ -f "$OUT/lib/fallback/$name" ] && continue
        cp -L "$path" "$OUT/lib/fallback/$name"
        gather "$path"
        # After what it needs itself, so they can be loaded in this order.
        echo "$name" >> "$OUT/lib/fallback/order"
      else
        [ -f "$OUT/lib/$name" ] && continue
        cp -L "$path" "$OUT/lib/$name"
        gather "$path"
      fi
    done
}
gather "$OUT/lib/libmpv.so.2"
for so in "$OUT"/lib/*.so*; do
  strip --strip-unneeded "$so"
  patchelf --set-rpath '$ORIGIN' "$so"
done
strip "$OUT/bin/qjs"
ls -la "$OUT/lib" "$OUT/lib/fallback" "$OUT/bin"
cat "$OUT/lib/fallback/order"
du -sh "$OUT"
