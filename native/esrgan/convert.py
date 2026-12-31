#!/usr/bin/env python3
"""Makes of a compact Real-ESRGAN network (SRVGGNetCompact, a .pth of PyTorch)
the two files ncnn reads.

  python3 -I convert.py network.pth OUT        writes OUT.param and OUT.bin

The network draws a picture four times as wide and high. A screen seldom has
room for that, so the last layer is folded to twice: each of its pixels is the
mean of the four there were, which is a sum the layer can do itself. It costs
nothing, and saves reading back a picture four times the size.

What comes out is the difference to the picture with its pixels repeated, which
the filter (viddy_esrgan.cpp) has and adds.

Needs only Python: the file is read without PyTorch, and nothing in it is run.
"""

import collections
import pickle
import struct
import sys
import zipfile
from array import array

DRAWS, WANTED = 4, 2


def read(path):
    """The tensors of a .pth, by name: (shape, floats)."""
    z = zipfile.ZipFile(path)
    top = next(n for n in z.namelist() if n.endswith("/data.pkl"))[: -len("data.pkl")]

    def rebuild(storage, offset, size, stride, *_):
        dense, n = [], 1
        for s in reversed(size):
            dense.insert(0, n)
            n *= s
        if any(s > 1 and a != b for s, a, b in zip(size, stride, dense)):
            raise ValueError("a tensor is not laid out in order")
        return tuple(size), storage[offset : offset + n]

    class Reader(pickle.Unpickler):
        def find_class(self, module, name):
            if (module, name) == ("torch._utils", "_rebuild_tensor_v2"):
                return rebuild
            if (module, name) == ("collections", "OrderedDict"):
                return collections.OrderedDict
            if (module, name) == ("torch", "FloatStorage"):
                return "float"
            raise pickle.UnpicklingError(f"{module}.{name} has no place in a network")

        def persistent_load(self, pid):
            _, kind, key, _, count = pid
            if kind != "float":
                raise ValueError("not made of 32-bit floats")
            a = array("f", z.read(f"{top}data/{key}"))
            if sys.byteorder == "big":
                a.byteswap()
            if len(a) != count:
                raise ValueError("the file is cut short")
            return a

    d = Reader(z.open(top + "data.pkl")).load()
    return d.get("params_ema") or d["params"]


def fold(values, each):
    """The last layer's `values`, `each` of them a channel, for WANTED."""
    r = DRAWS // WANTED
    out = array("f")
    for c in range(3):
        for y in range(WANTED):
            for x in range(WANTED):
                of = [
                    (c * DRAWS + y * r + i) * DRAWS + x * r + j
                    for i in range(r)
                    for j in range(r)
                ]
                for k in range(each):
                    out.append(sum(values[f * each + k] for f in of) / len(of))
    return out


def main(source, out):
    t = read(source)
    count = 1 + max(int(n.split(".")[1]) for n in t)
    layers, data, blob = [], bytearray(), "in0"
    for i in range(count):
        shape, w = t[f"body.{i}.weight"]
        if len(shape) == 1:
            layers.append(f"PReLU prelu{i} 1 1 {blob} b{i} 0={shape[0]}")
            data += struct.pack(f"<{len(w)}f", *w)
        else:
            made, taken, k, _ = shape
            _, bias = t[f"body.{i}.bias"]
            if i == count - 1:
                if made != 3 * DRAWS**2:
                    raise ValueError(f"does not draw {DRAWS} times the size")
                w, bias = fold(w, taken * k * k), fold(bias, 1)
                made = 3 * WANTED**2
            layers.append(
                f"Convolution conv{i} 1 1 {blob} b{i} 0={made} 1={k} 4={k // 2} 5=1 6={len(w)}"
            )
            # (Marked as 16-bit floats, and filled up to four bytes.)
            data += struct.pack("<I", 0x01306B47) + struct.pack(f"<{len(w)}e", *w)
            data += bytes(-len(data) % 4)
            data += struct.pack(f"<{len(bias)}f", *bias)
        blob = f"b{i}"
    layers = [
        "Input in0 0 1 in0",
        *layers,
        f"PixelShuffle shuffle 1 1 {blob} out0 0={WANTED}",
    ]
    blobs = sum(int(line.split()[3]) for line in layers)
    with open(out + ".param", "w") as f:
        f.write(f"7767517\n{len(layers)} {blobs}\n" + "\n".join(layers) + "\n")
    with open(out + ".bin", "wb") as f:
        f.write(data)


if __name__ == "__main__":
    main(*sys.argv[1:])
