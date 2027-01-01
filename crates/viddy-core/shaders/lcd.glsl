//!HOOK OUTPUT
//!BIND HOOKED
//!DESC Viddy LCD look

// The screen of a handheld: the video in LINES rows of square pixels, with a
// dark gap between them, each made of a red, a green and a blue part.

vec4 hook() {
    highp vec2 cells = vec2(float(LINES) * HOOKED_size.x / HOOKED_size.y, float(LINES));
    highp vec2 at = HOOKED_pos * cells;
    highp vec2 cell = floor(at);
    // The mean of the cell, from four places in it.
    vec3 c = vec3(0.0);
    for (int y = 0; y < 2; y++)
        for (int x = 0; x < 2; x++)
            c += HOOKED_tex((cell + vec2(0.25) + 0.5 * vec2(float(x), float(y))) / cells).rgb;
    c *= 0.25;
    vec2 f = vec2(at - cell);
    float size = float(HOOKED_size.y / float(LINES));
    // Cells too small to show their gaps are left as they are.
    float fine = smoothstep(2.0, 4.0, size);
    vec2 gap = smoothstep(vec2(0.0), vec2(1.5 / max(size, 1.5)), min(f, 1.0 - f));
    float grid = mix(1.0, 0.55 + 0.45 * gap.x * gap.y, fine);
    vec3 d = abs(vec3(f.x) - vec3(0.1667, 0.5, 0.8333));
    // (The three parts need more room than the gaps: finer, they would tint
    // an export, which keeps colour at half the size.)
    float coloured = smoothstep(3.0, 5.0, size);
    vec3 part = mix(vec3(1.0), 0.78 + 0.5 * (1.0 - smoothstep(0.12, 0.22, d)), coloured);
    return vec4(clamp(c * grid * part * (1.0 + 0.1 * fine), 0.0, 1.0), 1.0);
}
