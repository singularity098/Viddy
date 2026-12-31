//!PARAM view_kind
//!DESC 0 flat, 1 equirectangular, 2 fisheye, 3 cube map, 4 equi-angular cube map, 5 two lenses' circles, 6 GoPro Max's cube map
//!TYPE int
//!MINIMUM 0
//!MAXIMUM 6
0

//!PARAM view_x
//!TYPE float
0.0

//!PARAM view_y
//!TYPE float
0.0

//!PARAM view_w
//!TYPE float
1.0

//!PARAM view_h
//!TYPE float
1.0

//!PARAM view_angle
//!DESC how far the picture reaches around, in radians; of a flat one, how much of the bars beside it it fills
//!TYPE float
3.14159265

//!PARAM view_yaw
//!TYPE float
0.0

//!PARAM view_pitch
//!TYPE float
0.0

//!PARAM view_reach
//!DESC the tangent of half the angle seen along the longer side
//!TYPE float
1.0

//!PARAM view_aspect
//!DESC of the flat picture
//!TYPE float
1.7777778

//!PARAM view_zoom
//!TYPE float
1.0

//!PARAM view_pan_x
//!TYPE float
0.0

//!PARAM view_pan_y
//!TYPE float
0.0

//!PARAM view_twice
//!DESC GoPro Max: how wide the strip is that its side faces have twice, in heights of a face
//!TYPE float
0.0

//!HOOK MAIN
//!BIND HOOKED
//!WIDTH OUTPUT.w
//!HEIGHT OUTPUT.h
//!DESC Viddy view

// The part of the picture one looks at, drawn over the whole window: a flat
// one near by, or the inside of the sphere a VR camera saw. The picture may
// be one eye's part of the frame (view_x, view_y, view_w, view_h).

const float PI = 3.14159265;

// How the two lenses of an Insta360 bend what they see, the first looking
// back, the second ahead (`viddy_core::camera::Lens`), and which of them the
// picture has: 0 both, 1 the first, 2 the second. Written anew for each file.
// LENSES
const int ONLY = 0;
const float XI_0 = -1.0;
const vec2 FOCAL_0 = vec2(0.28647890);
const vec2 MIDDLE_0 = vec2(0.5);
const vec3 RADIAL_0 = vec3(0.0);
const vec2 TANGENTIAL_0 = vec2(0.0);
const vec3 RIGHT_0 = vec3(-1.0, 0.0, 0.0);
const vec3 DOWN_0 = vec3(0.0, 1.0, 0.0);
const float XI_1 = -1.0;
const vec2 FOCAL_1 = vec2(0.28647890);
const vec2 MIDDLE_1 = vec2(0.5);
const vec3 RADIAL_1 = vec3(0.0);
const vec2 TANGENTIAL_1 = vec2(0.0);
const vec3 RIGHT_1 = vec3(1.0, 0.0, 0.0);
const vec3 DOWN_1 = vec3(0.0, 1.0, 0.0);
// END

// Where two of the frame's places show the same, the other one, and how much
// of it is seen.
vec2 other = vec2(0.0);
float share = 0.0;

// A place in the eye's picture (0..1) in pixels of the frame. Never nearer
// to its edge than half a pixel, or the other eye would shine through.
vec2 inside(vec2 at) {
    vec2 from = vec2(view_x, view_y) * HOOKED_size;
    vec2 size = vec2(view_w, view_h) * HOOKED_size;
    return clamp(from + at * size, from + 0.5, from + size - 0.5);
}

vec3 pixel(vec2 at) {
    // (All the way around, its left and right edges meet.)
    if (view_kind == 1 && view_angle > 6.0)
        at.x = fract(at.x);
    return HOOKED_tex(inside(at) * HOOKED_pt).rgb;
}

// Catmull-Rom, in nine looks at the texture.
vec3 sharp(vec2 at) {
    vec2 size = vec2(view_w, view_h) * HOOKED_size;
    vec2 p = at * size;
    vec2 mid = floor(p - 0.5) + 0.5;
    vec2 f = p - mid;
    vec2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    vec2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    vec2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    vec2 w3 = f * f * (-0.5 + 0.5 * f);
    vec2 w12 = w1 + w2;
    vec2 a = (mid - 1.0) / size;
    vec2 b = (mid + w2 / w12) / size;
    vec2 c = (mid + 2.0) / size;
    vec3 sum = pixel(vec2(a.x, a.y)) * w0.x * w0.y;
    sum += pixel(vec2(b.x, a.y)) * w12.x * w0.y;
    sum += pixel(vec2(c.x, a.y)) * w3.x * w0.y;
    sum += pixel(vec2(a.x, b.y)) * w0.x * w12.y;
    sum += pixel(vec2(b.x, b.y)) * w12.x * w12.y;
    sum += pixel(vec2(c.x, b.y)) * w3.x * w12.y;
    sum += pixel(vec2(a.x, c.y)) * w0.x * w3.y;
    sum += pixel(vec2(b.x, c.y)) * w12.x * w3.y;
    sum += pixel(vec2(c.x, c.y)) * w3.x * w3.y;
    return max(sum, vec3(0.0));
}

// One of the 3 by 2 faces, `at` -1..1 on it. (YouTube's equi-angular ones
// have a border of two pixels around the rows.)
vec2 face(float column, float row, vec2 at) {
    vec2 all = vec2(view_w, view_h) * HOOKED_size;
    vec2 px = all / vec2(3.0, 2.0);
    vec2 on = clamp(at * 0.5 + 0.5, 0.5 / px, 1.0 - 0.5 / px);
    if (view_kind == 3)
        return (vec2(column, row) + on) / vec2(3.0, 2.0);
    if (view_kind == 6) {
        // (All in heights of a face. The one in the middle is a square; those
        // beside it are wider by the strip they have twice.)
        float wide = 2.0 * all.x / all.y;
        float side = (wide - 1.0) / 2.0;
        float down = 0.5 * (row + on.y);
        if (column == 1.0)
            return vec2((side + on.x) / wide, down);
        float from = column == 0.0 ? 0.0 : side + 1.0;
        float along = on.x * (side - view_twice);
        other = vec2((from + along + view_twice) / wide, down);
        share = clamp((along - side / 2.0) / max(view_twice, 1e-6) + 1.0, 0.0, 1.0);
        return vec2((from + along) / wide, down);
    }
    vec2 pad = 2.0 / all;
    return vec2((column + on.x) * (1.0 - 2.0 * pad.x) / 3.0 + pad.x,
                on.y * (0.5 - 2.0 * pad.y) + pad.y + 0.5 * row);
}

vec2 cube(vec3 d) {
    vec3 a = abs(d);
    bool even = view_kind != 3;
    // Sideways and down on the face looked at.
    vec2 at;
    int which;
    if (a.z >= a.x && a.z >= a.y) {
        which = d.z > 0.0 ? 0 : 1;
        at = vec2(d.z > 0.0 ? d.x : -d.x, -d.y) / a.z;
    } else if (a.x >= a.y) {
        which = d.x > 0.0 ? 2 : 3;
        at = vec2(d.x > 0.0 ? -d.z : d.z, -d.y) / a.x;
    } else {
        which = d.y > 0.0 ? 4 : 5;
        at = vec2(d.x, d.y > 0.0 ? d.z : -d.z) / a.y;
    }
    if (even) {
        // Left, front, right; below them, lying on their side: down, back, up.
        at = atan(at) * 4.0 / PI;
        if (which == 0) return face(1.0, 0.0, at);
        if (which == 2) return face(2.0, 0.0, at);
        if (which == 3) return face(0.0, 0.0, at);
        if (which == 1) return face(1.0, 1.0, vec2(-at.y, at.x));
        if (which == 4) return face(2.0, 1.0, vec2(at.y, -at.x));
        return face(0.0, 1.0, vec2(at.y, -at.x));
    }
    // Right, left, up; below them down, front, back.
    if (which == 0) return face(1.0, 1.0, at);
    if (which == 1) return face(2.0, 1.0, at);
    if (which == 2) return face(0.0, 0.0, at);
    if (which == 3) return face(1.0, 0.0, at);
    if (which == 4) return face(2.0, 0.0, at);
    return face(0.0, 1.0, at);
}

// Where in a lens's own picture it has what lies towards `d`.
vec2 lens(vec3 d, float xi, vec2 focal, vec2 middle, vec3 k, vec2 t) {
    vec2 m;
    if (xi < 0.0) {
        float off = length(d.xy);
        m = atan(off, d.z) * d.xy / max(off, 1e-6);
    } else {
        m = d.xy / max(d.z + xi, 0.05);
    }
    float r = dot(m, m);
    vec2 bent = m * (1.0 + r * (k.x + r * (k.y + r * k.z)));
    bent += vec2(2.0 * t.x * m.x * m.y + t.y * (r + 2.0 * m.x * m.x),
                 t.x * (r + 2.0 * m.y * m.y) + 2.0 * t.y * m.x * m.y);
    return middle + focal * bent;
}

vec2 lenses(vec3 d) {
    d.y = -d.y;
    vec3 d0 = vec3(dot(RIGHT_0, d), dot(DOWN_0, d), dot(cross(RIGHT_0, DOWN_0), d));
    vec3 d1 = vec3(dot(RIGHT_1, d), dot(DOWN_1, d), dot(cross(RIGHT_1, DOWN_1), d));
    vec2 at0 = lens(d0, XI_0, FOCAL_0, MIDDLE_0, RADIAL_0, TANGENTIAL_0);
    vec2 at1 = lens(d1, XI_1, FOCAL_1, MIDDLE_1, RADIAL_1, TANGENTIAL_1);
    if (ONLY > 0) {
        // (Past 100 degrees there is only the lens's rim.)
        float ahead = ONLY == 1 ? d0.z : d1.z;
        return ahead < -0.1736 ? vec2(-9.0) : ONLY == 1 ? at0 : at1;
    }
    // Both see a little past the middle: there one goes over into the other.
    float edge = 1.0 / (view_w * HOOKED_size.x);
    other = vec2(clamp(at0.x * 0.5, edge, 0.5 - edge), clamp(at0.y, 0.0, 1.0));
    share = smoothstep(-0.05, 0.05, d0.z - d1.z);
    // (Never outside the frame: that would be black, whatever the other has.)
    return vec2(clamp(at1.x * 0.5 + 0.5, 0.5 + edge, 1.0 - edge), clamp(at1.y, 0.0, 1.0));
}

// How wide a flat picture is in the window, before one comes nearer.
float wide() {
    float other = target_size.y * view_aspect;
    return mix(min(target_size.x, other), max(target_size.x, other), view_angle);
}

// Where in the eye's picture what is seen at `p` of the window (-0.5..0.5)
// is; outside 0..1 there is nothing.
vec2 seen(vec2 p) {
    share = 0.0;
    if (view_kind == 0) {
        vec2 fit = vec2(wide(), 0.0);
        fit.y = fit.x / view_aspect;
        return p * target_size / (fit * view_zoom) - vec2(view_pan_x, view_pan_y) + 0.5;
    }
    vec2 reach = view_reach * target_size / max(target_size.x, target_size.y);
    vec3 d = normalize(vec3(2.0 * p.x * reach.x, -2.0 * p.y * reach.y, 1.0));
    float cp = cos(view_pitch), sp = sin(view_pitch);
    d = vec3(d.x, d.y * cp + d.z * sp, d.z * cp - d.y * sp);
    float cy = cos(view_yaw), sy = sin(view_yaw);
    d = vec3(d.x * cy + d.z * sy, d.y, d.z * cy - d.x * sy);
    if (view_kind == 1) {
        float up = asin(clamp(d.y, -1.0, 1.0));
        return vec2(0.5 + atan(d.x, d.z) / view_angle, 0.5 - up / PI);
    }
    if (view_kind == 2) {
        float off = acos(clamp(d.z, -1.0, 1.0)) / view_angle;
        if (off > 0.5)
            return vec2(-9.0);
        return 0.5 + off * vec2(d.x, -d.y) / max(length(d.xy), 1e-6);
    }
    return view_kind == 5 ? lenses(d) : cube(d);
}

vec3 look(vec2 p, bool near) {
    vec2 at = seen(p);
    if (any(lessThan(at, vec2(0.0))) || any(greaterThan(at, vec2(1.0))))
        return vec3(0.0);
    // (The cube's faces are not neighbours of those beside them.)
    bool fine = near && (view_kind < 3 || view_kind == 5);
    vec3 one = share < 1.0 ? (fine ? sharp(at) : pixel(at)) : vec3(0.0);
    if (share <= 0.0)
        return one;
    return mix(one, fine ? sharp(other) : pixel(other), share);
}

vec4 hook() {
    vec2 p = HOOKED_pos - 0.5;
    vec2 one = 1.0 / target_size;
    // How many of the frame's pixels go into one of the window's: past two,
    // looks in between, or fine lines would flicker. (Measured in the middle
    // of the window: a seam elsewhere would tell of too many.)
    vec2 size = vec2(view_w, view_h) * HOOKED_size;
    float dense;
    if (view_kind == 0) {
        dense = size.x / (wide() * view_zoom);
    } else {
        float across = view_kind == 1 ? size.x / view_angle
            : view_kind == 2 ? size.x / view_angle
            : view_kind == 5 ? size.x * (ONLY > 0 ? 1.0 : 0.5) * FOCAL_1.x / (1.0 + max(XI_1, 0.0))
            : size.x / 3.0 * 2.0 / PI;
        dense = across * 2.0 * view_reach / max(target_size.x, target_size.y);
    }
    if (dense <= 1.2)
        return vec4(look(p, true), 1.0);
    int n = int(clamp(ceil(dense), 2.0, 4.0));
    vec3 sum = vec3(0.0);
    for (int y = 0; y < n; y++)
        for (int x = 0; x < n; x++)
            sum += look(p + ((vec2(x, y) + 0.5) / float(n) - 0.5) * one, false);
    return vec4(sum / float(n * n), 1.0);
}
