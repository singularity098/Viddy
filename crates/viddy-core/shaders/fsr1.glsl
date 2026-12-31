// AMD FidelityFX Super Resolution 1.0 (EASU, then RCAS) as an mpv user shader.
// Ported for Viddy from ffx_fsr1.h:
//
// Copyright (c) 2021 Advanced Micro Devices, Inc. All rights reserved.
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//!HOOK MAIN
//!BIND HOOKED
//!DESC Viddy FSR 1 upscaling (EASU)
//!WIDTH OUTPUT.w
//!HEIGHT OUTPUT.h
//!WHEN OUTPUT.w HOOKED.w 1.05 * > OUTPUT.h HOOKED.h 1.05 * > *

float luma(vec3 c) { return c.b * 0.5 + (c.r * 0.5 + c.g); }

void set_dir(inout vec2 dir, inout float len, float w,
             float a, float b, float c, float d, float e) {
    float dc = d - c, cb = c - b;
    float dir_x = d - b;
    float len_x = clamp(abs(dir_x) / max(max(abs(dc), abs(cb)), 1e-5), 0.0, 1.0);
    dir.x += dir_x * w;
    len += len_x * len_x * w;
    float ec = e - c, ca = c - a;
    float dir_y = e - a;
    float len_y = clamp(abs(dir_y) / max(max(abs(ec), abs(ca)), 1e-5), 0.0, 1.0);
    dir.y += dir_y * w;
    len += len_y * len_y * w;
}

void tap(inout vec3 sum, inout float weight, vec2 off, vec2 dir, vec2 len2,
         float lob, float clp, vec3 c) {
    vec2 v = vec2(off.x * dir.x + off.y * dir.y, off.y * dir.x - off.x * dir.y) * len2;
    float d2 = min(dot(v, v), clp);
    float wb = 0.4 * d2 - 1.0;
    float wa = lob * d2 - 1.0;
    wb *= wb;
    wa *= wa;
    wb = 1.5625 * wb - 0.5625;
    float w = wb * wa;
    sum += c * w;
    weight += w;
}

vec4 hook() {
    vec2 pp = HOOKED_pos * HOOKED_size - 0.5;
    vec2 fp = floor(pp);
    pp -= fp;
    #define AT(x, y) HOOKED_tex((fp + vec2(x, y) + 0.5) * HOOKED_pt).rgb
    vec3 b = AT(0, -1), c = AT(1, -1);
    vec3 e = AT(-1, 0), f = AT(0, 0), g = AT(1, 0), h = AT(2, 0);
    vec3 i = AT(-1, 1), j = AT(0, 1), k = AT(1, 1), l = AT(2, 1);
    vec3 n = AT(0, 2), o = AT(1, 2);
    float bl = luma(b), cl = luma(c), el = luma(e), fl = luma(f), gl = luma(g), hl = luma(h);
    float il = luma(i), jl = luma(j), kl = luma(k), ll = luma(l), nl = luma(n), ol = luma(o);

    vec2 dir = vec2(0.0);
    float len = 0.0;
    set_dir(dir, len, (1.0 - pp.x) * (1.0 - pp.y), bl, el, fl, gl, jl);
    set_dir(dir, len, pp.x * (1.0 - pp.y), cl, fl, gl, hl, kl);
    set_dir(dir, len, (1.0 - pp.x) * pp.y, fl, il, jl, kl, nl);
    set_dir(dir, len, pp.x * pp.y, gl, jl, kl, ll, ol);

    float r = dot(dir, dir);
    if (r < 1.0 / 32768.0)
        dir = vec2(1.0, 0.0);
    else
        dir *= inversesqrt(r);
    len *= 0.5;
    len *= len;
    float stretch = dot(dir, dir) / max(abs(dir.x), abs(dir.y));
    vec2 len2 = vec2(1.0 + (stretch - 1.0) * len, 1.0 - 0.5 * len);
    float lob = 0.5 + (0.21 - 0.5) * len;
    float clp = 1.0 / lob;

    vec3 lo = min(min(f, g), min(j, k));
    vec3 hi = max(max(f, g), max(j, k));
    vec3 sum = vec3(0.0);
    float w = 0.0;
    tap(sum, w, vec2(0, -1) - pp, dir, len2, lob, clp, b);
    tap(sum, w, vec2(1, -1) - pp, dir, len2, lob, clp, c);
    tap(sum, w, vec2(-1, 1) - pp, dir, len2, lob, clp, i);
    tap(sum, w, vec2(0, 1) - pp, dir, len2, lob, clp, j);
    tap(sum, w, vec2(0, 0) - pp, dir, len2, lob, clp, f);
    tap(sum, w, vec2(-1, 0) - pp, dir, len2, lob, clp, e);
    tap(sum, w, vec2(1, 1) - pp, dir, len2, lob, clp, k);
    tap(sum, w, vec2(2, 1) - pp, dir, len2, lob, clp, l);
    tap(sum, w, vec2(2, 0) - pp, dir, len2, lob, clp, h);
    tap(sum, w, vec2(1, 0) - pp, dir, len2, lob, clp, g);
    tap(sum, w, vec2(1, 2) - pp, dir, len2, lob, clp, o);
    tap(sum, w, vec2(0, 2) - pp, dir, len2, lob, clp, n);
    return vec4(clamp(sum / w, lo, hi), 1.0);
}

//!HOOK OUTPUT
//!BIND HOOKED
//!DESC Viddy FSR 1 sharpening (RCAS)

vec4 hook() {
    vec3 e = HOOKED_texOff(vec2(0, 0)).rgb;
    vec3 b = HOOKED_texOff(vec2(0, -1)).rgb;
    vec3 d = HOOKED_texOff(vec2(-1, 0)).rgb;
    vec3 f = HOOKED_texOff(vec2(1, 0)).rgb;
    vec3 h = HOOKED_texOff(vec2(0, 1)).rgb;
    vec3 lo = min(min(b, d), min(f, h));
    vec3 hi = max(max(b, d), max(f, h));
    vec3 hit_lo = min(lo, e) / max(4.0 * hi, 1e-5);
    vec3 hit_hi = (1.0 - max(hi, e)) / min(4.0 * lo - 4.0, -1e-5);
    vec3 lobe3 = max(-hit_lo, hit_hi);
    float lobe = max(-0.1875, min(max(lobe3.r, max(lobe3.g, lobe3.b)), 0.0)) * 0.87;
    return vec4((lobe * (b + d + f + h) + e) / (4.0 * lobe + 1.0), 1.0);
}
