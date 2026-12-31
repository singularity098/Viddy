//!HOOK OUTPUT
//!BIND HOOKED
//!DESC Viddy noise

// Random noise: every pixel a little brighter or darker, each by itself and
// anew in each frame. The amount is its standard deviation. On screens finer
// than 1080 lines a dot of it is several pixels, or it could not be seen.

// Three random numbers for each place and frame (pcg3d).
highp uvec3 noise_hash(highp uvec3 v) {
    v = v * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> 16u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return v;
}

vec4 hook() {
    vec4 c = HOOKED_texOff(vec2(0.0, 0.0));
    highp float dot_size = max(1.0, floor(min(HOOKED_size.x, HOOKED_size.y) / 1080.0 + 0.25));
    highp vec2 p = floor(HOOKED_pos * HOOKED_size / dot_size);
    highp uvec3 h = noise_hash(uvec3(uvec2(p), uint(random * 16777215.0)));
    // Six even ones added make a bell curve, of deviation 1 / sqrt(2) here.
    highp vec3 r = (vec3(h >> 16u) + vec3(h & 65535u)) / 65535.0;
    c.rgb += (r.x + r.y + r.z - 3.0) * 1.41421 * float(AMOUNT);
    return clamp(c, 0.0, 1.0);
}
