# Viddy

A video player that makes videos look better while they play: film grain,
sharpening, colours, upscaling and smoother motion, for files and for
online videos alike. For Linux and Android, and built so that a VR version
can follow. By [Lunar Magma](https://github.com/singularity098).

![Viddy playing a video](docs/screenshot.png)

| Effects | Upscaling and motion | An online video |
| --- | --- | --- |
| ![The effects and their sliders](docs/effects.png) | ![Upscaling and motion](docs/upscaling.png) | ![The formats found at an address](docs/address.png) |

## Get it

Every push to `main` that passes its tests becomes the
[dev build](https://github.com/singularity098/Viddy/releases/tag/dev).
Files are named `Viddy-<version>-<platform>-<architecture>`:

- **Linux** (`…-linux-x86_64.tar.gz`; glibc 2.35 or newer): unpack it and run
  `./viddy`. `./install.sh` adds the menu entry, the `viddy` command, the file
  types and their icons (`./install.sh --uninstall` takes them away again).
  To make it the default in KDE Plasma 6: *System Settings › Default
  Applications › Video player*. That page leaves out the rarer types; this
  takes them as well:

      xdg-mime default viddy.desktop application/mxf application/vnd.ms-asf \
        application/vnd.rn-realmedia \
        $(grep -o 'video/[^;]*' ~/.local/share/applications/viddy.desktop)

- **Android** 8 or newer (`…-android-arm64.apk`).

mpv, FFmpeg and yt-dlp are inside both packages.

## What it does

- **Plays** what FFmpeg does: MKV, MP4, WebM, MOV, AVI, WMV, FLV, MPEG, TS,
  VOB, RealMedia, Ogg, MXF, Bink, GIF, raw H.264/H.265/H.266/AV1, the files of
  360° and security cameras, and more (68 file name endings, listed in
  `crates/viddy-core/src/formats.rs`), and sound files too. On Linux each kind
  of video has a type and one of 30 icons (AVIF, mostly photos, keeps its own).
  Decoding is done by the graphics card where it can (VA-API and NVDEC,
  MediaCodec). Not Bink 2 (.bk2) or Flash animations (.swf), which FFmpeg
  can't play.
- **File browser** from the left edge: your folders, a filter, a search below
  the folder.
- **Subtitles**: a button lists all there are (in the file, beside it, online,
  or from a file you choose), with their size and delay; also the sound tracks.
  TTML (.ttml, .dfxp) is converted to SRT, without its colours and places.
- **Enhancements**, changed while the video plays:
  - *Effects*: film grain, sharpening, hue, brightness, contrast, saturation,
    gamma, removal of colour bands, crop.
  - *Upscaling & motion*: upscaling (the neural networks ArtCNN, FSRCNNX and
    Anime4K, or AMD's FSR 1, which is none but very quick), and more frames a
    second (RIFE, a neural network too, or FFmpeg's motion estimation).
  - All of them are off again each time Viddy starts.
- **Zoom**, deep into any video, and move about in it.
- **3D and VR** on a flat screen (the button with the glasses): shows one
  eye's picture as one would see it in a headset, and lets you look around in
  it. For VR 180° and 360°, fisheye lenses (180° to 220°), cube maps (3×2, and
  YouTube's EAC) and flat 3D films; the eyes side by side, one above the
  other, or only one. Viddy guesses which from the file; all of it can be set.
- **Languages**: the one to choose for the sound, and for the subtitles (or
  none), in Settings.
- **ReplayGain**, by track or album, for files that have its tags (mostly
  music, few videos). It is off until you choose it in Settings.
- **Speed** of picture and sound, and the **pitch** of the sound by semitones.
- **A/B repeat**: the button sets A, then B, then ends it. It goes round
  without a pause, however long the clip. (Online videos, and files without an
  index, as .ts, .mts, .mpg and raw streams, still take a moment at each turn.)
- **Frame by frame**, forwards and backwards.
- **Online videos** (*Open an address*): shows the formats, sound tracks and
  subtitles at an address; then either streams one, with every enhancement and
  nothing written to disk, or saves it.
- **Export**: re-encodes the video as it looks and sounds now, with the
  enhancements or without, or only changes the container (MKV to MP4, say)
  without re-encoding. All of it, or from A to B. The size it will come out at
  is estimated for the settings chosen, by encoding short samples.
- **Close at the end** of the video: in Settings, or `viddy --close-at-end`;
  always, or only if the video was opened from outside Viddy (a file manager,
  the command line, another app).
- **Themes**, twelve of them. The app's icon takes the theme's colours too.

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
| Shift or Alt with the wheel, + − | zoom in, out (inside a VR video the wheel alone does) |
| dragging the picture | moves it about when zoomed in, looks around in VR |
| 0 | all of the picture again, or straight ahead |
| 3 | 3D and VR |
| F, F11, double-click | fullscreen |
| B, Ctrl+F | file browser, its filter |
| Ctrl+O, Ctrl+U, Ctrl+E | open a file, open an address, export |
| Ctrl+, | settings |

### Touch (Android)

A video fills the screen, black around it. The controls are hidden while it
plays: tap for them, and they go again by themselves. The button makes a wide
video fullscreen, on its side, and back. With Android's auto-rotate switched
on, turning the phone does the same; switched off, only the button does. On
its side, the picture turns over with the phone either way.
Two fingers zoom into any video, one then moves it about, or looks around in a
VR video; the button at the top right shows all of it again.
Double-tap the left or right third for 10 seconds back or on, the middle for
fullscreen; swipe from the sides for the browser and the settings.
Leave Viddy while a video plays, and it goes on in a small window
(picture-in-picture); close that, and it pauses.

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

## About upscaling and motion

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
| Upscaling in exports | yes | no | the FFmpeg there can't use the graphics chip for it |
| ArtCNN | yes | no | it is made of compute shaders, which can't draw pictures in the OpenGL ES of phones; FSRCNNX and Anime4K do much the same |
| Icons for file types | yes | no | an Android app can only offer to open files, not give them icons |
| The icon in the theme's colours | window, taskbar, and the menu if installed for you alone | launcher; it changes once Viddy is out of sight | |
| Controls while playing | below the video, hidden in fullscreen | hidden until a tap | a phone's screen is small |
| Cookies | from Firefox | from a `cookies.txt` file | Android keeps apps out of each other's data |
| Your own resolvers | yes | no | Android runs no programs from an app's folders |
| Small window over other apps | – | yes | on the desktop any window can be made small |
| Picture turned over with the device | – | yes | |
| Volume | in the window | the phone's keys | |
| Fullscreen, windows, single instance, Wayland, zoom, keys, hovering | yes | – | no windows there |
| Playing on in the background, sharing files, addresses shared from other apps | – | yes | the desktop does these by itself |

On both, what is exported is the whole picture as the file has it: zoom and the
3D view are for watching only.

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
