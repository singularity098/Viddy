//!HOOK OUTPUT
//!BIND HOOKED
//!DESC Viddy film grain

float noise(uvec2 p, uint seed) {
    uvec3 v = uvec3(p, seed) * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> 16u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    // Two of them added: closer to film's bell curve than one.
    return float(v.x >> 8u) / 16777215.0 + float(v.y >> 8u) / 16777215.0 - 1.0;
}

// New grain each frame, SIZE pixels across, strongest in the midtones as on
// film, and mostly the same in all three colours.
vec4 hook() {
    vec4 c = HOOKED_texOff(vec2(0, 0));
    vec2 p = HOOKED_pos * HOOKED_size / float(SIZE);
    uvec2 i = uvec2(floor(p) + 16.0);
    vec2 f = fract(p);
    uint seed = uint(random * 65535.0);
    float a = noise(i, seed), b = noise(i + uvec2(1u, 0u), seed);
    float d = noise(i + uvec2(0u, 1u), seed), e = noise(i + uvec2(1u, 1u), seed);
    float g = float(SIZE) > 1.01 ? mix(mix(a, b, f.x), mix(d, e, f.x), f.y) * 1.4 : a;
    vec3 tint = vec3(noise(i, seed + 7u), noise(i, seed + 13u), noise(i, seed + 29u)) * 0.22;
    float y = dot(c.rgb, vec3(0.2126, 0.7152, 0.0722));
    float w = 0.35 + 0.65 * (1.0 - pow(abs(2.0 * clamp(y, 0.0, 1.0) - 1.0), 2.0));
    c.rgb = clamp(c.rgb + (vec3(g) + tint) * w * float(AMOUNT), 0.0, 1.0);
    return c;
}
