//!HOOK OUTPUT
//!BIND HOOKED
//!DESC Viddy VHS look

// A worn video tape: colour smeared sideways and a little beside its place,
// lines that don't quite start together, noise, a band where the tracking is
// off that creeps up the picture, and the torn lines at the very bottom.
// Sizes are those of a tape's 480 lines.

highp float vhs_random(highp vec2 p) {
    highp uvec2 v = uvec2(ivec2(p) + 32768);
    highp uint h = v.x * 1664525u + v.y * 1013904223u;
    h ^= h >> 15u;
    h *= 2246822519u;
    h ^= h >> 13u;
    return float(h & 65535u) / 65535.0;
}

const mat3 vhs_to_yiq = mat3(0.299, 0.596, 0.211, 0.587, -0.274, -0.523, 0.114, -0.322, 0.312);
const mat3 vhs_to_rgb = mat3(1.0, 1.0, 1.0, 0.956, -0.272, -1.106, 0.621, -0.647, 1.703);

vec4 hook() {
    highp vec2 p = HOOKED_pos;
    // One dot of the tape, across.
    highp float dot_x = HOOKED_size.y / (480.0 * HOOKED_size.x);
    highp float line = floor(p.y * 480.0);
    highp float now = floor(random * 4096.0);
    float jitter = float(vhs_random(vec2(line, now))) - 0.5;
    // The band, once up the picture in some ten seconds.
    highp float band_at = fract(-float(frame) / 300.0);
    float band = 1.0 - smoothstep(0.0, 0.045, float(abs(p.y - band_at)));
    float torn = smoothstep(0.975, 0.99, float(p.y));
    highp float x = p.x + dot_x * (jitter * (0.8 + 9.0 * band) + torn * (14.0 + 20.0 * jitter));

    float luma = 0.0;
    vec2 chroma = vec2(0.0);
    for (int i = -1; i <= 1; i++)
        luma += (vhs_to_yiq * HOOKED_tex(vec2(x + float(i) * dot_x, p.y)).rgb).x * (i == 0 ? 0.5 : 0.25);
    for (int i = -3; i <= 3; i++)
        chroma += (vhs_to_yiq * HOOKED_tex(vec2(x + (float(i) * 2.0 - 4.0) * dot_x, p.y)).rgb).yz;
    chroma *= 0.9 / 7.0;

    highp vec2 grain = floor(vec2(p.x / (dot_x * 2.0), line));
    float noise = float(vhs_random(grain + vec2(now * 7.0, now * 13.0))) - 0.5;
    luma += noise * (0.07 + 0.3 * band + 0.25 * torn);
    // Streaks of white where the band loses the signal.
    if (vhs_random(vec2(line, now + 5000.0)) < 0.35 * band)
        luma += 0.35 * float(vhs_random(vec2(floor(p.x * 24.0), line + now)));
    // A tape's black is grey, and its white not quite white.
    vec3 c = vhs_to_rgb * vec3(0.04 + 0.92 * luma, chroma);
    c *= 0.96 + 0.04 * sin(float(p.y) * 480.0 * 3.14159);
    return vec4(clamp(c, 0.0, 1.0), 1.0);
}
