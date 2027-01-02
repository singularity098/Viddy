# Runs one VapourSynth script for Viddy, inside the sandbox (sandbox.cpp). It is
# built into the filter, which hands it messages by a socket (3) and the pictures
# in shared memory (4): first byte what it is, then numbers.
#
#   to here:    F a seccomp filter   S what to run   M the memory's layout
#               I a picture is there   O draw this one   B begin anew from this one
#   from here:  R ready: the size and rate it makes   I picture taken   D drawn
#               B begun anew   E what is wrong
import ctypes
import os
import struct
import sys

TALK, PICTURES = 3, 4


def say(kind, *numbers):
    os.write(TALK, kind + struct.pack("<%dq" % len(numbers), *numbers))


def fail(text):
    try:
        os.write(TALK, b"E" + text.encode("utf-8", "replace")[:2000])
    finally:
        os._exit(1)


def hear():
    message = os.read(TALK, 1 << 16)
    if not message:  # Viddy is gone.
        os._exit(0)
    return message[:1], message[1:]


def shut():
    """No other programs from here on."""
    kind, code = hear()
    libc = ctypes.CDLL(None, use_errno=True)

    class Program(ctypes.Structure):
        _fields_ = [("length", ctypes.c_ushort), ("code", ctypes.c_char_p)]

    program = Program(len(code) // 8, code)
    if kind != b"F" or libc.prctl(22, 2, ctypes.byref(program), 0, 0) != 0:
        fail("Scripts can't be shut in on this system, so they are not run")


shut()

import mmap
import threading
from fractions import Fraction

try:
    import vapoursynth as vs
except ImportError as e:
    if getattr(e, "name", "") == "vapoursynth":
        fail("VapourSynth isn't installed for %s" % sys.executable)
    fail("VapourSynth can't be loaded: %s" % e)
except Exception as e:
    fail("VapourSynth can't be loaded: %s" % e)

# Enough for anything that counts on from there.
LENGTH = 1 << 27
RGB, YUV709 = 0, 1


def reason(e, script):
    """What went wrong, and in which line of the script."""
    line, t = 0, e.__traceback__
    while t:
        if t.tb_frame.f_code.co_filename == script:
            line = t.tb_lineno
        t = t.tb_next
    if isinstance(e, SyntaxError) and e.filename == script:
        line, text = e.lineno or 0, e.msg
    else:
        text = str(e).strip() or type(e).__name__
        # (Of a function of the script's own, all of the traceback is in it.)
        if "Traceback (most recent call last)" in text:
            text = text.splitlines()[-1].strip()
        if not isinstance(e, vs.Error):
            text = "%s: %s" % (type(e).__name__, text)
    return "line %d: %s" % (line, text) if line else text


class Pictures:
    """The video as the script's source: what has come so far."""

    def __init__(self, core, w, h, fps):
        self.core, self.w, self.h = core, w, h
        self.lock = threading.Lock()
        self.kept, self.first, self.newest = {}, 0, 0
        self.black = self.new()
        for p in range(3):
            ctypes.memset(self.black.get_write_ptr(p), 0, self.black.get_stride(p) * h)
        blank = core.std.BlankClip(
            format=vs.RGB24, width=w, height=h, length=LENGTH,
            fpsnum=fps.numerator, fpsden=fps.denominator, keep=1,
        )
        self.props = {
            "_Matrix": RGB, "_DurationNum": fps.denominator, "_DurationDen": fps.numerator,
        }
        self.clip = core.std.ModifyFrame(blank, blank, self.get)

    def new(self):
        return self.core.create_video_frame(vs.RGB24, self.w, self.h)

    def get(self, n, f):
        # Never waited for: beyond what has come, that is the newest again.
        with self.lock:
            return self.kept.get(min(max(n, self.first), self.newest), self.black)

    def take(self, n, at, pitch, keep):
        f = self.new()
        for p in range(3):
            move(f.get_write_ptr(p), f.get_stride(p), at, pitch, self.w, self.h)
            at += pitch * self.h
        for name, value in self.props.items():
            f.props[name] = value
        with self.lock:
            self.kept[n] = f
            self.newest = n
            self.first = max(self.first, n - keep)
            for old in [k for k in self.kept if k < self.first]:
                del self.kept[old]

    def begin(self, n):
        with self.lock:
            self.kept.clear()
            self.first = self.newest = n


def address(pointer):
    return getattr(pointer, "value", pointer)


def move(to, to_pitch, of, of_pitch, width, height):
    to, of = address(to), address(of)
    if to_pitch == of_pitch:
        ctypes.memmove(to, of, of_pitch * height)
    else:
        for y in range(height):
            ctypes.memmove(to + y * to_pitch, of + y * of_pitch, width)


def load(script, folder, w, h, fps):
    """The script, run: what it takes and what it gives."""
    core = vs.core.core if hasattr(vs.core, "core") else vs.core
    pictures = Pictures(core, w, h, fps)
    source = core.resize.Bicubic(pictures.clip, format=vs.YUV420P10, matrix=YUV709)
    # (For what the scripts themselves bring along.)
    sys.path.append(os.path.dirname(script))
    if folder not in sys.path:
        sys.path.append(folder)
    os.chdir(os.path.dirname(script))
    sys.argv = [script]
    with open(script, "rb") as f:
        code = f.read()
    # What mpv gives its scripts, by the same names.
    names = {
        "__name__": "__vapoursynth__",
        "__file__": script,
        "video_in": source,
        "video_in_dw": w,
        "video_in_dh": h,
        "container_fps": float(fps),
        "display_fps": 60.0,
        "display_res": [w, h],
    }
    exec(compile(code, script, "exec", dont_inherit=True), names)
    outputs = vs.get_outputs()
    if 0 not in outputs:
        raise ValueError("the script sets no output: video_out.set_output() is missing")
    out = outputs[0]
    out = getattr(out, "clip", out)
    if not isinstance(out, vs.VideoNode):
        raise ValueError("the script's output is no video")
    if not out.width or not out.height or out.format is None:
        raise ValueError("the script's pictures are not all of one size and format")
    rate = Fraction(out.fps_num, out.fps_den) if getattr(out, "fps_num", 0) else fps
    if out.format.id != vs.RGB24:
        # (This also shows whether it can draw at all.)
        matrix = {}
        with out.get_frame(0) as f:
            if out.format.color_family != vs.RGB and f.props.get("_Matrix", 2) in (RGB, 2, 3):
                matrix["matrix_in"] = YUV709
        out = core.resize.Bicubic(out, format=vs.RGB24, dither_type="ordered", **matrix)
    out.get_frame(0).close()
    return pictures, out, rate


def main():
    kind, what = hear()
    script, folder, w, h, num, den = what.decode("utf-8", "surrogateescape").split("\0")
    w, h, fps = int(w), int(h), Fraction(int(num), int(den))
    try:
        pictures, out, rate = load(script, folder, w, h, fps)
    except BaseException as e:
        fail(reason(e, script))
    say(b"R", out.width, out.height, rate.numerator, rate.denominator)

    kind, layout = hear()
    size, in_pitch, in_slots, out_pitch, out_at, out_slots, keep = struct.unpack("<7q", layout)
    memory = mmap.mmap(PICTURES, size)
    base = ctypes.addressof(ctypes.c_char.from_buffer(memory))
    in_size, out_size = in_pitch * h * 3, out_pitch * out.height * 3
    lock = threading.Lock()
    begun = 0

    def draw(k):
        def drawn(future):
            try:
                f = future.result()
            except BaseException as e:
                if k >= begun:
                    fail(reason(e, script))
                return
            with f, lock:
                # (What was asked for before a jump is not wanted any more.)
                if k < begun:
                    return
                at = base + out_at + k % out_slots * out_size
                for p in range(3):
                    move(at, out_pitch, f.get_read_ptr(p), f.get_stride(p), out.width, out.height)
                    at += out_pitch * out.height
                say(b"D", k)

        out.get_frame_async(k).add_done_callback(drawn)

    while True:
        kind, numbers = hear()
        (n,) = struct.unpack("<q", numbers[:8])
        if kind == b"I":
            pictures.take(n, base + n % in_slots * in_size, in_pitch, keep)
            say(b"I", n)
        elif kind == b"O":
            draw(n)
        elif kind == b"B":
            (_, k) = struct.unpack("<2q", numbers)
            with lock:
                begun = k
            pictures.begin(n)
            say(b"B", n)


try:
    main()
except BaseException as e:
    fail("%s: %s" % (type(e).__name__, e))
