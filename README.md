# Viddy

A video player that makes videos look better while they play: noise,
sharpening, colours, upscaling and smoother motion, for files and for
online videos alike. For Linux and Android, and built so that a VR version
can follow. By [Lunar Magma](https://github.com/singularity098).

![Viddy playing a video](docs/screenshot.png)

| Enhancements | An online video |
| --- | --- |
| ![The enhancements panel](docs/enhancements.png) | ![The formats found at an address](docs/address.png) |

## Get it

Every push to `main` that passes its tests becomes the
[dev build](https://github.com/singularity098/Viddy/releases/tag/dev).
Files are named `Viddy-<version>-<platform>-<architecture>`:

- **Linux** (`…-linux-x86_64.tar.gz`; glibc 2.35 or newer): unpack it and run
  `./viddy`. `./install.sh` adds the menu entry, the `viddy` command, the file
  types and their icons (`./install.sh --uninstall` takes them away again).
  Keep the package's files together: `viddy` copied somewhere alone has no RIFE.
  If your menu entry's program has gone, starting Viddy once by hand mends it.
  To make it the default in KDE Plasma 6: *System Settings › Default
  Applications › Video player*. That page leaves out the rarer types; this
  takes them as well:

      xdg-mime default viddy.desktop application/mxf application/vnd.ms-asf \
        application/vnd.rn-realmedia \
        $(grep -o 'video/[^;]*' ~/.local/share/applications/viddy.desktop)

- **Linux, light** (`…-linux-x86_64-light.tar.gz`): the same Viddy at a fifth of
  the size, with your system's mpv, FFmpeg and yt-dlp, which are updated with
  the system. For distributions that keep their packages new. On Arch,
  CachyOS and the like:

      sudo pacman -S --needed mpv ffmpeg yt-dlp quickjs-ng

  Then unpack it and run it or `./install.sh`, as above. RIFE,
  Real-ESRGAN, the motion filter and the one for VapourSynth scripts are inside,
  as no distribution has them. What else works is up to those packages: Viddy wants
  mpv 0.42 or newer, and an FFmpeg with frei0r (for those four) and libplacebo (for
  exporting Dolby Vision profile 5).
- **Android** 8 or newer (`…-android-arm64.apk`).

mpv, FFmpeg and yt-dlp are inside the other two.

## What it does

- **Plays** what FFmpeg does: MKV, MP4, WebM, MOV, AVI, WMV, FLV, MPEG, TS,
  VOB, RealMedia, Ogg, MXF, Bink, GIF, raw H.264/H.265/H.266/AV1, the files of
  360° and security cameras, and more (68 file name endings, listed in
  `crates/viddy-core/src/formats.rs`), and sound files too. On Linux each kind
  of video has a type and one of 30 icons (AVIF, mostly photos, keeps its own).
  Decoding is done by the graphics card where it can (VA-API and NVDEC,
  MediaCodec). Not Bink 2 (.bk2) or Flash animations (.swf), which FFmpeg
  can't play.
- **No history**: Viddy keeps no list of what you opened, and no places to go
  on from: every video starts at its beginning. (It does keep your settings,
  folders and network logins.)
- **File browser** from the left edge: back, forward, up, refresh, home, and an
  eye that shows every file; your folders; the path; and one box that searches
  or filters: its two icons say which, and take what is typed along. An empty
  box searches again once you leave it. The button that opens the browser
  closes it too, as the gear does the settings. The browser and the settings
  reach over the controls at the bottom while they are out. On the desktop,
  resting the mouse on an edge brings its panel in; *Open on hover* in
  Settings turns that on or off for each side.
  A tap on a folder in the path goes there, and one beside them turns the path
  into text to edit, with suggestions to finish it (on the desktop Tab takes
  one, and the arrows pick another). The search looks through the whole video folder you are
  in, not only below the folder shown; outside your video folders, only below
  it. Its words may come in any order, in the name or in the folders it is in,
  at least one of them in the name: "finale season 2" finds `Show/Season
  2/Finale.mkv`.
- **Subtitles**: a button lists all there are (in the file, beside it, online,
  or from a file you choose), with their size and delay; also the sound tracks.
  TTML (.ttml, .dfxp) is converted to SRT, without its colours and places.
- **Enhancements**, changed while the video plays. Three buttons: the effects,
  motion interpolation, and shaders and upscaling. Each is lit while what it
  opens is on.
  - *Motion interpolation*: more frames a second, by RIFE, a neural network,
    or MVTools' motion estimation, which is much lighter and needs no graphics
    card.
  - *Shaders & Upscaling*: five kinds, listed in the order they are applied in (but
    for VapourSynth, last in the list and first at the picture), each with a page
    of its own behind it. A mark beside each tells whether
    something in it is on, and what is on stands at its right. The effects'
    sharpening, colors and noise come in after the first. "Turn all off" turns
    off all five.
    - **AI Upscaling**: Real-ESRGAN, a neural network that redraws the picture
      larger. Not on phones.
    - **MPV Shaders** are your own, from a folder chosen there or in Settings
      (and up to three folders deep in it): files made for mpv (`.glsl` or
      `.hook`, with `//!HOOK` lines), such as Anime4K's. Several can be on, and
      run in the order you turn them on. RetroArch's and ReShade's are of other
      kinds and are not listed here. One that can't be compiled turns them all
      off, and Viddy says so; a heavy one makes playback stutter. On phones
      those that need compute shaders can't be turned on.
    - **Filters**: the picture as on a screen of the past: a worn VHS tape, a
      handheld's LCD grid, or a CRT (scanlines, colour stripes, a curved glass
      if you like). CRT and LCD draw it in 240, 360, 480 or 576 lines. Any of
      them can be on together. Like the mpv shaders they go over the picture
      only: subtitles and controls stay sharp.
    - **RetroArch Shaders** are its shader presets (`.slangp`), run by
      [librashader](https://github.com/SnowflakePowered/librashader) from a
      folder of yours; none come with Viddy. Choose RetroArch's `shaders_slang`
      folder, or a copy of
      [slang-shaders](https://github.com/libretro/slang-shaders), there or in
      Settings, then go through its folders or search them.
      One preset at a time, over the picture in 240, 360, 480 or 576 lines, so
      it redraws what the others drew at that size and their finest detail is
      lost. Unlike the others it takes the subtitles with it, as they are drawn
      into the picture. A large preset (Mega Bezel) takes many seconds to load,
      and heavy ones stutter on a weak graphics chip. Not all can be run: most
      that expect an HDR screen can't, nor the older `.glslp` and `.glsl` ones.
      On a phone, copy the folder to its storage; while a preset is on, Viddy
      draws the video itself with OpenGL ES, and Dolby Vision that it can't
      convert is shown without the preset.
    - **VapourSynth** runs scripts (`.vpy`) from a folder of yours, which is
      chosen there or in Settings. They are programs, and Viddy shuts them in.
      On the desktop only. See [VapourSynth scripts](#vapoursynth-scripts).
  - The list of motion interpolation starts with what asks the least of the
    computer. What comes in several versions is one entry, with the versions
    below it once it is picked.
  - What makes the picture larger or smoother is told beside its size and
    frame rate: "1920×1080 Real-ESRGAN · 30→60 fps RIFE · H.264"; and below
    that, whether the graphics card or the processor does it: "Upscaling on the
    GPU · motion on the CPU".
- **Effects**, in tabs:
  - *Picture*: brightness, contrast, saturation, vibrance, color temperature,
    gamma, sharpening and random noise.
  - *Repair*: removal of noise (hqdn3d), of the blocks of heavy compression
    and of color bands; stabilization of a shaky picture; deinterlacing; and
    inverse telecine, which gives film shown at 30 frames a second its 24 back.
  - *Shape*: crop, or auto crop, which finds black bars; rotate, flip and
    aspect ratio; and filling the screen, which cuts the edges off instead of
    showing bars.
  - *HDR*: how HDR is fitted to your screen (tone mapping): the curve, whether
    it follows each scene, and how bright it comes out. Exports stay HDR, so
    these are for watching only.
  - *Sound*: night mode (quiet parts louder, loud ones held back), dialogue
    boost, removal of hiss, and a ten-band equalizer: ten upright bars, low to
    high, with a switch of its own (off to begin with) that leaves where they
    stand. A double click
    (a double tap) sets a bar back to 0; *Flat* does so with all ten,
    and touches nothing else.
  - All of these, and motion and upscaling, are off again each time Viddy
    starts; one switch turns them off and on together.
  - Stabilization works in 8 bits a color, so a 10-bit video loses the other two
    while it is on.
- **Deinterlacing**: older TV and DVD video has two moments in each picture, one
  in every other line, and things that move look combed. Viddy makes whole
  pictures of them (FFmpeg's bwdif), twice as many a second, before upscaling
  and motion, and in exports too. *Auto*, as it always starts, does so where
  the video says it needs it; *On* is for those that don't say so.
- **Information**: all about the video and how it is being played, seen through
  over it, as it changes.
- **Pictures** of the video as you see it, saved in Pictures/Viddy.
- **Chapters**, in any file that has them.
- **HDR**: beside the size of the picture Viddy says which kind a video is
  (HDR10, HDR10+, HLG, or Dolby Vision and its profile). See
  [About HDR and Dolby Vision](#about-hdr-and-dolby-vision).
- **Discs** (desktop): DVDs and Blu-rays, from a drive, an image (.iso) or a
  folder. See [Discs](#discs).
- **Zoom**, deep into any video, and move about in it.
- **3D & VR** on a flat screen (the button with the headset): shows one
  eye's picture as one would see it in a headset, and lets you look around in
  it. For VR 180° and 360°, fisheye lenses (180° to 220°), cube maps (3×2, and
  YouTube's EAC) and flat 3D films; the eyes side by side, one above the
  other, or only one. Viddy guesses which from the file; all of it can be set.
- **360° cameras**: Insta360's .insv and GoPro's .360 open as a sphere to look
  around in, without being stitched first. Both halves are put together while
  it plays, also where the camera wrote them to two files (`VID_…_00_…` and
  `VID_…_10_…`: keep them in one folder). The seam is only as good as that:
  what is near the camera may not quite meet there, and the camera's own
  steadying of the picture is not applied.
- **Languages**: the one to choose for the sound, and for the subtitles (or
  none), in Settings.
- **ReplayGain**, by track or album, for files that have its tags (mostly
  music, few videos). It is off until you choose it in Settings.
- **Speed** of picture and sound, and the **pitch** of the sound by semitones.
- **Repeat**, one button for both kinds: the whole video over and over, or a
  part of it. Right-click it, or hold it down, to choose which. For a part it
  sets A, then B, then ends it. That goes round without a pause, however long
  the clip. (Online videos, and files without an index, as .ts, .mts, .mpg and
  raw streams, still take a moment at each turn.)
- **The timeline** runs along the top edge of the controls, from side to side:
  click or drag anywhere on it.
- **Frame by frame**, forwards and backwards.
- **Online videos** (*Open an address*, the link above the file browser): shows the formats, sound tracks and
  subtitles at an address; then either streams one, with every enhancement and
  nothing written to disk, or saves it.
- **Export**: re-encodes the video as it looks and sounds now, with the
  enhancements or without, or only changes the container (MKV to MP4, say)
  without re-encoding. All of it, or from A to B. The size it will come out at
  is estimated for the settings chosen, by encoding short samples. It goes
  beside the video, or into the folder set for exports in Settings. On the
  desktop it is Ctrl+E, or in the menu of a right click on the video or on a
  file in the browser; on Android behind the button with three dots, or a long
  press on a file.
- **Start at full volume**: in Settings; otherwise the volume is as you left it.
- **Close at the end** of the video: in Settings, or `viddy --close-at-end`;
  always, or only if the video was opened from outside Viddy (a file manager,
  the command line, another app).
- **Themes**, twelve of them. The app's icon takes the theme's colours too.

### Keys (desktop)

**H** (or ?) lists them all in Viddy itself, as does *Settings › Keyboard
shortcuts*. Most are mpv's.

| Playing | |
| --- | --- |
| Space, K | play, pause (a click on the video does not) |
| ← → (with Shift) | 5 (30) seconds back, on |
| , . | one frame back, on |
| Page Up, Page Down | the next, the previous chapter, in any file that has them |
| Home | to the start |
| N, P | the next, the previous file; on a disc, chapter |
| L | set A, set B, end the repeat |
| R, Shift+L | repeat the file |
| O | the time and how far it is, for a moment |
| [ ], < > | speed by 10 %, by 25 % |
| Backspace | the usual speed |
| { } | pitch |

| Picture | |
| --- | --- |
| I | all about the video, in a see-through panel over it; again (or Esc) to close |
| D | deinterlacing: Auto, On, Off |
| E | effects |
| W, Shift+W | fill the screen less, more (cuts the edges off instead of showing bars) |
| Ctrl, Shift or Alt with the wheel, + − | zoom in, out (inside a VR video the wheel alone does) |
| dragging the picture | moves the window; zoomed in, the picture; looks around in VR |
| 0 | all of the picture again, or straight ahead |
| 3 | 3D & VR |
| Shift+S | save a picture of the video, in Pictures/Viddy |

| Sound and subtitles | |
| --- | --- |
| ↑ ↓, or * and 9 or /, or the wheel over the video | volume |
| M | mute |
| # | the next sound track |
| Ctrl+Shift with + − | the sound later, earlier |
| S | subtitles and sound: choose them |
| J, Shift+J | the next, the previous subtitles |
| V | hide or show them |
| Z, Shift+Z | show them earlier, later |

| Files and window | |
| --- | --- |
| B or Tab | file browser (again to close) |
| Ctrl+F | search: the file browser opens at your home folder, typing in its search box (on Android too, with a keyboard) |
| Ctrl+O, Ctrl+U, Ctrl+D | open a file, an address, a disc |
| Shift+D | the videos on the disc, and its menu |
| arrows, Enter, or the mouse | in a disc's own menu |
| Ctrl+E | export |
| F, F11, double-click | fullscreen |
| Shift+T | keep the window on top (on native Wayland only the desktop's own window menu can) |
| A | speed & pitch |
| Ctrl with + − 0 | larger, smaller, usual text and controls |
| Ctrl+, | settings (again to close) |
| Q | quit |

The wheel over a slider moves it.
The mouse pointer goes from a playing video once it has rested on the picture
for a second, and comes back when the mouse moves.

### Touch (Android)

A video fills the screen, black around it. The controls are hidden while it
plays: tap for them, and they go again by themselves. A wide video opens with
the screen on its side; the button turns it upright, and back. With Android's
auto-rotate switched on, turning the phone does the same; switched off, only
the button does. On its side, the picture turns over with the phone either way,
and the system's bars stay hidden. Back undoes a turn the button made, unless
the phone is held on its side.
Two fingers zoom into any video, one then moves it about, or looks around in a
VR video; the button at the top right shows all of it again.
Double-tap the left or right third for 10 seconds back or on, the middle to
play or pause; swipe from the sides for the browser and the settings.
Leave Viddy while a video plays, and it goes on in a small window
(picture-in-picture); close that, and it pauses.
The button with three dots has the information about the video, saving a
picture, exporting, hiding the subtitles, and the chapters.
With a mouse, its pointer goes from a playing video once it has rested a second.

## Online videos

yt-dlp finds them, on some thousand sites; YouTube also needs a JavaScript
engine, so QuickJS comes along. Sites change often: when one stops working,
*Settings › yt-dlp › Update* fetches the newest. (The light version has no such
button: its yt-dlp is the system's, and comes with the system's updates.)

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

## Discs

On the desktop, *Open a disc* (Ctrl+D, or a right click on the video) plays the DVD or Blu-ray in the drive (or asks
for an image, if there is none). Images and copied folders (with `VIDEO_TS` or
`BDMV` in them) also open from the file browser. The longest video starts; the
button with the disc lists the others, and the disc's own menu.

- **Copy-protected discs**, as most bought ones are, need a library that Viddy
  does not come with: libdvdcss for DVDs; libaacs, with a file of keys, for
  Blu-rays. Installed on the system, they are found by themselves.
- The menus of many Blu-rays are Java programs, which Viddy can't run: choose
  from its list of videos instead.
- Audio CDs and DVD-Audio are not played, and a disc can't be exported.

## About HDR and Dolby Vision

HDR videos play on both platforms, with their brightness and colours fitted to
an ordinary screen (tone mapping): Viddy does not switch a screen to HDR.

Most **Dolby Vision** has an HDR10 or HLG picture in it (profiles 7 and 8, and
most of 10): that is what is shown, without Dolby's changes from scene to
scene. Profile 5, which streaming services use, has colours of its own that
look green and purple if taken for usual ones. Viddy converts them: on the
desktop this needs a graphics card with Vulkan (Viddy says so if there is
none), on Android it is decoded without the phone's video chip, which takes
more of the battery and may be too slow for 4K.

## About upscaling and motion

RIFE needs a graphics card with Vulkan, and a good one: it works out whole
pictures between the video's. If it stutters, let it work on a smaller picture
(*Largest picture*), or use it when exporting, where time does not matter. It
looks for the motion at half the size, which is several times quicker; *Full
RIFE* does so at full size.

*Motion (CPU)* is much lighter: it follows blocks of the picture from one frame to
the next (with MVTools) and moves them part of the way, on all the processor's
cores. It looks for the motion at half the size, which takes a quarter of the work and
comes as close to the real frames. Four older cores double the frames of a 1080p video as it plays. Where
there is a graphics chip with Vulkan, that draws the new pictures, about half of the
work or more, while the processor still finds the motion. The pictures are the
same to the last bit: Viddy compares the first one, and leaves it to the
processor if the chip gets it wrong or is slower. Titles and logos
that stand still on a moving picture are left alone where they can be told apart, and
where another scene begins the picture just changes. Around
things that move quickly the edges may waver a little, more than with RIFE. If it
stutters, choose a smaller *Largest picture*.

Real-ESRGAN needs such a card too, and works it harder than anything else here.
It does not only enlarge the video but redraws it, twice the size, and cleans up
what compression left. *Film* is for what was filmed, *Drawn* for anime and
cartoons, with half the work. A video taller than *Largest picture to redraw* is
made that small first. *Automatic* tries how fast your card is, when
Real-ESRGAN is first turned on, and takes the largest size it keeps up with; if
even the smallest useful one is too much, Viddy says so below the choices. What
stands still in the video is not drawn again, which helps drawn video most. Each
picture is drawn by itself, so fine detail may shimmer, and skin or grain may
come out smoother than it was.

- **RelayVSR** and others that make video anew with a large model need 14 GB of
  graphics memory and more, and are not quick enough to play with on usual cards.
- **SVP** is not in it: its motion library is closed and may not be passed on.
  *Motion (CPU)* does the same job in the same way, with MVTools, which is open.
- **AMD Fluid Motion Frames 2.1** is part of AMD's Windows driver and works on
  games there; it can't be called from a video player.
- **AMD FSR 4** (and FSR 2 and 3) needs each picture's motion vectors and depth
  from a game's engine, which a video does not have.

## VapourSynth scripts

[VapourSynth](https://www.vapoursynth.com) filters video with scripts in Python.
It does not come with Viddy. Install it from your distribution (on Arch and the
like `sudo pacman -S vapoursynth`), or in a Python of its own in the folder of
your scripts, which Viddy uses first (Python 3.12 or newer):

    python3 -m venv ~/scripts/.venv
    ~/scripts/.venv/bin/pip install vapoursynth

Then choose the folder in *Shaders & Upscaling › VapourSynth*, and a script in it.
Scripts are written as for mpv: the video is `video_in`, and what is to be shown
gets `set_output()`:

    from vapoursynth import core
    core.std.BoxBlur(video_in, hradius=2, vradius=2).set_output()

`container_fps`, `display_fps` (always 60), `display_res`, `video_in_dw` and
`video_in_dh` are there too. One script runs at a time, right after the
deinterlacing, and in exports as well. It may change the size, and make 2, 3 or 4
pictures of each. The video comes as YUV420P10, made of 8 bits a color, so HDR
loses some of its finer steps. A script can look 6 pictures ahead; beyond that it
gets the newest again.

**A script is a program**, often a stranger's, so Viddy does not trust it:

- Nothing in the folder is run until you pick it, and every start of Viddy is
  with none.
- It runs in a process of its own, never in Viddy's (as mpv would have it), and
  the kernel holds it there (Landlock and seccomp). It **can't reach the
  network** or other programs, start programs, or **change, make or delete any
  file**. It can read only its folder, the system's programs, and Python's and
  VapourSynth's own folders, not the rest of your files. Nor does it get Viddy's
  environment.
- Where that can't be done, no script is run: it takes Linux 6.2 or newer with
  Landlock, which most distributions have switched on.
- It can use the graphics card, as many plugins need it, and as much of the
  processor and memory as it likes. A hole in the kernel or a graphics driver
  could let it out, so still prefer scripts from people you trust.
- As it can read all of its folder, keep only scripts and what they need there.
  Viddy refuses your home folder.

Plugins that keep files beside them (compiled networks, say) can't write these
here: run them once outside Viddy. Nor can scripts open videos elsewhere.

## Network shares

A video folder can be on a network share (Windows, Samba, a NAS), and videos
play from there without being copied first. Such a
folder has a network icon on its button in the file browser and in Settings.

- **Desktop**: type `smb://server/share` (or `smb://server/share/folder`) in the
  browser's path bar, or in Settings to have it among the video folders. It is
  opened the way your file manager opens it, with the logins that one has saved,
  so there is nothing to set up: on KDE through kio-fuse (as Dolphin hands
  remote files to other programs; the passwords are those Dolphin keeps in
  KWallet), on GNOME and others through GVfs (`gio mount`, the keyring's
  passwords). If your distribution left it out, install `kio-fuse` (KDE) or
  `gvfs-smb`/`gvfs-backends` (GNOME). A share asking for a login that isn't
  saved yet: open it in the file manager once. `viddy smb://server/share/a.mkv`
  works too.
- **Android**: *Add a network share* in Settings, with a user
  name and a password (or none, for a share open to everyone). Android mounts no
  shares for apps, so Viddy speaks SMB 2 and 3 itself. The password is
  encrypted with a key that the Android Keystore holds and never gives out, in
  the app's own folder, which other apps can't read and backups leave out.
  Settings lists the servers signed in to, and forgets them.

Above the browser, shares get a line of their own below the local video
folders, and both wrap onto further lines when there are many.

Viddy does not wake a share's disks unasked. It starts in a local folder,
even when the Home folder is a share, and reads a share only once you go to it
or open a file on it: a tap on its button (or on Home, if it is one), a folder
added from it, or its path entered. Suggestions while typing a path are not
read from a share you have not been to yet. (Folders your system mounts
itself, such as NFS or CIFS in `/etc/fstab`, look like any other folder to
Viddy and are not held back.)

## Where the platforms differ

The desktop and Android versions do the same, except:

| | Desktop | Android | Why |
| --- | --- | --- | --- |
| RIFE | playing and exporting | no | the model is too slow for phones so far |
| Upscaling in exports | yes | no | the FFmpeg there can't use the graphics chip for it |
| Shaders (CRT, LCD, VHS, mpv shaders) in exports | with Vulkan | no | they are shaders, which only the graphics chip can run in an export |
| RetroArch presets in exports | no | no | FFmpeg, which exports, can't run them |
| AI Upscaling (Real-ESRGAN) | playing and exporting | listed, but can't be chosen | far too much work for phones |
| VapourSynth scripts | playing and exporting | listed, but can't be used | there is no VapourSynth for Android, nor its plugins |
| Saved pictures | the video's own size, or larger if shown so | the size on the screen | mpv's package for Android can't write pictures, so the screen's is copied |
| Filling the screen | in steps | on or off; two fingers do what is between | |
| Dragging the video, the wheel on sliders | moves the window; moves the slider | – | no windows and no wheel there; a tap shows the controls |
| Discs | yes | no | phones have no disc drives |
| A button to open a file from anywhere | above the file browser | no | Android's own file picker is poor; the browser reaches the same files |
| The button that closes the file browser | the one that opened it, in the title bar | one of its own, at the same place | the browser covers the title bar of a phone |
| Exporting Dolby Vision profile 5 | with Vulkan | no | the FFmpeg there can't convert its colours |
| A light version | yes | no | Android has no mpv, FFmpeg or yt-dlp of its own, and apps can't use each other's |
| Icons for file types | yes | no | an Android app can only offer to open files, not give them icons |
| The icon in the theme's colours | window, taskbar, and the menu if installed for you alone | launcher; it changes once Viddy is out of sight | |
| Controls while playing | below the video, hidden in fullscreen | over the video, hidden until a tap | a phone's screen is small |
| Cookies | from Firefox | from a `cookies.txt` file | Android keeps apps out of each other's data |
| Logins for network shares | your file manager's | Viddy's own, encrypted | Android has no place apps share them in |
| Exports of a video on a network share | beside it | in the folder for downloads | shares are only read there |
| Your own resolvers | yes | no | Android runs no programs from an app's folders |
| Small window over other apps | – | yes | on the desktop any window can be made small |
| Wide videos open with the screen turned | – | yes | it turns the phone's screen on its side; a desktop's is wide already |
| Picture turned over with the device | – | yes | |
| Volume, and starting at full volume | in the window, and in Settings | the phone's keys | Viddy itself is always at full volume there |
| Real-ESRGAN's and RIFE's own settings | yes | – | neither is there |
| Screen refresh matched to the video | left to the system's adaptive sync (VRR) | yes: with the controls hidden (a switch in Settings) | changing a desktop screen's mode blanks it, and Wayland lets no app do it |
| A button to turn the screen | – | yes, where fullscreen is on the desktop | a phone's app fills the screen already; a desktop's screen stays put |
| Fullscreen, windows (also on top), single instance, Wayland, zoom, keys and their list, hovering | yes | – | no windows there |
| Panels brought in by resting the mouse on an edge, and choosing which | yes | – | nothing hovers on a touch screen; swipe or the buttons |
| Playing on in the background, sharing files, addresses shared from other apps | – | yes | the desktop does these by itself |

On both, what is exported is the whole picture as the file has it: zoom and the
3D view are for watching only. The .insv and .360 files with their halves in two
videos can't be exported.

## How it is built

    crates/viddy-core      settings, folders, enhancements, online videos, exports
    crates/viddy-player    the player (libmpv) and the session: everything an
                           interface shows and does, without an interface
    crates/viddy           the desktop app (Slint)
    crates/viddy-android   the session for Kotlin (UniFFI)
    crates/smb-shares      network shares for Android (the same crate is in Chippy)
    android/               the Android app (Jetpack Compose)
    native/rife            RIFE (ncnn, Vulkan) as a filter for FFmpeg
    native/motion          MVTools as one, without VapourSynth (also for Android)
    native/esrgan          Real-ESRGAN, the same way (with a newer ncnn)
    native/vapoursynth     runs VapourSynth scripts, shut in (`sandbox.cpp`)

`viddy_player::session::Session` knows nothing of windows, mice or touch, and
the player draws into whatever OpenGL texture it is given (`render.rs`): a VR
app would hang that in its scene and drive the same session.

### Building

Desktop, on Ubuntu (see `.github/workflows/release.yml` for the packages needed):

    packaging/build-native.sh        # once: mpv, FFmpeg, RIFE, Real-ESRGAN, MVTools, yt-dlp
    cargo run --release -p viddy

Without the first step the system's libmpv, FFmpeg and yt-dlp are used, and
there is no RIFE and no Real-ESRGAN, and FFmpeg's own slow motion estimation. `packaging/package-linux.sh` makes the packages, the light one
if the name it is given ends in `-light`.

Android, with the SDK, the NDK, `cargo-ndk`, Gradle, make, pkg-config, CMake and Ninja (one small
part of FFmpeg is built as well, `android/build-avfilter.sh` for the player and
`android/build-export-avfilter.sh` for exports, and the motion
filter, `android/build-motion.sh`):

    ANDROID_HOME=… ANDROID_NDK_HOME=… android/build-apk.sh debug

### Fuzzing

Viddy is to cope with broken files: to play them, or to say that it can't.
That is tried by fuzzing, only when asked to: never on a push or a schedule.
On GitHub: *Actions › Fuzz › Run workflow*. Or here:

    fuzz/run.sh              # everything, a minute for each part
    fuzz/run.sh -t 600 media # ten minutes of damaged files into the player

Two things are tried. What Viddy reads itself (TTML subtitles, what ffprobe,
yt-dlp and mpv say, web pages, a camera's and a disc's data, names, settings)
gets random bytes by libFuzzer (`fuzz/fuzz_targets/`; needs the nightly
toolchain and cargo-fuzz). Videos, music and subtitles made with FFmpeg are
damaged at random and then opened, sought in, enhanced and exported by the
desktop's player (`crates/viddy-player/tests/broken.rs`): that tries mpv,
FFmpeg and the filters as Viddy drives them. Android's player, which has
another build of those and the phone's decoders, is not tried this way; the
parsers are the same there.

## Licence

Viddy's own code is under the [MIT licence](LICENSE). The app as a whole is
under the [GPL 3](licenses/GPL-3.0.txt), as FFmpeg and mpv in it are.
