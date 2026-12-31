# Viddy

A video player that makes videos look better while they play: film grain,
sharpening, colours, AI upscaling and smoother motion, for files and for
online videos alike. For Linux and Android, and built so that a VR version
can follow. By [Lunar Magma](https://github.com/singularity098).

![Viddy playing a video](docs/screenshot.png)

| Effects | AI | An online video |
| --- | --- | --- |
| ![The effects and their sliders](docs/effects.png) | ![Upscaling and motion](docs/ai.png) | ![The formats found at an address](docs/address.png) |

## Get it

Every push to `main` that passes its tests becomes the
[dev build](https://github.com/singularity098/Viddy/releases/tag/dev).
Files are named `Viddy-<version>-<platform>-<architecture>`:

- **Linux** (`…-linux-x86_64.tar.gz`; glibc 2.35 or newer): unpack it and run
  `./viddy`. `./install.sh` adds the menu entry, the `viddy` command, the file
  types and their icons (`./install.sh --uninstall` takes them away again).
- **Android** 8 or newer (`…-android-arm64.apk`).

mpv, FFmpeg and yt-dlp are inside both packages.

## What it does

- **Plays** what FFmpeg does: MKV, MP4, WebM, MOV, AVI, WMV, FLV, MPEG, TS,
  VOB, raw H.264/H.265/AV1 and many more, and sound files too. Decoding is
  done by the graphics card where it can (VA-API and NVDEC, MediaCodec).
- **File browser** from the left edge: your folders, a filter, a search below
  the folder.
- **Subtitles**: a button lists all there are (in the file, beside it, online,
  or from a file you choose), with their size and delay; also the sound tracks.
- **Enhancements**, changed while the video plays:
  - *Effects*: film grain, sharpening, hue, brightness, contrast, saturation,
    gamma, removal of colour bands, crop.
  - *AI*: upscaling (ArtCNN, FSRCNNX, Anime4K, and AMD's FSR 1, which is not
    AI but very quick), and more frames a second (RIFE, or FFmpeg's motion
    estimation).
- **Speed** of picture and sound, and the **pitch** of the sound by semitones.
- **A/B repeat**: the button sets A, then B, then ends it.
- **Frame by frame**, forwards and backwards.
- **Online videos** (*Open an address*): shows the formats, sound tracks and
  subtitles at an address; then either streams one, with every enhancement and
  nothing written to disk, or saves it.
- **Export**: re-encodes the video as it looks and sounds now, enhancements
  included, or only changes the container (MKV to MP4, say) without
  re-encoding. All of it, or from A to B.
- **Close at the end** of the video: in Settings, or `viddy --close-at-end`.

### Keys (desktop)

| Key | |
| --- | --- |
| Space, K | play, pause |
| ← → (with Shift) | 5 (30) seconds back, on |
| , . | one frame back, on |
| L | set A, set B, end the repeat |
| N, P | the next, the previous file |
| ↑ ↓, M | volume, mute |
| < >, { } | speed, pitch |
| S, E, A | subtitles, enhancements, speed and pitch |
| F, F11, double-click | fullscreen |
| B, Ctrl+F | file browser, its filter |
| Ctrl+O, Ctrl+U, Ctrl+E | open a file, open an address, export |
| Ctrl+, | settings |

On Android: double-tap the left or right third for 10 seconds back or on, the
middle for fullscreen; swipe from the sides for the browser and the settings.

## Online videos

yt-dlp finds them, on some thousand sites; YouTube also needs a JavaScript
engine, so QuickJS comes along. Sites change often: when one stops working,
*Settings › yt-dlp › Update* fetches the newest.

**Seeking works** while streaming: Viddy asks yt-dlp only for the addresses of
the streams, and the player reads those itself, from any point. Live streams
are the exception. Some sites send a video in many pieces; those stream and
seek, but have to be saved before they can be exported.

**Logged in?** *Use the cookies of Firefox* is a switch in the dialog. It is
off, and off again for the next address.

**Sites yt-dlp can't do**: Viddy then reads the page itself for video files and
streams. For anything else (desktop only) put a program of yours in
`~/.config/viddy/resolvers/`: it is run with the address, before yt-dlp, and
prints JSON of the shape `yt-dlp -J` prints (`title`, and `formats` with
`url`, `ext`, `height`, `vcodec`, `acodec`), or fails to pass. In the code,
that is one more `Resolver` in `crates/viddy-core/src/online.rs`.

Save only what you have the right to.

## About the AI

RIFE needs a graphics card with Vulkan, and a good one: it works out whole
pictures between the video's. If it stutters, let it work on a smaller picture
(*Worked out at*), or use it when exporting, where time does not matter.

- **SVP** is not in it: its motion library is closed and may not be passed on.
  RIFE does the same job.
- **AMD Fluid Motion Frames 2.1** is part of AMD's Windows driver and works on
  games there; it can't be called from a video player.
- **AMD FSR 4** (and FSR 2 and 3) needs each picture's motion vectors and depth
  from a game's engine, which a video does not have. FSR 1 works from the
  picture alone, so that is the one included.

## Where the platforms differ

The desktop and Android versions do the same, except:

| | Desktop | Android | Why |
| --- | --- | --- | --- |
| RIFE | playing and exporting | no | the model is too slow for phones so far |
| Motion estimation | playing and exporting | exporting | the player's FFmpeg there has no filters, and phones are too slow for it live |
| AI upscaling in exports | yes | no | the FFmpeg there can't use the graphics chip for it |
| Cookies | from Firefox | from a `cookies.txt` file | Android keeps apps out of each other's data |
| Your own resolvers | yes | no | Android runs no programs from an app's folders |
| Volume | in the window | the phone's keys | |
| Fullscreen, windows, single instance, Wayland, zoom, keys, hovering | yes | – | no windows there |
| Playing on in the background, sharing files, addresses shared from other apps | – | yes | the desktop does these by itself |

## How it is built

    crates/viddy-core      settings, folders, enhancements, online videos, exports
    crates/viddy-player    the player (libmpv) and the session: everything an
                           interface shows and does, without an interface
    crates/viddy           the desktop app (Slint)
    crates/viddy-android   the session for Kotlin (UniFFI)
    android/               the Android app (Jetpack Compose)
    native/rife            RIFE (ncnn, Vulkan) as a filter for FFmpeg

`viddy_player::session::Session` knows nothing of windows, mice or touch, and
the player draws into whatever OpenGL texture it is given (`render.rs`): a VR
app would hang that in its scene and drive the same session.

### Building

Desktop, on Ubuntu (see `.github/workflows/release.yml` for the packages needed):

    packaging/build-native.sh        # once: mpv, FFmpeg, RIFE, yt-dlp
    cargo run --release -p viddy

Without the first step the system's libmpv, FFmpeg and yt-dlp are used, and
there is no RIFE.

Android, with the SDK, the NDK, `cargo-ndk` and Gradle:

    ANDROID_HOME=… ANDROID_NDK_HOME=… android/build-apk.sh debug

## Licence

Viddy's own code is under the [MIT licence](LICENSE). The app as a whole is
under the [GPL 3](licenses/GPL-3.0.txt), as FFmpeg and mpv in it are.
