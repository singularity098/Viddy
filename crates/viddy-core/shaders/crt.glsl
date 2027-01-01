//!HOOK OUTPUT
//!BIND HOOKED
//!DESC Viddy CRT look

// A picture tube: the video in LINES lines, each drawn by a beam that is
// wider where it is brighter, through stripes of red, green and blue, on a
// glass that is CURVE bent. Everything is in linear light (roughly).

// The colour of one line of the tube, at `x` across it.
vec3 crt_line(highp float n, highp float x) {
    highp float y = (n + 0.5) / float(LINES);
    // A tube's beam does not stop dead at an edge: a little soft across.
    highp float soft = 0.25 * HOOKED_size.y / (float(LINES) * HOOKED_size.x);
    vec3 a = HOOKED_tex(vec2(x - soft, y)).rgb;
    vec3 b = HOOKED_tex(vec2(x + soft, y)).rgb;
    return 0.5 * (a * a + b * b);
}

// What the beam of a line gives, `d` lines from its middle.
vec3 crt_beam(vec3 c, float d) {
    vec3 wide = 0.25 + 0.2 * sqrt(c);
    vec3 z = d / wide;
    return c * exp(-0.5 * z * z) / (wide * 2.5066);
}

vec4 hook() {
    highp vec2 p = HOOKED_pos;
    float edge = 1.0;
#if CURVED
    highp vec2 q = p * 2.0 - 1.0;
    q *= 1.0 + vec2(0.031, 0.041) * (q.yx * q.yx);
    // Rounded off where the glass ends.
    highp vec2 in_px = (1.0 - abs(q)) * 0.5 * HOOKED_size;
    edge = clamp(min(in_px.x, in_px.y), 0.0, 1.0);
    edge *= 1.0 - 0.12 * dot(q * q, q * q);
    p = q * 0.5 + 0.5;
#endif
    highp float at = p.y * float(LINES) - 0.5;
    highp float n = floor(at);
    float f = float(at - n);
    vec3 v = crt_beam(crt_line(n, p.x), f) + crt_beam(crt_line(n + 1.0, p.x), 1.0 - f);
    // Lines finer than the screen can show would only flicker: then without.
    float fine = smoothstep(1.5, 3.0, float(HOOKED_size.y / float(LINES)));
    vec3 flat_colour = HOOKED_tex(p).rgb;
    v = mix(flat_colour * flat_colour, v, fine);
    // The stripes: on finer screens than 1080 lines, each several pixels.
    highp float dot_size = max(1.0, floor(min(HOOKED_size.x, HOOKED_size.y) / 1080.0 + 0.5));
    highp float stripe = mod(floor(HOOKED_pos.x * HOOKED_size.x / dot_size), 3.0);
    vec3 mask = vec3(0.72);
    if (stripe < 0.5)
        mask.r = 1.28;
    else if (stripe < 1.5)
        mask.g = 1.28;
    else
        mask.b = 1.28;
    // (The dark between the lines and stripes takes light: given back.)
    v *= mask * (1.0 + 0.2 * fine);
    return vec4(sqrt(clamp(v, 0.0, 1.0)) * edge, 1.0);
}
