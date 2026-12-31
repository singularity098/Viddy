//!HOOK OUTPUT
//!BIND HOOKED
//!DESC Viddy film grain

// Film grain as clumps of silver make it: soft, irregular specks of two sizes
// over each other, new in each frame. The amount is how far it strays at its
// strongest; the size is that of a speck, in pixels of a picture 1080 high (so a
// 4K screen shows the same grain, not one too fine to be seen).

// Three random numbers for each place and frame (pcg3d).
highp uvec3 grain_hash(highp uvec3 v) {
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

// Smooth noise, a different one for each colour, everywhere as strong: around
// 0, straying by 1. Its specks have no edges and show no grid.
highp vec3 grain_specks(highp vec2 p, highp uint seed) {
    highp vec2 cell = floor(p);
    highp vec2 at = p - cell - 0.5;
    highp vec3 sum = vec3(0.0);
    highp float power = 0.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            vec2 o = vec2(float(x), float(y));
            highp uvec3 h = grain_hash(uvec3(uvec2(cell + o + 4096.0), seed));
            // Two of them added: closer to a bell curve than one.
            highp vec3 r = (vec3(h >> 16u) + vec3(h & 65535u)) / 65535.0 - 1.0;
            vec2 d = o - at;
            float w = max(0.0, 1.0 - dot(d, d) / 2.25);
            w *= w;
            sum += r * w;
            power += w * w;
        }
    }
    return sum * 2.45 / sqrt(power);
}

vec4 hook() {
    vec4 c = HOOKED_texOff(vec2(0.0, 0.0));
    highp float size = float(SIZE) * max(1.0, min(HOOKED_size.x, HOOKED_size.y) / 1080.0);
    highp vec2 p = HOOKED_pos * HOOKED_size / size;
    highp uint seed = uint(random * 65535.0) * 2u;
    // The larger clumps lie at an angle, so the two never line up.
    highp vec2 q = vec2(0.8 * p.x - 0.6 * p.y, 0.6 * p.x + 0.8 * p.y) / 2.3;
    vec3 n = grain_specks(p, seed) * 0.86 + grain_specks(q, seed + 1u) * 0.5;
    // Mostly the same in all three colours, as they lie over each other.
    n = dot(n, vec3(0.5)) + n * 0.28;
    // Strongest in the darker middle tones; black and white stay clean.
    vec3 rgb = clamp(c.rgb, 0.0, 1.0);
    vec3 t = mix(vec3(dot(rgb, vec3(0.2126, 0.7152, 0.0722))), rgb, 0.5);
    vec3 grain = n * sqrt(t) * (1.0 - t) * 2.6 * float(AMOUNT);
    // As far up as down: cut off on one side only, it would change how bright
    // the picture is.
    vec3 room = min(rgb, 1.0 - rgb);
    c.rgb = rgb + clamp(grain, -room, room);
    return c;
}
